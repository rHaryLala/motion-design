//! Montage automatique : des vidéos, une musique et un titre deviennent un film court, coupé sur les temps.
//!
//! D'abord on regarde chaque fichier (`look`), puis on choisit et on place (`build`). Ce qui sort est un projet
//! ordinaire : chaque plan, chaque effet et chaque transition se modifie ensuite comme si on l'avait posé soi-même.

use crate::cut::{Brain, Horizon, horizon, luma, reduce};
use crate::model::*;
use crate::presets::{LoopMotion, LoopPreset, Motion, Preset};
use crate::text;
use crate::{Audio, Beat, Ease, Key, Shadow, Sound, Video, Within};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Un fichier à monter.
#[derive(Clone)]
pub enum Film {
    Video(Arc<Video>),
    Photo(Arc<Asset>),
}

impl Film {
    fn size(&self) -> (f32, f32) {
        match self {
            Film::Video(v) => (v.width as f32, v.height as f32),
            Film::Photo(a) => (a.image.width() as f32, a.image.height() as f32),
        }
    }

    fn name(&self) -> String {
        match self {
            Film::Video(v) => v.path.file_stem().map_or(v.name.clone(), |n| n.to_string_lossy().into_owned()),
            Film::Photo(a) => a.name.clone(),
        }
    }
}

/// Ce qu'on a vu à un instant d'une vidéo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub t: f64,
    /// Netteté.
    pub sharp: f32,
    /// Mouvement jusqu'à l'image d'après.
    pub stir: f32,
    /// 1 : bien exposé. 0 : presque noir, ou brûlé.
    pub light: f32,
}

/// La personne qu'on voit le mieux dans un fichier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Someone {
    pub t: f64,
    /// Part de l'image qu'elle occupe.
    pub share: f32,
    /// Où elle est, de gauche à droite : sa part dans chaque bande.
    pub bands: [f32; Someone::BANDS],
}

impl Someone {
    pub const BANDS: usize = 24;

    /// Vrai si c'est la même silhouette, à un petit mouvement près.
    fn like(&self, o: &Someone) -> bool {
        let far = |by: i32| {
            let at = |i: i32| if (0..Self::BANDS as i32).contains(&i) { o.bands[i as usize] } else { 0.0 };
            let both = |f: fn(f32, f32) -> f32| (0..Self::BANDS).map(|i| f(self.bands[i], at(i as i32 + by))).sum::<f32>();
            both(f32::min) / both(f32::max).max(1e-6)
        };
        (-3..=3).map(far).fold(0.0, f32::max) > 0.72
    }

    /// Où placer un cadre qui ne montre que la part `wide` de l'image, pour qu'il en montre le plus. De 0, à
    /// gauche, à 1.
    fn aim(&self, wide: f32) -> f32 {
        let inside = |from: f32| -> f32 {
            let (a, b) = (from * Self::BANDS as f32, (from + wide) * Self::BANDS as f32);
            // Le milieu du cadre compte plus que ses bords.
            let weight = |i: usize| {
                let x = i as f32 + 0.5;
                if x < a || x > b { 0.0 } else { 1.0 - 0.6 * ((x - (a + b) / 2.0) / (b - a)).abs() * 2.0 }
            };
            (0..Self::BANDS).map(|i| self.bands[i] * weight(i)).sum()
        };
        let best = (0..=40).map(|i| i as f32 / 40.0).map(|k| (k, inside(k * (1.0 - wide)))).fold((0.5, 0.0), |a, b| if b.1 > a.1 + 1e-6 { b } else { a });
        best.0
    }
}

/// Un fichier, une fois regardé.
#[derive(Clone)]
pub struct Seen {
    pub film: Film,
    pub moments: Vec<Moment>,
    pub someone: Option<Someone>,
    /// Son plus beau ciel, et à quel instant.
    pub sky: Option<(f64, Horizon)>,
}

/// Ce que la personne demande.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// La petite ligne au-dessus du titre.
    pub line: String,
    pub title: String,
    pub color: Color,
    /// Durée souhaitée. Le film est plus court s'il n'y a pas assez d'images.
    pub secs: f64,
    /// Plans courts, ou plans qui prennent leur temps.
    pub brisk: bool,
    pub aspect: Aspect,
}

/// Images regardées dans une vidéo, au plus.
const LOOKS: usize = 18;
/// Part de la hauteur de l'image : sous elle, un ciel ne laisse pas la place d'un titre.
const TIGHT: f32 = 0.11;
/// Côté de la petite image où l'on mesure la netteté.
const FINE: usize = 480;

fn measure(img: &Pixmap) -> (f32, f32, Vec<f32>) {
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let k = (FINE as f32 / iw.max(ih) as f32).min(1.0);
    let (w, h) = (((iw as f32 * k) as usize).max(8), ((ih as f32 * k) as usize).max(8));
    let v: Vec<f32> = reduce(img, w, h).v.iter().map(luma).collect();
    let mut sum = 0.0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            sum += (4.0 * v[i] - v[i - 1] - v[i + 1] - v[i - w] - v[i + w]).abs();
        }
    }
    let n = v.len() as f32;
    let (dark, burnt) = (v.iter().filter(|l| **l < 0.04).count() as f32 / n, v.iter().filter(|l| **l > 0.985).count() as f32 / n);
    let mean = v.iter().sum::<f32>() / n;
    let light = (1.0 - (dark - 0.25).max(0.0) * 1.6 - (burnt - 0.12).max(0.0) * 2.0).clamp(0.0, 1.0) * (mean / 0.12).min(1.0);
    let coarse = reduce(img, 48, 27).v.iter().map(luma).collect();
    (sum / n, light, coarse)
}

fn who(img: &Pixmap, t: f64, brain: &Brain) -> Option<Someone> {
    let m = brain.mask(img, None).ok()?;
    let (mut sum, mut vague, mut bands) = (0.0f32, 0.0f32, [0.0; Someone::BANDS]);
    for (i, v) in m.data.iter().enumerate() {
        let v = *v as f32 / 255.0;
        sum += v;
        bands[i % m.w * Someone::BANDS / m.w] += v / m.data.len() as f32;
        vague += (v > 0.2 && v < 0.8) as u8 as f32;
    }
    let share = sum / m.data.len() as f32;
    // Trop petite, on ne verrait pas l'éclair ; hésitante, son contour serait faux.
    ((0.015..0.55).contains(&share) && vague < sum * 0.25).then(|| Someone { t, share, bands })
}

/// Regarde un fichier. `brain` reconnaît les personnes. S'arrête si `go` devient faux.
pub fn look(film: &Film, brain: Option<&Brain>, go: &(dyn Fn() -> bool + Sync)) -> Option<Seen> {
    let mut out = Seen { film: film.clone(), moments: Vec::new(), someone: None, sky: None };
    let skies = |out: &mut Seen, img: &Pixmap, t: f64| {
        if let Some(h) = horizon(img).filter(|h| h.score > out.sky.as_ref().map_or(0.0, |s| s.1.score)) {
            out.sky = Some((t, h));
        }
    };
    let v = match film {
        Film::Photo(a) => {
            let k = 640.0 / a.image.width().max(a.image.height()) as f32;
            let img = a.level(k.min(1.0));
            let (sharp, light, _) = measure(img);
            out.moments.push(Moment { t: 0.0, sharp, stir: 0.0, light });
            skies(&mut out, img, 0.0);
            out.someone = brain.and_then(|b| who(img, 0.0, b));
            return Some(out);
        }
        Film::Video(v) => v,
    };
    let scale = (640.0 / v.width.max(v.height) as f32).min(1.0);
    let n = ((v.duration / 0.7) as usize).clamp(3, LOOKS);
    let gap = (2.0 / v.rate().max(1.0)).max(1.0 / 15.0);
    for k in 0..n {
        if !go() {
            return None;
        }
        let t = v.duration * (k as f64 + 0.5) / n as f64;
        let (Some(a), Some(b)) = (v.picture(t, scale), v.picture((t + gap).min(v.duration), scale)) else { continue };
        let (sharp, light, one) = measure(&a.image);
        let two = measure(&b.image).2;
        let stir = one.iter().zip(&two).map(|(a, b)| (a - b).abs()).sum::<f32>() / one.len() as f32;
        out.moments.push(Moment { t, sharp, stir, light });
        skies(&mut out, &a.image, t);
    }
    // Dans la brume, on ne sait plus où le ciel finit : le contour sauterait d'une image à l'autre.
    if let Some((t, h)) = &mut out.sky {
        let side = if *t + 1.2 < v.duration { 1.0 } else { -1.0 };
        let first = h.line;
        let mut jump = 0.0f32;
        for d in [0.1, 0.2, 0.3, 0.7, 1.2, 1.8] {
            let n = (*t + d * side).within(0.0, (v.duration - 0.05).max(0.0));
            let o = v.picture(n, scale).and_then(|p| horizon(&p.image)).map_or([0.0; Horizon::BANDS], |h| h.line);
            let mut off: Vec<f32> = first.iter().zip(&o).map(|(a, b)| (a - b).abs()).collect();
            off.sort_by(f32::total_cmp);
            // Les bandes qui bougent le plus : un passant n'en change que quelques-unes. Avec le temps, un plan
            // peut avancer un peu.
            let worst = off[Horizon::BANDS * 3 / 4..].iter().sum::<f32>() / (Horizon::BANDS / 4) as f32;
            jump = jump.max(worst - 0.03 * (d - 0.3).max(0.0) as f32);
            // Le titre doit se lire du début à la fin : on garde le décor là où il monte le plus haut.
            h.line.iter_mut().zip(&o).for_each(|(a, b)| *a = a.min(*b));
        }
        h.score *= 1.0 - ((jump - 0.03) / 0.15).clamp(0.0, 1.0);
    }
    if let Some(b) = brain {
        let mut best = out.moments.clone();
        best.sort_by(|a, b| grade(b, &out.moments).total_cmp(&grade(a, &out.moments)));
        for m in best.iter().take(3) {
            if !go() {
                return None;
            }
            let at = |t: f64| v.picture(t, scale).and_then(|p| who(&p.image, m.t, b));
            // Un rocher pris pour quelqu'un change de forme d'une image à l'autre ; une personne, non.
            let later = if m.t + 0.3 < v.duration { m.t + 0.3 } else { m.t - 0.3 };
            let seen = at(m.t).filter(|a| at(later).is_some_and(|b| a.like(&b)));
            if seen.is_some_and(|s| out.someone.is_none_or(|o| s.share > o.share)) {
                out.someone = seen;
            }
        }
    }
    v.release();
    Some(out)
}

impl Project {
    /// Les instants de ce short qui feraient une bonne couverture, le meilleur d'abord : nets, bien éclairés, sans
    /// geste flou. Vide s'il n'y a pas de vidéo. S'arrête si `go` devient faux.
    pub fn poses(&self, go: &dyn Fn() -> bool) -> Vec<f64> {
        const MANY: usize = 10;
        let mut all: Vec<Moment> = Vec::new();
        let films: Vec<&Layer> = self.scenes[0].layers.iter().filter(|l| l.take().is_some()).collect();
        let long = films.iter().map(|l| l.end).fold(0.0, f64::max);
        for k in 0..MANY {
            // Ni la toute première image, ni la dernière : on y ouvre ou ferme la bouche.
            let t = long * (k as f64 + 0.5) / MANY as f64;
            let Some(l) = films.iter().find(|l| l.start <= t && l.end > t) else { continue };
            let Kind::Image(ImageProps { asset, video: Some(take), .. }) = &l.kind else { continue };
            let Some(v) = self.videos.get(asset) else { continue };
            if !go() {
                return Vec::new();
            }
            let scale = (640.0 / v.width.max(v.height) as f32).min(1.0);
            let at = take.source(t - l.start, v.duration);
            let next = (at + (2.0 / v.rate().max(1.0)).max(1.0 / 15.0)).min(v.duration);
            let (Some(a), Some(b)) = (v.picture(at, scale), v.picture(next, scale)) else { continue };
            let (sharp, light, one) = measure(&a.image);
            let two = measure(&b.image).2;
            let stir = one.iter().zip(&two).map(|(a, b)| (a - b).abs()).sum::<f32>() / one.len() as f32;
            all.push(Moment { t, sharp, stir, light });
        }
        // Ici, moins ça bouge, mieux c'est.
        let most = all.iter().map(|m| m.sharp).fold(1e-6, f32::max);
        let worth = |m: &Moment| m.sharp / most + 0.3 * m.light - (m.stir / 0.04).min(1.0) * 0.4;
        all.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
        all.into_iter().map(|m| m.t).collect()
    }
}

/// Qualité d'un instant : net, bien exposé, avec un peu de mouvement mais sans secousse.
fn grade(m: &Moment, all: &[Moment]) -> f32 {
    let most = all.iter().map(|m| m.sharp).fold(1e-6, f32::max);
    let alive = (m.stir / 0.02).min(1.0) * (1.0 - ((m.stir - 0.06) / 0.1).clamp(0.0, 1.0));
    0.55 * m.sharp / most + 0.15 * (m.sharp / 0.06).min(1.0) + 0.2 * m.light + 0.1 * alive - if m.stir > 0.16 { 0.5 } else { 0.0 }
}

/// Un passage choisi dans un fichier.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pick {
    film: usize,
    from: f64,
}

/// Les fichiers, et ce qu'on y a déjà pris.
struct Stock<'a> {
    seen: &'a [Seen],
    taken: Vec<Vec<(f64, f64)>>,
}

impl Stock<'_> {
    /// Meilleur passage libre de ce fichier, avec sa note. `near` : autour de cet instant.
    fn best(&self, i: usize, len: f64, near: Option<f64>, rate: &dyn Fn(&Moment, &[Moment]) -> f32) -> Option<(f64, f32)> {
        let s = &self.seen[i];
        let Film::Video(v) = &s.film else {
            return (self.taken[i].len() < 2).then(|| (0.0, s.moments.first().map_or(0.0, |m| rate(m, &s.moments)) - 0.2 * self.taken[i].len() as f32));
        };
        // La toute dernière image d'un fichier manque parfois.
        let last = v.duration - len - 0.05;
        if last < 0.0 {
            return None;
        }
        let free = |a: f64| self.taken[i].iter().all(|(x, y)| a > y + 0.15 || a + len < x - 0.15);
        let starts = s.moments.iter().flat_map(|m| [m.t - len / 2.0, m.t - 0.08, m.t]).chain(near.map(|t| t - len / 2.0));
        let mut out: Option<(f64, f32)> = None;
        for a in starts.map(|a| a.within(0.0, last)) {
            if !free(a) || near.is_some_and(|t| t < a - 0.6 || t > a + len + 0.6) {
                continue;
            }
            let inside: Vec<f32> = s.moments.iter().filter(|m| m.t > a - 0.2 && m.t < a + len + 0.2).map(|m| rate(m, &s.moments)).collect();
            if inside.is_empty() {
                continue;
            }
            let worst = inside.iter().copied().fold(f32::MAX, f32::min);
            let note = 0.6 * inside.iter().sum::<f32>() / inside.len() as f32 + 0.4 * worst;
            if out.is_none_or(|o| note > o.1) {
                out = Some((a, note));
            }
        }
        out
    }

    fn take(&mut self, i: usize, from: f64, len: f64) -> Pick {
        self.taken[i].push((from, from + len));
        Pick { film: i, from }
    }
}

/// Durées des plans, en temps. Elles se répètent.
const BRISK: [f64; 17] = [2.0, 1.0, 1.0, 2.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 2.0, 1.0, 1.0, 1.0, 1.0];
const CALM: [f64; 8] = [4.0, 2.0, 2.0, 4.0, 2.0, 2.0, 3.0, 1.0];

/// Un temps entre 0,36 et 0,75 s : au-delà, on compte double ou moitié.
fn unit(b: Beat) -> f64 {
    let mut p = b.period();
    while p < 0.36 {
        p *= 2.0;
    }
    while p > 0.75 {
        p /= 2.0;
    }
    p
}

/// Où commencer dans la musique pour qu'elle monte au moment où le film s'ouvre : sur un temps.
fn drop_of(a: &Audio, b: Beat, lead: f64, total: f64) -> f64 {
    let p = b.period();
    let first = b.first.rem_euclid(p);
    let last = (a.duration() - total).max(0.0);
    let loud = |from: f64, to: f64| {
        let r = |t: f64| ((t * crate::audio::RATE as f64) as usize).min(a.pcm.len());
        let part = &a.pcm[r(from)..r(to)];
        let sum: f64 = part.iter().step_by(7).map(|f| (f[0] as f64 / 32768.0).powi(2) + (f[1] as f64 / 32768.0).powi(2)).sum();
        (sum / (part.len() / 7).max(1) as f64).sqrt()
    };
    let mut best = (first, 0.0);
    let mut t = first;
    while t <= last + 1e-6 {
        let (before, after) = (loud(t, t + lead), loud(t + lead, t + lead + 4.0));
        // Une vraie montée vaut mieux que le début du morceau ; sinon, le début convient très bien.
        let note = (after - before * 1.25) + if t < p * 1.5 { 0.03 } else { 0.0 };
        if note > best.1 && before > 0.005 {
            best = (t, note);
        }
        t += p;
    }
    best.0
}

/// Un plan placé dans le film.
struct Shot {
    pick: Pick,
    start: f64,
    end: f64,
    flash: Option<Flash>,
}

fn key<T>(t: f64, v: T) -> Key<T> {
    Key { t, v, ease: Ease::Linear }
}

/// Fait le film. Rien si aucun fichier ne convient.
pub fn build(seen: &[Seen], music: Option<&Arc<Audio>>, wish: &Wish) -> Option<Project> {
    let mut p = Project::fresh(wish.aspect);
    let beat = music.and_then(|a| a.rhythm.beat);
    let u = beat.map_or(0.5, unit);
    let ceil = |s: f64| (s / u - 1e-6).ceil() * u;
    let mut stock = Stock { seen, taken: vec![Vec::new(); seen.len()] };

    // L'ouverture : le titre s'allume deux fois, lettre par lettre, puis reste.
    let title = wish.title.trim().to_uppercase();
    let letters = title.chars().filter(|c| !c.is_whitespace()).count();
    let turn = ceil((letters as f64 * 0.1).max(0.35));
    let opening = if letters > 0 { (turn * 2.0 + u).max(ceil(2.2)) } else { ceil(1.5) };
    // Recadré, un beau ciel peut devenir trop étroit pour un titre.
    let full = (p.width as f32, p.height as f32);
    let score = |i: &usize| {
        seen[*i].sky.as_ref().map_or(0.0, |s| {
            let size = seen[*i].film.size();
            let room = (highest(&skyline(&s.1, size, full, 0.0, 0.9)) + lift(&s.1, size, full)) / full.1;
            s.1.score * ((room - TIGHT) / (TIGHT * 0.6)).clamp(0.0, 1.0)
        })
    };
    let fits = |i: &usize| !matches!(&seen[*i].film, Film::Video(v) if v.duration < opening + 0.05);
    let first = (0..seen.len()).filter(fits).max_by(|a, b| {
        // Un ciel d'abord ; sinon quelqu'un, derrière qui glisser le titre ; sinon l'ordre des fichiers.
        // Une caméra qui tourne emporterait le ciel : un plan posé vaut mieux.
        let note = |i: &usize| {
            let s = &seen[*i];
            let stir = s.moments.iter().map(|m| m.stir).sum::<f32>() / s.moments.len().max(1) as f32;
            score(i) + if s.someone.is_some() && score(i) < 0.25 { 0.12 } else { 0.0 } - (stir * 14.0).min(0.6) - *i as f32 * 1e-4
        };
        note(a).total_cmp(&note(b))
    });
    let first = first.or_else(|| (0..seen.len()).max_by(|a, b| length(&seen[*a]).total_cmp(&length(&seen[*b]))))?;
    let at = if score(&first) > 0.25 { seen[first].sky.as_ref().map(|s| s.0) } else { seen[first].someone.map(|s| s.t) };
    let opening = opening.min(length(&seen[first]));
    let from = stock.best(first, opening, at, &grade).or_else(|| stock.best(first, opening, None, &grade)).map_or(0.0, |b| b.0);
    let mut shots = vec![Shot { pick: stock.take(first, from, opening), start: 0.0, end: opening, flash: None }];

    // La fin : un plan calme, choisi avant les autres dans la deuxième moitié des fichiers.
    let calm = |m: &Moment, all: &[Moment]| grade(m, all) - (m.stir / 0.03).min(2.0) * 0.35;
    let close = ceil(if wish.brisk { 2.0 } else { 3.0 });
    let end = (seen.len() / 2..seen.len())
        .filter(|i| seen.len() < 3 || *i != first)
        .filter_map(|i| Some((i, stock.best(i, close, None, &calm)?)))
        .max_by(|a, b| a.1.1.total_cmp(&b.1.1));
    let last = end.map(|(i, (from, _))| stock.take(i, from, close));

    // Entre les deux, les fichiers se suivent dans leur ordre, et reviennent tant qu'il leur reste un bon passage.
    let until = (ceil(wish.secs) - if last.is_some() { close } else { 0.0 }).max(opening);
    let steps: &[f64] = if wish.brisk { &BRISK } else { &CALM };
    let (mut now, mut next, mut lit) = (opening, 0, 0usize);
    let mut k = 0;
    while now < until - 1e-6 {
        let len = (steps[k % steps.len()] * u).min(until - now);
        // Un demi-temps trop court ne se voit pas.
        let len = if len < 0.17 { len.max(until - now).min(u) } else { len };
        let before = shots.last().map(|s| s.pick.film);
        let mut found = None;
        for j in 0..seen.len() {
            let i = (next + j) % seen.len();
            if Some(i) == before && seen.len() > 1 {
                continue;
            }
            let want = seen[i].someone.map(|s| s.t).filter(|_| k - lit.min(k) >= 2 && len >= u * 0.99);
            let got = want.and_then(|t| stock.best(i, len, Some(t), &grade)).or_else(|| stock.best(i, len, None, &grade));
            if let Some((from, note)) = got.filter(|g| g.1 > 0.2 || seen.len() < 3) {
                found = Some((i, from, note));
                break;
            }
        }
        let Some((i, from, _)) = found else { break };
        next = i + 1;
        let pick = stock.take(i, from, len);
        // Un éclair, pas plus d'un plan sur trois : sur la personne si on la voit là, sinon sur le décor.
        let near = |t: f64| matches!(seen[i].film, Film::Photo(_)) || t > from - 0.5 && t < from + len + 0.5;
        let long = len > u * 1.5;
        let flash = (k >= lit + 3 && len >= u * 0.99)
            .then(|| {
                let (at, dur) = (if long { u as f32 } else { 0.0 }, (u * 0.75).min(0.4) as f32);
                if seen[i].someone.is_some_and(|s| near(s.t) && s.share > 0.03) {
                    Some(Flash { on: FlashOn::Subject, at, dur, ..Flash::default() })
                } else if seen[i].sky.as_ref().is_some_and(|s| near(s.0) && s.1.score > 0.3) {
                    Some(Flash { on: FlashOn::Scenery, at, dur, slices: long, ..Flash::default() })
                } else {
                    None
                }
            })
            .flatten();
        if flash.is_some() {
            lit = k;
        }
        shots.push(Shot { pick, start: now, end: now + len, flash });
        now += len;
        k += 1;
    }
    if let Some(pick) = last {
        shots.push(Shot { pick, start: now, end: now + close, flash: None });
        now += close;
    }

    // Les plans.
    let (w, h) = (p.width as f32, p.height as f32);
    let known: Vec<u64> = seen
        .iter()
        .enumerate()
        .map(|(i, s)| match &s.film {
            _ if !shots.iter().any(|s| s.pick.film == i) => 0,
            Film::Video(v) => p.keep_video(v.clone()),
            Film::Photo(a) => p.keep_asset(a.clone()),
        })
        .collect();
    let mut layers = Vec::new();
    for (n, s) in shots.iter().enumerate() {
        let one = &seen[s.pick.film];
        let (iw, ih) = one.film.size();
        let k = (w / iw).max(h / ih);
        let size = vec2(iw * k, ih * k);
        let take = matches!(one.film, Film::Video(_)).then(|| Take { from: s.pick.from, muted: true, ..Take::default() });
        let kind = Kind::Image(ImageProps { video: take, flash: s.flash, ..ImageProps::new(known[s.pick.film], size) });
        let mut l = Layer::new(p.new_id(), &one.film.name(), kind, s.start, s.end);
        // Recadré, le plan garde la personne dans l'image.
        let aim = one.someone.filter(|_| size.x > w * 1.01).map_or(0.5, |s| s.aim(w / size.x));
        let down = one.sky.as_ref().filter(|s| n == 0 && s.1.score > 0.25).map_or(0.0, |s| lift(&s.1, one.film.size(), (w, h)));
        l.pos = vec2(w / 2.0 + (0.5 - aim) * (size.x - w), h / 2.0 + down).into();
        // Une lente avancée, puis un recul au plan d'après.
        let far = 1.0 + 0.035 * (s.end - s.start).min(2.5) as f32;
        let (a, b) = if n % 2 == 0 { (1.0, far) } else { (far, 1.0) };
        let again = matches!(one.film, Film::Photo(_)) && shots[..n].iter().any(|o| o.pick.film == s.pick.film);
        let z = if again { 1.3 } else { 1.0 };
        l.scale.keys = vec![key(0.0, vec2(a * z, a * z)), key(s.end - s.start, vec2(b * z, b * z))];
        l.scale.v = vec2(a * z, a * z);
        layers.push(l);
    }
    if let Some(l) = layers.last_mut() {
        l.exit = Some(Motion::new(Preset::Fade, 0.8));
    }

    // Le titre, glissé derrière le décor ou derrière la personne.
    if letters > 0 || !wish.line.trim().is_empty() {
        let l = &layers[0];
        let shift = (w / 2.0 - l.pos.v.x, l.pos.v.y - h / 2.0, seen[first].film.size());
        layers.extend(titles(&mut p, &seen[first], shift, &title, wish, opening, turn));
    }

    // Les passages : des coupes franches surtout, parfois un défilé vertical ou un fondu court.
    let mut since = 0;
    for (n, pair) in shots.windows(2).enumerate() {
        let (a, b) = (&pair[0], &pair[1]);
        let room = (a.end - a.start).min(b.end - b.start);
        let ends = n + 2 == shots.len();
        since += 1;
        let blind = b.flash.is_some_and(|f| f.at < 0.1);
        let kind = match n {
            0 => TransitionKind::Roll,
            _ if ends => TransitionKind::Fade,
            _ if room < u * 0.99 || blind || since < 4 => continue,
            _ if n / 4 % 2 == 0 => TransitionKind::Roll,
            _ => TransitionKind::Fade,
        };
        since = 0;
        let dur = if ends { 0.5 } else { (u * 0.6).min(0.3) }.min(room * 0.7);
        let dir = if n % 2 == 0 { Dir::Up } else { Dir::Down };
        let t = Transition { kind, dir, dur: dur as f32, ..Transition::of(kind) };
        let mut l = Layer::new(p.new_id(), "Transition", Kind::Pass(t), b.start - dur / 2.0, b.start + dur / 2.0);
        l.still = true;
        layers.push(l);
    }
    p.scenes[0].layers.extend(layers);

    if let Some(a) = music {
        let from = beat.map_or(0.0, |b| drop_of(a, b, opening, now));
        let id = p.keep_audio(a.clone());
        let mut s = Sound::new(p.new_id(), id, a, 0.0);
        (s.start, s.offset, s.len) = (0.0, from, now.min(a.duration() - from));
        s.fade_out = 1.4f64.min(s.len / 2.0) as f32;
        p.sounds.push(s);
    }
    p.name = if title.is_empty() { "Montage".into() } else { wish.title.trim().into() };
    p.fit_length();
    Some(p)
}

fn length(s: &Seen) -> f64 {
    if let Film::Video(v) = &s.film { (v.duration - 0.05).max(0.1) } else { 60.0 }
}

/// La ligne d'horizon dans une image de `w` × `h` que le plan remplit, sur la largeur `wide` du titre. `dx` : décalage du plan.
fn skyline(sky: &Horizon, (iw, ih): (f32, f32), (w, h): (f32, f32), dx: f32, wide: f32) -> Vec<f32> {
    let k = (w / iw).max(h / ih);
    let (sw, sh) = (iw * k, ih * k);
    let at = |x: f32| ((x + dx + (sw - w) / 2.0) / sw * Horizon::BANDS as f32).within(0.0, Horizon::BANDS as f32 - 1.0) as usize;
    (0..24).map(|i| sky.line[at(w * (0.5 + wide * (i as f32 / 23.0 - 0.5)))] * sh - (sh - h) / 2.0).collect()
}

/// De combien descendre un plan plus haut que l'image, pour que son ciel laisse la place d'un titre.
fn lift(sky: &Horizon, size: (f32, f32), (w, h): (f32, f32)) -> f32 {
    let spare = (size.1 * (w / size.0).max(h / size.1) - h) / 2.0;
    (h * 0.38 - highest(&skyline(sky, size, (w, h), 0.0, 0.9))).within(0.0, spare.max(0.0))
}

fn middle(part: &[f32]) -> f32 {
    let mut v = part.to_vec();
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// Là où le décor monte le plus haut, sur la largeur d'une lettre.
fn highest(line: &[f32]) -> f32 {
    line.chunks(4).map(middle).fold(f32::MAX, f32::min)
}

/// La petite ligne manuscrite et le grand mot. `shift` : décalage du plan recadré, et sa taille d'origine.
fn titles(p: &mut Project, seen: &Seen, (dx, dy, (iw, ih)): (f32, f32, (f32, f32)), title: &str, wish: &Wish, secs: f64, turn: f64) -> Vec<Layer> {
    let (w, h) = (p.width as f32, p.height as f32);
    let sky = seen.sky.as_ref().filter(|s| s.1.score > 0.25 && highest(&skyline(&s.1, (iw, ih), (w, h), dx, 0.9)) + dy > h * TIGHT).map(|s| &s.1);
    let mut big = TextProps::new(title, if w > h { "Archivo Expanded" } else { "Anton" }, if w > h { 900 } else { 400 }, 100.0);
    let area = |t: &TextProps| text::layout(t).area.map_or((1.0, 1.0), |a| (a.w().max(1.0), a.h().max(1.0)));
    let (tw, _) = area(&big);
    // Hauteur des capitales, en part de la taille.
    let caps = if w > h { 0.7 } else { 0.86 };
    big.size = (100.0 * w * 0.9 / tw).min(h * if w > h { 0.4 } else { 0.24 } / caps);
    let mut tall = big.size * caps;
    // Le mot mord sur le décor d'un bon quart de sa hauteur, là où la ligne d'horizon passe dans l'image recadrée.
    let small_of = |tall: f32| tall.min(w * 0.2).max(h * 0.05) * 0.62;
    let y = match sky {
        Some(s) => {
            let wide = (tw * big.size / 100.0 / w).min(0.9);
            let line: Vec<f32> = skyline(s, (iw, ih), (w, h), dx, wide).into_iter().map(|y| y + dy).collect();
            // Un grand arbre ne doit pas avaler une lettre : partout, on voit au moins la moitié du mot.
            let high = highest(&line);
            let most = (high - h * 0.05) / (0.5 + 0.62 * 1.1);
            let to = tall.min(most.max(tall * 0.5));
            big.size *= to / tall;
            tall = to;
            (middle(&line) - tall * 0.22).min(high)
        }
        None if seen.someone.is_some() => h * 0.32,
        None => h * 0.46,
    };
    let small = small_of(tall);
    let y = y.within(small * 1.1 + tall / 2.0 + h * 0.05, h * 0.75);
    let tuck = match sky {
        Some(_) => Some(Tuck::Sky),
        None => seen.someone.map(|_| Tuck::Subject),
    };
    let mut out = Vec::new();
    if !title.is_empty() {
        let mut l = Layer::new(p.new_id(), "Titre", Kind::Text(big), 0.0, secs);
        l.pos = vec2(w / 2.0, y).into();
        l.fill = Fill::solid(wish.color);
        l.tuck = tuck;
        l.enter = Some(Motion::new(Preset::Fade, 0.2));
        l.repeat = Some(LoopMotion { speed: (1.0 / turn) as f32, times: 2, ..LoopMotion::new(LoopPreset::Light) });
        out.push(l);
    }
    if !wish.line.trim().is_empty() {
        let line = TextProps { fit: w * 0.8, ..TextProps::new(wish.line.trim(), "Allura", 400, small) };
        let mut l = Layer::new(p.new_id(), "Petite ligne", Kind::Text(line), 0.0, secs);
        l.pos = vec2(w / 2.0, y - tall / 2.0 - small * 0.52).into();
        // Sur un ciel clair, une encre sombre ; ailleurs, du blanc.
        let pale = sky.is_some_and(|s| s.light > 0.7);
        l.fill = Fill::solid(if pale { Color::hex(0x1D1F26) } else { Color::WHITE });
        if !pale {
            l.shadow = Some(Shadow { color: Color::BLACK.alpha(110), offset: vec2(0.0, 2.0), blur: small * 0.25 });
        }
        l.enter = Some(Motion::new(Preset::Fade, 0.5));
        out.push(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(sky: bool, who: bool) -> Seen {
        let film = Film::Photo(Arc::new(Asset::plain(Pixmap::new(1600, 900).unwrap())));
        let line = [0.5; Horizon::BANDS];
        Seen {
            film,
            moments: vec![Moment { t: 0.0, sharp: 0.05, stir: 0.0, light: 1.0 }],
            someone: who.then_some(Someone { t: 0.0, share: 0.1, bands: std::array::from_fn(|i| if i == 19 { 0.1 } else { 0.0 }) }),
            sky: sky.then_some((0.0, Horizon { score: 0.8, line, light: 0.9 })),
        }
    }

    fn clip(secs: f64, blurred: std::ops::Range<f64>) -> Seen {
        let v = Arc::new(Video::lost("a.mp4".into(), 1920, 1080, secs));
        let at = (0..(secs / 0.5) as usize).map(|i| i as f64 * 0.5 + 0.25);
        let moments = at.map(|t| Moment { t, sharp: if blurred.contains(&t) { 0.005 } else { 0.05 }, stir: 0.02, light: 1.0 }).collect();
        Seen { film: Film::Video(v), moments, someone: None, sky: None }
    }

    fn wish() -> Wish {
        Wish { line: "Un été au".into(), title: "campus".into(), color: Color::hex(0xE01B24), secs: 12.0, brisk: true, aspect: Aspect::Tall }
    }

    fn shots(p: &Project) -> Vec<&Layer> {
        p.scenes[0].layers.iter().filter(|l| matches!(l.kind, Kind::Image(_))).collect()
    }

    #[test]
    fn a_film_follows_the_beat_without_a_hole() {
        let seen: Vec<Seen> = (0..8).map(|i| photo(i == 3, i % 2 == 0)).chain([clip(9.0, 0.0..4.0)]).collect();
        let p = build(&seen, None, &wish()).unwrap();
        let all = shots(&p);
        assert!((p.duration() - 12.0).abs() < 1e-6, "{}", p.duration());
        assert!(all.len() > 12, "{} plans", all.len());
        for w in all.windows(2) {
            assert!((w[0].end - w[1].start).abs() < 1e-9);
            let (Kind::Image(a), Kind::Image(b)) = (&w[0].kind, &w[1].kind) else { panic!() };
            assert_ne!(a.asset, b.asset);
        }
        // Chaque coupe tombe sur un temps ou un demi-temps.
        assert!(all.iter().all(|l| (l.start / 0.25).fract() < 1e-6), "{:?}", all.iter().map(|l| l.start).collect::<Vec<_>>());
        // Le film s'ouvre sur le ciel, et le mot passe derrière le décor.
        let Kind::Image(first) = &all[0].kind else { panic!() };
        let Film::Photo(a) = &seen[3].film else { panic!() };
        assert!(Arc::ptr_eq(&p.assets[&first.asset], a));
        let title = p.scenes[0].layers.iter().find(|l| l.name == "Titre").unwrap();
        assert_eq!((title.tuck, title.repeat.unwrap().times), (Some(Tuck::Sky), 2));
        assert!(title.end <= all[1].start + 1e-9 && title.repeat.unwrap().speed * title.len() as f32 > 2.0);
        // Des éclairs, mais jamais sur deux plans de suite.
        let lit: Vec<bool> = all.iter().map(|l| matches!(&l.kind, Kind::Image(i) if i.flash.is_some())).collect();
        assert!(lit.iter().any(|l| *l) && !lit.windows(2).any(|w| w[0] && w[1]));
        // Les vidéos se taisent, leurs passages flous restent dehors.
        for l in &all {
            if let Some(t) = l.take() {
                assert!(t.muted && t.from > 3.6 && t.from + l.len() < 9.0, "{}", t.from);
            }
        }
    }

    #[test]
    fn a_lonely_short_clip_still_makes_a_film() {
        for secs in [0.4, 1.5, 3.0, 7.0] {
            let p = build(&[clip(secs, 0.0..0.0)], None, &wish()).unwrap();
            let all = shots(&p);
            assert!(!all.is_empty() && p.duration() > 0.2, "{secs}");
            assert!(all.iter().all(|l| l.take().unwrap().from + l.len() <= secs + 1e-6), "{secs}");
        }
        assert!(build(&[], None, &wish()).is_none());
        // Sans titre, il n'y a que des images.
        let bare = Wish { line: String::new(), title: "  ".into(), ..wish() };
        let p = build(&[photo(false, false), clip(5.0, 0.0..0.0)], None, &bare).unwrap();
        assert!(p.layers().all(|l| l.text().is_none()));
    }

    #[test]
    fn a_person_stays_in_a_narrow_frame() {
        let p = build(&[photo(false, true)], None, &wish()).unwrap();
        let l = shots(&p)[0];
        let Kind::Image(i) = &l.kind else { panic!() };
        // Elle est à droite dans la photo : le plan glisse vers la gauche, sans laisser de vide.
        let (w, size) = (p.width as f32, i.size.v);
        assert!(l.pos.v.x < w / 2.0 - 200.0 && l.pos.v.x + size.x / 2.0 >= w - 0.5, "{:?}", l.pos.v);
        assert_eq!(p.scenes[0].layers.iter().find(|l| l.name == "Titre").unwrap().tuck, Some(Tuck::Subject));
    }
}
