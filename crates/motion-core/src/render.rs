//! Le moteur de rendu : une image du projet à un instant donné, à n'importe quelle taille.
//! L'aperçu et l'export passent par la même fonction.

use crate::Within;
use crate::camera;
use crate::cloud::Lens;
use crate::follow;
use crate::geom::{Box2, Proj, polygon};
use crate::gpu::{self, Gpu};
use crate::model::*;
use crate::pass::{self, Pass};
use crate::relief::Lit;
use crate::scene::{self, Geom, Item, Paint, Pictures, View};
use crate::video::Homo;
use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::{
    BlendMode, FillRule, GradientStop, LinearGradient, Mask, PathBuilder, Pixmap, PixmapPaint, Point,
    RadialGradient, Rect, Shader, SpreadMode, Transform,
};

mod grading;
mod sheet;
mod surface;
use surface::Surface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Lecture en temps réel : moins d'échantillons dans le flou de mouvement.
    Draft,
    Full,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub transparent: bool,
    pub quality: Quality,
    /// Montrer où agit cette correction de l'étalonnage de ce calque, au lieu de l'appliquer.
    pub show: Option<(u64, usize)>,
}

impl Options {
    /// Taille de sortie donnée par sa largeur, en gardant les proportions du projet.
    pub fn fit(p: &Project, width: u32) -> Options {
        let height = (width as f64 * p.height as f64 / p.width as f64).round() as u32;
        Options {
            width: width.max(1),
            height: height.max(1),
            fps: p.fps as f64,
            transparent: false,
            quality: Quality::Full,
            show: None,
        }
    }
}

/// Part de l'intervalle entre deux images pendant laquelle l'obturateur est ouvert.
const SHUTTER: f64 = 0.6;

pub fn render(p: &Project, t: f64, o: &Options) -> Pixmap {
    let mut dst = Pixmap::new(o.width.max(1), o.height.max(1)).expect("taille non nulle");
    let Some((i, lt)) = p.locate(t) else { return dst };
    let pictures = if o.quality == Quality::Full { Pictures::Exact } else { Pictures::Light };
    let view = View { pictures, show: o.show, ..View::new(p, o.width as f32 / p.width as f32) };
    let split = p.has_low() && turning(p, i, lt) > 0.0;
    let p = if split {
        for (k, (part, over)) in p.slices(i).into_iter().enumerate() {
            if k == 0 {
                scenes(&mut dst, &part.flat(), i, lt, view, o);
            } else {
                let mut b = Pixmap::new(o.width, o.height).unwrap();
                scenes(&mut b, &part.flat(), i, lt, view, &Options { transparent: true, ..o.clone() });
                dst.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
            let mut film = Project { whole: None, ..part };
            film.whole_mut().layers = over;
            let film = &*film.flat();
            above(&mut dst, film, t, view, o);
        }
        let mut p = p.clone();
        p.whole.as_mut().unwrap().layers.retain(|l| !l.low);
        Cow::Owned(p.flat().into_owned())
    } else {
        match p.lent(i) {
            Cow::Borrowed(p) => p.flat(),
            Cow::Owned(p) => Cow::Owned(p.flat().into_owned()),
        }
    };
    let p = &*p;
    if !split {
        scenes(&mut dst, p, i, lt, view, o);
    }
    above(&mut dst, p, t, view, o);
    crate::captions::draw(&mut dst, p, t, view.k);
    if p.grain > 0.0 && !o.transparent {
        grain(&mut dst, p.grain, view.k);
    }
    dst
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Le rond qui va remplir l'image, en pixels de sortie : le plus grand de la scène, là où il est, avec sa couleur.
/// Sans rond, il part du milieu, dans la couleur la plus vive des deux scènes.
fn disc(p: &Project, s: &Scene, all: &[&Layer], lt: f64, view: View, vivid: impl Fn() -> Option<Color>) -> (Color, f32, f32, f32) {
    let round = |l: &&&Layer| match &l.kind {
        Kind::Shape(k) => k.shape == ShapeKind::Ellipse && l.fill.mode != FillMode::None && l.fill.c1.at(lt - l.start).a == 255 && l.active_at(lt),
        _ => false,
    };
    let sized = all.iter().filter(round).filter_map(|l| {
        let t = lt - l.start;
        let lens = s.lens(l, lt, view.w, view.h)?;
        let b = scene::place(p, l, t, view.through(&lens));
        Some((l.fill.c1.at(t), (b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0, b.w().min(b.h()) / 2.0))
    });
    sized.max_by(|a, b| a.3.total_cmp(&b.3)).unwrap_or_else(|| {
        let c = vivid().unwrap_or(Color::BLACK);
        (c, view.w * view.k / 2.0, view.h * view.k / 2.0, 0.0)
    })
}

/// La couleur la plus vive de ces scènes.
fn vivid(scenes: &[&Scene]) -> Option<Color> {
    let mut all = Vec::new();
    scenes.iter().for_each(|s| (*s).clone().for_each_color(&mut |c| all.push(*c)));
    all.into_iter().filter(|c| c.a == 255).max_by_key(strength)
}

fn strength(c: &Color) -> u8 {
    c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b)
}

/// La couleur la plus vive de ce qu'une transition fait partir et arriver.
fn vivid_around(s: &Scene, pass: &Layer) -> Option<Color> {
    let mid = pass.seam();
    let mut all = Vec::new();
    for l in under(s, Some(pass.id), mid).filter(|l| l.active_at(mid) || l.active_at(mid - 0.05)) {
        l.clone().for_each_color(&mut |c| all.push(*c));
    }
    all.into_iter().filter(|c| c.a == 255).max_by_key(strength)
}

/// Couleur d'un calque de transition qui n'en a pas reçu.
fn accent_of(s: &Scene, pass: &Layer) -> Color {
    vivid_around(s, pass).filter(|c| strength(c) > 70).unwrap_or(crate::templates::BLUE)
}

/// Couleur d'une transition qui n'en a pas reçu : celle des scènes, si l'une est franche.
pub(crate) fn accent(scenes: &[&Scene]) -> Color {
    vivid(scenes).filter(|c| strength(c) > 70).unwrap_or(crate::templates::BLUE)
}

/// Ce qui passe sur tout le film, devant les scènes.
fn above(dst: &mut Pixmap, p: &Project, t: f64, view: View, o: &Options) {
    let Some(w) = &p.whole else { return };
    // Une transition posée là mélange ce qui passe sur tout le film ; les scènes restent dessous.
    let pass = w.layers.iter().any(|l| matches!(l.kind, Kind::Pass(_)) && l.active_at(t));
    let base = pass.then(|| dst.clone());
    stack(dst, p, w, None, t, view, base.as_ref(), o);
}

/// Où en est la transition qui suit la scène `i` : zéro tant qu'elle n'a pas commencé.
fn turning(p: &Project, i: usize, lt: f64) -> f32 {
    let s = &p.scenes[i];
    if i + 1 >= p.scenes.len() || s.transition.kind == TransitionKind::Cut {
        return 0.0;
    }
    let dur = (s.transition.dur as f64).min(s.duration).max(1e-3);
    ((lt - (s.duration - dur)) / dur).clamp(0.0, 1.0) as f32
}

/// La scène `i`, ou son passage à la suivante.
fn scenes(dst: &mut Pixmap, p: &Project, i: usize, lt: f64, view: View, o: &Options) {
    let s = &p.scenes[i];
    let next = p.scenes.get(i + 1);
    let cam = |lt: f64| View {
        zoom: 1.0 + s.drift * (lt / s.duration.max(0.01)) as f32,
        ..view
    };

    let tr = &s.transition;
    let dur = (tr.dur as f64).min(s.duration).max(1e-3);
    let progress = |lt: f64| ((lt - (s.duration - dur)) / dur).clamp(0.0, 1.0) as f32;
    let q = turning(p, i, lt);

    if !o.transparent {
        background(dst, &s.background, lt);
    }
    match (next, tr.kind) {
        (Some(n), kind) if q > 0.0 && kind != TransitionKind::Cut => {
            let first = |alpha: f32, dst: &mut Pixmap, area: Option<Rect>| {
                // Première image de la scène suivante, posée par-dessus.
                let mut b = Pixmap::new(o.width, o.height).unwrap();
                if !o.transparent {
                    background(&mut b, &n.background, 0.0);
                }
                content(&mut b, p, n, 0.0, view, o);
                match area {
                    None => {
                        let paint = PixmapPaint { opacity: alpha, ..Default::default() };
                        dst.draw_pixmap(0, 0, b.as_ref(), &paint, Transform::identity(), None);
                    }
                    Some(r) => {
                        let sh = tiny_skia::Pattern::new(
                            b.as_ref(),
                            SpreadMode::Pad,
                            tiny_skia::FilterQuality::Nearest,
                            1.0,
                            Transform::identity(),
                        );
                        let paint = tiny_skia::Paint { shader: sh, ..Default::default() };
                        dst.fill_rect(r, &paint, Transform::identity(), None);
                    }
                }
            };
            let d = tr.dir.vec();
            match kind {
                TransitionKind::Fade => {
                    content(dst, p, s, lt, cam(lt), o);
                    first(crate::Ease::Smooth.apply(q), dst, None);
                }
                TransitionKind::Whip => {
                    first(smooth(q, 0.6, 1.0), dst, None);
                    let far = if d.x != 0.0 { view.w } else { view.h } * 1.15;
                    // Départ franc puis accélération jusqu'à la sortie complète.
                    let at = |q: f32| far * (0.12 * q + 0.88 * q.powf(3.2));
                    let step = SHUTTER / o.fps;
                    let len = (at(progress(lt + step)) - at(q)).max(0.0) * view.k;
                    let cam = View { dx: d.x * at(q), dy: d.y * at(q), ..cam(lt) };
                    smeared(dst, &|b, v| content(b, p, s, lt, v, o), cam, (d.x * len, d.y * len), 1.0);
                }
                TransitionKind::Zoom => {
                    first(smooth(q, 0.45, 1.0), dst, None);
                    let z = |q: f32| 1.0 + 3.5 * q.powi(3);
                    let step = (SHUTTER / o.fps) as f32 / dur as f32;
                    let n = if o.quality == Quality::Full { 10 } else { 3 };
                    let mut acc = Accum::new(o.width, o.height);
                    for k in 0..n {
                        let q = (q + step * k as f32 / n as f32).min(1.0);
                        let base = cam(lt);
                        let mut b = Pixmap::new(o.width, o.height).unwrap();
                        content(&mut b, p, s, lt, View { zoom: base.zoom * z(q), ..base }, o);
                        acc.add(&b);
                    }
                    let paint = PixmapPaint { opacity: 1.0 - smooth(q, 0.4, 1.0), ..Default::default() };
                    dst.draw_pixmap(0, 0, acc.finish().as_ref(), &paint, Transform::identity(), None);
                }
                TransitionKind::Panel => {
                    let e = crate::Ease::Snappy.apply(q);
                    let push = View { dx: d.x * e * view.w * 0.25, dy: d.y * e * view.h * 0.25, ..cam(lt) };
                    content(dst, p, s, lt, push, o);
                    let (w, h) = (o.width as f32, o.height as f32);
                    let r = match tr.dir {
                        Dir::Up => Rect::from_xywh(0.0, h * (1.0 - e), w, h * e),
                        Dir::Down => Rect::from_xywh(0.0, 0.0, w, h * e),
                        Dir::Left => Rect::from_xywh(w * (1.0 - e), 0.0, w * e, h),
                        Dir::Right => Rect::from_xywh(0.0, 0.0, w * e, h),
                    };
                    if let Some(r) = r.filter(|r| r.width() > 0.5 && r.height() > 0.5) {
                        first(1.0, dst, Some(r));
                    }
                }
                TransitionKind::Mosaic => {
                    content(dst, p, s, lt, cam(lt), o);
                    let mut b = Pixmap::new(o.width, o.height).unwrap();
                    if !o.transparent {
                        background(&mut b, &n.background, 0.0);
                    }
                    content(&mut b, p, n, 0.0, view, o);
                    mosaic(dst, &b, q, tr.dir, s.id as u32, scene::tiles(view.w, view.h, 4.0));
                }
                TransitionKind::Glide => {
                    if !o.transparent {
                        let mut b = Pixmap::new(o.width, o.height).unwrap();
                        background(&mut b, &n.background, 0.0);
                        let paint = PixmapPaint { opacity: smooth(q, 0.2, 0.8), ..Default::default() };
                        dst.draw_pixmap(0, 0, b.as_ref(), &paint, Transform::identity(), None);
                    }
                    let far = if d.x != 0.0 { view.w } else { view.h } * 0.75;
                    let step = (SHUTTER / o.fps / dur) as f32;
                    // L'ancienne part en accélérant et s'efface ; la nouvelle la suit et freine jusqu'à sa place.
                    let out = |q: f32| far * q * q * (1.8 - 0.8 * q);
                    let into = |q: f32| -far * (1.0 - q).powi(3);
                    let mut slide = |s: &Scene, lt: f64, cam: View, at: &dyn Fn(f32) -> f32, alpha: f32| {
                        if alpha > 0.0 {
                            let len = (at((q + step).min(1.0)) - at(q)).max(0.0) * view.k;
                            let cam = View { dx: d.x * at(q), dy: d.y * at(q), ..cam };
                            smeared(dst, &|b, v| content(b, p, s, lt, v, o), cam, (d.x * len, d.y * len), alpha);
                        }
                    };
                    slide(s, lt, cam(lt), &out, 1.0 - smooth(q, 0.25, 0.65));
                    slide(n, 0.0, view, &into, smooth(q, 0.3, 0.65));
                }
                TransitionKind::Disc => {
                    content(dst, p, s, lt, cam(lt), o);
                    let (c, x, y, r) = disc(p, s, &s.layers.iter().collect::<Vec<_>>(), lt, cam(lt), || vivid(&[s, n]));
                    grow_disc(dst, c, x, y, r, q);
                    first(smooth(q, 0.56, 1.0), dst, None);
                }
                TransitionKind::Cut => unreachable!(),
                kind => {
                    let old = || shot(p, s, None, lt, cam(lt), (o.width, o.height), None, true, o);
                    let new = || shot(p, n, None, 0.0, view, (o.width, o.height), None, true, o);
                    *dst = Pass {
                        kind,
                        dir: tr.dir,
                        color: tr.color.unwrap_or_else(|| accent(&[s, n])),
                        q,
                        step: (SHUTTER / o.fps / dur) as f32,
                        dur: dur as f32,
                        seed: s.id as u32,
                        quality: o.quality,
                        old: &old,
                        new: &new,
                        star: &|full| star(p, n, None, 0.0, full, o),
                    }
                    .draw();
                }
            }
        }
        _ => content(dst, p, s, lt, cam(lt), o),
    }
}

/// Un plan entier : le fond et les calques. `upto` : seulement ceux qui sont sous ce calque. `base` : ce qu'il y a dessous.
#[allow(clippy::too_many_arguments)]
fn shot(p: &Project, s: &Scene, upto: Option<u64>, lt: f64, view: View, size: (u32, u32), base: Option<&Pixmap>, backed: bool, o: &Options) -> Pixmap {
    let mut b = base.cloned().unwrap_or_else(|| Pixmap::new(size.0, size.1).unwrap());
    if base.is_none() && backed && !o.transparent {
        background(&mut b, &s.background, lt);
    }
    if upto.is_none() {
        content(&mut b, p, s, lt, view, o);
        return b;
    }
    for l in under(s, upto, lt) {
        if !matches!(l.kind, Kind::Pass(_)) && l.active_at(lt) && let Some(lens) = sight(s, l, lt, view) {
            layer(&mut b, p, s, l, lt - l.start, view, lens, o);
        }
    }
    b
}

/// Les calques dessinés avant celui-ci, avec lui : dans le même bloc, ou hors de tout bloc dessiné d'une pièce.
fn under(s: &Scene, upto: Option<u64>, lt: f64) -> impl Iterator<Item = &Layer> {
    let by = upto.and_then(|id| s.layer(id)).and_then(board_of);
    s.order(lt).into_iter().map(|i| &s.layers[i]).take_while(move |l| Some(l.id) != upto).filter(move |l| board_of(l) == by)
}

/// Le bloc dessiné d'une pièce dont ce calque fait partie.
fn board_of(l: &Layer) -> Option<u64> {
    l.held.and_then(|h| h.by)
}

/// Comment la caméra montre un calque. Dans un bloc qui est lui-même devant elle, les calques sont à plat.
fn sight(s: &Scene, l: &Layer, lt: f64, view: View) -> Option<Lens> {
    let mut by = board_of(l).and_then(|id| s.layer(id));
    // Un bloc peut avoir sa propre caméra.
    if by.is_some() && s.shot_by(l, lt).is_some() {
        by = None;
    }
    while let Some(b) = by {
        if !b.still {
            return Some(Lens::FLAT);
        }
        by = board_of(b).and_then(|id| s.layer(id));
    }
    s.lens(l, lt, view.w, view.h)
}

/// Un calque de transition : ce qui est sous lui, avant et après son milieu, se mélange.
#[allow(clippy::too_many_arguments)]
fn passage(dst: &mut Pixmap, p: &Project, s: &Scene, l: &Layer, lt: f64, view: View, base: Option<&Pixmap>, backed: bool, o: &Options) {
    let Kind::Pass(t) = &l.kind else { return };
    let len = l.len().max(1e-3);
    let q = ((lt - l.start) / len) as f32;
    if q <= 0.0 || q >= 1.0 || t.kind == TransitionKind::Cut {
        return;
    }
    let mid = l.seam();
    if !t.kind.is_pass() {
        return simple(dst, p, s, l, t, q, lt, view, base, backed, o);
    }
    let now = dst.clone();
    let size = (dst.width(), dst.height());
    let zoom = |lt: f64| 1.0 + s.drift * (lt / s.duration.max(0.01)) as f32;
    let then = |at: f64| {
        let view = View { zoom: view.zoom * zoom(at) / zoom(lt), ..view };
        shot(p, s, Some(l.id), at, view, size, base, backed, o)
    };
    // Ce qu'on voit bouge encore ; de l'autre côté de la coupe, l'image attend.
    let old = || if lt < mid { now.clone() } else { then(if l.low { mid - 0.5 / o.fps } else { (mid - 0.5 / o.fps).max(0.0) }) };
    let new = || if lt < mid { then(mid) } else { now.clone() };
    *dst = Pass {
        kind: t.kind,
        dir: t.dir,
        color: t.color.unwrap_or_else(|| accent_of(s, l)),
        q,
        step: (SHUTTER / o.fps / len) as f32,
        dur: len as f32,
        seed: l.id as u32,
        quality: o.quality,
        old: &old,
        new: &new,
        star: &|full| star(p, s, Some(l.id), mid, full, o),
    }
    .draw();
}

/// Les transitions simples, posées en calque. Ce qui se voit des deux côtés de la coupe ne bouge pas.
#[allow(clippy::too_many_arguments)]
fn simple(dst: &mut Pixmap, p: &Project, s: &Scene, pass: &Layer, tr: &Transition, q: f32, lt: f64, view: View, base: Option<&Pixmap>, backed: bool, o: &Options) {
    let mid = pass.seam();
    let len = pass.len().max(1e-3);
    // De l'autre côté de la coupe, l'image attend.
    let ta = if lt < mid { lt } else { (mid - 0.5 / o.fps).max(0.0) };
    let tb = if lt < mid { mid } else { lt };
    let (w, h) = (dst.width(), dst.height());
    let list = |t: f64| -> Vec<&Layer> { under(s, Some(pass.id), t).filter(|l| !l.is_tool() && l.active_at(t)).collect() };
    let (old, new) = (list(ta), list(tb));
    let stays = |l: &Layer| matches!(l.kind, Kind::Ground) || old.iter().any(|x| x.id == l.id) && new.iter().any(|x| x.id == l.id);
    let one = |b: &mut Pixmap, l: &Layer, t: f64, view: View| {
        if let Some(lens) = sight(s, l, t, view) {
            match l.tuck {
                None => layer(b, p, s, l, t - l.start, view, lens, o),
                Some(k) => tucked(b, p, s, l, k, board_of(pass), t, view, lens, o),
            }
        }
    };
    let blank = || {
        let mut b = base.cloned().unwrap_or_else(|| Pixmap::new(w, h).unwrap());
        if base.is_none() && backed && !o.transparent {
            background(&mut b, &s.background, mid);
        }
        b
    };
    let head = |all: &[&Layer]| all.iter().position(|l| !stays(l)).unwrap_or(all.len());
    let drawn = |all: &[&Layer], t: f64| {
        let mut b = blank();
        all.iter().for_each(|l| one(&mut b, l, t, view));
        b
    };
    let whole = || drawn(&new, tb);
    let over = |dst: &mut Pixmap, b: &Pixmap, alpha: f32| {
        dst.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint { opacity: alpha, ..Default::default() }, Transform::identity(), None);
    };
    // Ce qui bouge avec la coupe, groupe par groupe, et ce qui reste, à sa place dans la pile.
    let runs = |dst: &mut Pixmap, all: &[&Layer], t: f64, keep: f32, go: &mut dyn FnMut(&mut Pixmap, &dyn Fn(&mut Pixmap, View))| {
        for run in all[head(all)..].chunk_by(|a, b| stays(a) == stays(b)) {
            if !stays(run[0]) {
                go(dst, &|b, v| run.iter().for_each(|l| one(b, l, t, v)));
            } else if keep > 0.0 {
                let mut b = Pixmap::new(w, h).unwrap();
                run.iter().for_each(|l| one(&mut b, l, t, view));
                over(dst, &b, keep);
            }
        }
    };
    let d = tr.dir.vec();
    match tr.kind {
        TransitionKind::Fade => {
            *dst = drawn(&old, ta);
            over(dst, &whole(), crate::Ease::Smooth.apply(q));
        }
        TransitionKind::Whip => {
            *dst = drawn(&old[..head(&old)], ta);
            let come = smooth(q, 0.6, 1.0);
            over(dst, &whole(), come);
            let far = if d.x != 0.0 { view.w } else { view.h } * 1.15;
            // Départ franc puis accélération jusqu'à la sortie complète.
            let at = |q: f32| far * (0.12 * q + 0.88 * q.powf(3.2));
            let step = (SHUTTER / o.fps / len) as f32;
            let long = (at((q + step).min(1.0)) - at(q)).max(0.0) * view.k;
            let gone = View { dx: view.dx + d.x * at(q), dy: view.dy + d.y * at(q), ..view };
            runs(dst, &old, ta, 1.0 - come, &mut |dst, draw| smeared(dst, draw, gone, (d.x * long, d.y * long), 1.0));
        }
        TransitionKind::Zoom => {
            *dst = drawn(&old[..head(&old)], ta);
            over(dst, &whole(), smooth(q, 0.45, 1.0));
            let z = |q: f32| 1.0 + 3.5 * q.powi(3);
            let step = (SHUTTER / o.fps / len) as f32;
            let n = if o.quality == Quality::Full { 10 } else { 3 };
            let left = 1.0 - smooth(q, 0.4, 1.0);
            runs(dst, &old, ta, left, &mut |dst, draw| {
                let mut acc = Accum::new(w, h);
                for k in 0..n {
                    let q = (q + step * k as f32 / n as f32).min(1.0);
                    let mut b = Pixmap::new(w, h).unwrap();
                    draw(&mut b, View { zoom: view.zoom * z(q), ..view });
                    acc.add(&b);
                }
                over(dst, &acc.finish(), left);
            });
        }
        TransitionKind::Panel => {
            *dst = drawn(&old[..head(&old)], ta);
            let e = crate::Ease::Snappy.apply(q);
            let push = View { dx: view.dx + d.x * e * view.w * 0.25, dy: view.dy + d.y * e * view.h * 0.25, ..view };
            runs(dst, &old, ta, 1.0, &mut |dst, draw| draw(dst, push));
            let (w, h) = (w as f32, h as f32);
            let r = match tr.dir {
                Dir::Up => Rect::from_xywh(0.0, h * (1.0 - e), w, h * e),
                Dir::Down => Rect::from_xywh(0.0, 0.0, w, h * e),
                Dir::Left => Rect::from_xywh(w * (1.0 - e), 0.0, w * e, h),
                Dir::Right => Rect::from_xywh(0.0, 0.0, w * e, h),
            };
            if let Some(r) = r.filter(|r| r.width() > 0.5 && r.height() > 0.5) {
                let b = whole();
                let sh = tiny_skia::Pattern::new(b.as_ref(), SpreadMode::Pad, tiny_skia::FilterQuality::Nearest, 1.0, Transform::identity());
                dst.fill_rect(r, &tiny_skia::Paint { shader: sh, ..Default::default() }, Transform::identity(), None);
            }
        }
        TransitionKind::Mosaic => {
            *dst = drawn(&old, ta);
            mosaic(dst, &whole(), q, tr.dir, pass.id as u32, scene::tiles(view.w, view.h, 4.0));
        }
        TransitionKind::Glide => {
            *dst = drawn(&old[..head(&old)], ta);
            over(dst, &drawn(&new[..head(&new)], tb), smooth(q, 0.2, 0.8));
            let far = if d.x != 0.0 { view.w } else { view.h } * 0.75;
            let step = (SHUTTER / o.fps / len) as f32;
            // L'ancienne part en accélérant et s'efface ; la nouvelle la suit et freine jusqu'à sa place.
            let out = |q: f32| far * q * q * (1.8 - 0.8 * q);
            let into = |q: f32| -far * (1.0 - q).powi(3);
            let mut slide = |all: &[&Layer], t: f64, at: &dyn Fn(f32) -> f32, alpha: f32, keep: f32| {
                let long = (at((q + step).min(1.0)) - at(q)).max(0.0) * view.k;
                let v = View { dx: view.dx + d.x * at(q), dy: view.dy + d.y * at(q), ..view };
                runs(dst, all, t, keep, &mut |dst, draw| {
                    if alpha > 0.0 {
                        smeared(dst, draw, v, (d.x * long, d.y * long), alpha);
                    }
                });
            };
            slide(&old, ta, &out, 1.0 - smooth(q, 0.25, 0.65), 0.0);
            slide(&new, tb, &into, smooth(q, 0.3, 0.65), 1.0);
        }
        TransitionKind::Disc => {
            *dst = drawn(&old, ta);
            let (c, x, y, r) = disc(p, s, &old, ta, view, || vivid_around(s, pass));
            grow_disc(dst, c, x, y, r, q);
            over(dst, &whole(), smooth(q, 0.56, 1.0));
        }
        _ => {}
    }
}

/// Un rond qui grandit depuis (`x`, `y`) jusqu'à remplir l'image.
fn grow_disc(dst: &mut Pixmap, c: Color, x: f32, y: f32, r: f32, q: f32) {
    // Le coin le plus loin de son centre : une fois atteint, toute l'image est couverte.
    let far = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0f32)];
    let far = far.map(|(i, j)| (i * dst.width() as f32 - x).hypot(j * dst.height() as f32 - y)).into_iter().fold(0.0, f32::max) + 2.0;
    let e = crate::Ease::In.apply((q / 0.56).min(1.0));
    let r = r + (far - r).max(0.0) * e;
    if let Some(path) = PathBuilder::from_circle(x, y, r.max(0.1)) {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color(sk(c, 1.0));
        dst.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Petit côté du plan où l'on cherche un sujet.
const POSTER: f32 = 640.0;

/// Le sujet d'un plan, à la taille de `full`. Déjà détouré, il est redessiné seul ; sinon on le cherche dans l'image,
/// ce qui prend quelques secondes : l'aperçu revient quand c'est fait, et l'export attend.
fn star(p: &Project, s: &Scene, upto: Option<u64>, lt: f64, full: &Pixmap, o: &Options) -> Option<Arc<Pixmap>> {
    let ready = leads(p, s, upto, lt);
    if !ready.is_empty() {
        let mut b = Pixmap::new(full.width(), full.height())?;
        let k = o.width as f32 / p.width as f32;
        let pictures = if o.quality == Quality::Full { Pictures::Exact } else { Pictures::Light };
        let view = View { pictures, zoom: 1.0 + s.drift * (lt / s.duration.max(0.01)) as f32, ..View::new(p, k) };
        for l in ready {
            if let Some(lens) = s.lens(l, lt, view.w, view.h) {
                layer(&mut b, p, s, l, lt - l.start, view, lens, o);
            }
        }
        return Some(Arc::new(b));
    }
    let (key, asset) = poster(p, s, upto, lt, o)?;
    if !asset.mask_done() {
        crate::want::wish(crate::want::Want::Mask(asset.clone()));
        asset.seek_mask();
        return None;
    }
    pass::star(key, &asset, full)
}

/// Les images déjà sans décor qui font le sujet d'un plan : assez grandes, et déjà là.
/// Vide quand il faut chercher le sujet dans l'image.
fn leads<'a>(p: &Project, s: &'a Scene, upto: Option<u64>, lt: f64) -> Vec<&'a Layer> {
    let size = |l: &Layer| {
        let z = scene::place(p, l, lt - l.start, View::new(p, 1.0));
        z.w() * z.h()
    };
    let all: Vec<&Layer> = under(s, upto, lt).filter(|l| matches!(l.kind, Kind::Image(_)) && l.active_at(lt)).collect();
    let here = |l: &Layer| l.enter.as_ref().is_none_or(|m| lt - l.start >= (m.delay + m.dur) as f64);
    let least = p.width as f32 * p.height as f32 * 0.1;
    let some: Vec<&Layer> = all.iter().copied().filter(|l| bare(p, l) && here(l) && size(l) > least).collect();
    if some.is_empty() { all.into_iter().max_by(|a, b| size(a).total_cmp(&size(b))).filter(|l| bare(p, l)).into_iter().collect() } else { some }
}

/// Une image sans son décor : détourée ici, ou venue comme ça.
fn bare(p: &Project, l: &Layer) -> bool {
    let Kind::Image(i) = &l.kind else { return false };
    !i.cut.is_none() || i.video.is_none() && p.assets.get(&i.asset).is_some_and(|a| a.has_holes())
}

/// Le plan où chercher un sujet, toujours à la même taille, et ce qui l'identifie.
fn poster(p: &Project, s: &Scene, upto: Option<u64>, lt: f64, o: &Options) -> Option<(u64, Arc<Asset>)> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let Scene { duration, background, layers, drift, travel, camera, .. } = s;
    serde_json::to_string(&(duration, background, layers, drift, travel, camera)).ok()?.hash(&mut h);
    (upto, lt.to_bits(), p.width, p.height).hash(&mut h);
    for l in &s.layers {
        l.held.map(|h| (h.from.to_bits(), h.to.to_bits(), h.by)).hash(&mut h);
        let Kind::Image(i) = &l.kind else { continue };
        if let Some(a) = p.assets.get(&i.asset) {
            (&a.name, a.bytes.len(), a.image.width()).hash(&mut h);
        }
        if let Some(v) = p.videos.get(&i.asset) {
            (&v.name, o.quality == Quality::Full).hash(&mut h);
        }
    }
    let key = h.finish();
    let draw = || {
        let k = POSTER / p.width.min(p.height) as f32;
        let size = ((p.width as f32 * k).round() as u32, (p.height as f32 * k).round() as u32);
        let o = Options { width: size.0, height: size.1, transparent: false, ..o.clone() };
        let pictures = if o.quality == Quality::Full { Pictures::Exact } else { Pictures::Light };
        let view = View { pictures, zoom: 1.0 + s.drift * (lt / s.duration.max(0.01)) as f32, ..View::new(p, k) };
        let before = crate::want::wanted();
        let pm = shot(p, s, upto, lt, view, size, None, true, &o);
        let missing = crate::want::wanted();
        let whole = missing.is_empty();
        before.into_iter().chain(missing).for_each(crate::want::wish);
        whole.then_some(pm)
    };
    Some((key, pass::poster(key, draw)?))
}

/// Les plans dont l'export doit trouver le sujet avant de partir.
pub(crate) fn posters(p: &Project, o: &Options) -> Vec<Arc<Asset>> {
    // Chaque scène telle qu'elle se dessine, avec ce que le film entier fait passer sous ses calques.
    let lent: Vec<Project> = (0..p.scenes.len()).map(|i| p.lent(i).flat().into_owned()).collect();
    // Pendant une transition entre deux scènes, elles se dessinent par tranches.
    let popup = |i: &usize| p.scenes[*i].transition.kind == TransitionKind::Popup && i + 1 < p.scenes.len();
    let slices = |i: usize| if p.has_low() { p.slices(i).into_iter().map(|s| s.0).collect() } else { vec![p.clone()] };
    let ends: Vec<(usize, Project)> = (0..p.scenes.len()).filter(popup).flat_map(|i| slices(i).into_iter().map(move |p| (i + 1, p.flat().into_owned()))).collect();
    let mut all: Vec<(&Project, &Scene, Option<u64>, f64)> = Vec::new();
    for (i, p) in lent.iter().enumerate() {
        let s = &p.scenes[i];
        for s in [s].into_iter().chain(p.whole.as_deref().filter(|_| i == 0)) {
            let pops = s.layers.iter().filter(|l| l.visible && matches!(&l.kind, Kind::Pass(t) if t.kind == TransitionKind::Popup));
            // Prêtée à une scène où elle ne passe pas, elle n'y demande rien.
            let here = pops.filter(|l| l.start < s.duration && l.end > 0.0);
            all.extend(here.map(|l| (p, s, Some(l.id), (l.start + l.end) / 2.0)));
        }
    }
    all.extend(ends.iter().map(|(i, p)| (p, &p.scenes[*i], None, 0.0)));
    all.retain(|(p, s, upto, lt)| leads(p, s, *upto, *lt).is_empty());
    pass::keep_posters(all.len());
    all.into_iter().filter_map(|(p, s, upto, lt)| poster(p, s, upto, lt, o)).map(|p| p.1).collect()
}

/// Passe de `dst` à `next` carreau par carreau, du côté d'où l'on vient ; quelques-uns s'allument en blanc.
fn mosaic(dst: &mut Pixmap, next: &Pixmap, q: f32, dir: Dir, seed: u32, (cols, rows): (u32, u32)) {
    const SPAN: f32 = 0.25;
    let (w, h) = (dst.width(), dst.height());
    let part = |c: u32, n: u32| c as f32 / (n - 1).max(1) as f32;
    let along = |i: u32| match dir {
        Dir::Right => part(i % cols, cols),
        Dir::Left => 1.0 - part(i % cols, cols),
        Dir::Down => part(i / cols, rows),
        Dir::Up => 1.0 - part(i / cols, rows),
    };
    // L'ordre est mélangé, mais les départs sont réguliers : l'onde n'avance jamais par paquets.
    let mut order: Vec<(f32, u32)> = (0..cols * rows).map(|i| (0.6 * along(i) + 0.4 * scene::rnd(seed, i, 0), i)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (rank, &(_, i)) in order.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        let r = |j| scene::rnd(seed, i, j);
        let start = part(rank as u32, cols * rows) * (1.0 - SPAN);
        let c = ((q - start) / SPAN).clamp(0.0, 1.0);
        if c <= 0.0 {
            continue;
        }
        let (mix, white) = if r(1) < 0.2 {
            (smooth(c, 0.0, 0.2), smooth(c, 0.0, 0.2) * (1.0 - smooth(c, 0.45, 1.0)))
        } else {
            (smooth(c, 0.0, 1.0), 0.22 * r(2) * (c * std::f32::consts::PI).sin())
        };
        let (x0, x1) = (cx * w / cols, (cx + 1) * w / cols);
        for y in cy * h / rows..(cy + 1) * h / rows {
            let span = (y * w + x0) as usize * 4..(y * w + x1) as usize * 4;
            for (d, n) in dst.data_mut()[span.clone()].iter_mut().zip(&next.data()[span]) {
                let v = *d as f32 + (*n as f32 - *d as f32) * mix;
                *d = (v + (255.0 - v) * white).round() as u8;
            }
        }
    }
}

fn content(dst: &mut Pixmap, p: &Project, s: &Scene, lt: f64, view: View, o: &Options) {
    stack(dst, p, s, None, lt, view, None, o);
}

/// Les calques d'une scène, l'un sur l'autre. `by` : seulement ceux de ce bloc.
#[allow(clippy::too_many_arguments)]
fn stack(dst: &mut Pixmap, p: &Project, s: &Scene, by: Option<u64>, lt: f64, view: View, base: Option<&Pixmap>, o: &Options) {
    if heavy(dst, s, by, lt)
        && let Some(g) = gpu::current()
        && sheet::paint(&g, dst, |sheet| stack_on(sheet, p, s, by, lt, view, base, o))
    {
        return;
    }
    stack_on(dst, p, s, by, lt, view, base, o)
}

/// Vrai si ces calques valent un aller-retour vers la carte graphique : assez de pixels, et de quoi l'occuper.
fn heavy(dst: &Pixmap, s: &Scene, by: Option<u64>, lt: f64) -> bool {
    let busy = |l: &Layer| {
        let deep = l.shadow.is_some() || l.glow.is_some() || l.motion_blur || l.blend != Blend::Normal || l.blur.at(lt - l.start) >= 0.3;
        deep || matches!(l.kind, Kind::Image(_) | Kind::Block(_) | Kind::Adjust(_)) || matches!(l.kind, Kind::Ground) && l.fill.mode != FillMode::Solid
    };
    let filmed = || s.camera_at(lt).is_some() || s.camera.is_some();
    dst.width() as u64 * dst.height() as u64 >= 250_000 && s.layers.iter().any(|l| board_of(l) == by && l.active_at(lt) && (busy(l) || filmed()))
}

/// Une image d'essai qui passe par tout ce que la carte sait faire.
pub(crate) fn sample(side: u32) -> (Project, Options) {
    let mut p = (crate::templates::ALL.iter().find(|t| t.name == "Journal du campus").unwrap_or(&crate::templates::ALL[0]).build)(Aspect::Wide);
    p.unroll();
    let o = Options::fit(&p, side);
    (p, o)
}

/// Vérifie que la carte donne la même image que le processeur, et rend la durée d'une image de chaque façon.
pub(crate) fn trial(g: &Arc<Gpu>) -> Result<(Duration, Duration), String> {
    let (p, o) = sample(1280);
    let times = [0.18, 0.4, 0.62].map(|u| p.duration() * u);
    let pass = |g: Option<Arc<Gpu>>| gpu::with(g, || times.map(|t| timed(|| render(&p, t, &o))));
    // La première image prépare tout : elle ne compte pas.
    pass(Some(g.clone()));
    let (own, cpu) = (pass(Some(g.clone())), pass(None));
    gpu::verdict(g)?;
    for (a, b) in own.iter().zip(&cpu) {
        let far = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 3).count();
        if far(a.0.data(), b.0.data()) * 1000 > a.0.data().len() {
            return Err("Elle ne donne pas les mêmes couleurs que le processeur.".into());
        }
    }
    let sum = |v: &[(Pixmap, Duration)]| v.iter().map(|v| v.1).sum::<Duration>() / v.len() as u32;
    Ok((sum(&own), sum(&cpu)))
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let v = f();
    (v, t.elapsed())
}

#[allow(clippy::too_many_arguments)]
fn stack_on<S: Surface>(dst: &mut S, p: &Project, s: &Scene, by: Option<u64>, lt: f64, view: View, base: Option<&Pixmap>, o: &Options) {
    let own = |l: &&Layer| board_of(l) == by && l.active_at(lt);
    let passes = s.layers.iter().any(|l| matches!(l.kind, Kind::Pass(_)) && own(&l));
    let mut backed = false;
    if passes {
        dst.cpu(&mut |pm| backed = pm.pixels()[0].alpha() > 0);
    }
    for l in s.order(lt).into_iter().map(|i| &s.layers[i]).filter(own) {
        if matches!(l.kind, Kind::Pass(_)) {
            dst.cpu(&mut |pm| passage(pm, p, s, l, lt, view, base, backed, o));
            continue;
        }
        if let Kind::Adjust(g) = &l.kind {
            adjust(dst, p, l, g, lt - l.start, view);
            continue;
        }
        if let Some(lens) = sight(s, l, lt, view) {
            match l.tuck {
                None => layer(dst, p, s, l, lt - l.start, view, lens, o),
                Some(k) => dst.cpu(&mut |pm| tucked(pm, p, s, l, k, by, lt, view, lens, o)),
            }
        }
    }
}

/// Un calque glissé derrière le décor ou le sujet des images déjà dessinées.
#[allow(clippy::too_many_arguments)]
fn tucked(pm: &mut Pixmap, p: &Project, s: &Scene, l: &Layer, k: crate::Tuck, by: Option<u64>, lt: f64, view: View, lens: Lens, o: &Options) {
    let under = pm.clone();
    layer(pm, p, s, l, lt - l.start, view, lens, o);
    if let Some(m) = front(p, s, l, k, by, lt, view, (pm.width(), pm.height()), o) {
        bring(pm, &under, &m);
    }
}

/// Ce qui, dans les images placées sous `l`, passe devant lui : seule son opacité compte.
#[allow(clippy::too_many_arguments)]
fn front(p: &Project, s: &Scene, l: &Layer, tuck: crate::Tuck, by: Option<u64>, lt: f64, view: View, (w, h): (u32, u32), o: &Options) -> Option<Pixmap> {
    let cut = tuck.cut();
    let order = s.order(lt);
    let at = order.iter().position(|i| s.layers[*i].id == l.id)?;
    let below: Vec<&Layer> = order[..at].iter().map(|i| &s.layers[*i]).filter(|l| matches!(l.kind, Kind::Image(_)) && board_of(l) == by && l.active_at(lt)).collect();
    // Ce qu'une image recouvre entièrement ne compte plus.
    let hides = |l: &Layer| scene::covers(p, l, lt - l.start) && scene::fading(l, lt - l.start) > 0.999 && matches!(&l.kind, Kind::Image(i) if i.cut.is_none());
    let from = below.iter().rposition(|l| hides(l)).unwrap_or(0);
    let mut out: Option<Pixmap> = None;
    for b in &below[from..] {
        let Kind::Image(i) = &b.kind else { continue };
        let Some(lens) = sight(s, b, lt, view) else { continue };
        let draw = |cut: crate::Cut| {
            let mut plain = (*b).clone();
            (plain.shadow, plain.glow, plain.shine, plain.marker, plain.tuck, plain.blend) = (None, None, None, None, None, Blend::Normal);
            plain.kind = Kind::Image(ImageProps { cut, grade: None, flash: None, relief: None, look: PhotoLook::default(), ..i.clone() });
            let mut pm = Pixmap::new(w, h)?;
            layer(&mut pm, p, s, &plain, lt - b.start, view, lens, o);
            Some(pm)
        };
        // Une image déjà détourée est un objet : elle passe devant tout entière.
        let own = !i.cut.is_none();
        let mine = draw(if own { i.cut.clone() } else { cut.clone() })?;
        // Tant que le sujet n'est pas reconnu, l'image entière cacherait le titre.
        let ready = own || cut.mode != crate::CutMode::Auto || match &i.video {
            None => p.assets.get(&i.asset).is_some_and(|a| a.mask_ready().is_some()),
            Some(take) => p.videos.get(&i.asset).is_some_and(|v| v.people_seen(take.shot(lt - b.start, v.duration))),
        };
        if let Some(m) = &mut out {
            let whole = draw(i.cut.clone())?;
            for (m, a) in m.data_mut().chunks_exact_mut(4).zip(whole.data().chunks_exact(4)) {
                m[3] = (m[3] as u32 * (255 - a[3] as u32) / 255) as u8;
            }
        }
        let m = out.get_or_insert(Pixmap::new(w, h)?);
        if ready {
            for (m, a) in m.data_mut().chunks_exact_mut(4).zip(mine.data().chunks_exact(4)) {
                m[3] = m[3].saturating_add(a[3]);
            }
        }
    }
    out
}

/// Remet `under` par-dessus `dst`, là où `mask` est opaque.
fn bring(dst: &mut Pixmap, under: &Pixmap, mask: &Pixmap) {
    let pixels = dst.data_mut().chunks_exact_mut(4).zip(under.data().chunks_exact(4)).zip(mask.data().chunks_exact(4));
    for ((d, u), m) in pixels.filter(|(_, m)| m[3] > 0) {
        let k = m[3] as u32;
        (0..4).for_each(|c| d[c] = ((d[c] as u32 * (255 - k) + u[c] as u32 * k + 127) / 255) as u8);
    }
}

/// Étalonne tout ce qui est déjà dessiné.
fn adjust<S: Surface>(dst: &mut S, p: &Project, l: &Layer, g: &crate::Grade, t: f64, view: View) {
    let opacity = l.opacity.at(t).clamp(0.0, 1.0);
    let shown = view.show.filter(|s| s.0 == l.id).map(|s| s.1);
    let Some(ready) = scene::overall(p, g, l.start + t, shown).filter(|_| opacity > 0.001) else { return };
    let (proj, area) = scene::overall_place(view);
    if opacity > 0.999 {
        return grading::grade(dst, &ready, &proj, area);
    }
    let Some(mut pm) = dst.blank(dst.width(), dst.height()) else { return };
    pm.over(0, 0, dst, 1.0, BlendMode::SourceOver);
    grading::grade(&mut pm, &ready, &proj, area);
    dst.over(0, 0, &mut pm, opacity, BlendMode::SourceOver);
}

/// Toute la scène étirée le long d'un déplacement (balayage entre deux scènes).
fn smeared(dst: &mut Pixmap, draw: &dyn Fn(&mut Pixmap, View), view: View, v: (f32, f32), alpha: f32) {
    // On dessine un peu plus large que l'image : ce qui est au-delà du bord entre dans le flou.
    let (px, py) = ((v.0.abs() / 2.0).ceil() as u32, (v.1.abs() / 2.0).ceil() as u32);
    let Some(mut b) = Pixmap::new(dst.width() + 2 * px, dst.height() + 2 * py) else { return };
    let shifted = View {
        dx: view.dx + (px as f32 + v.0 / 2.0) / view.k,
        dy: view.dy + (py as f32 + v.1 / 2.0) / view.k,
        ..view
    };
    draw(&mut b, shifted);
    streak(&mut b, v);
    let paint = PixmapPaint { opacity: alpha, ..Default::default() };
    dst.draw_pixmap(-(px as i32), -(py as i32), b.as_ref(), &paint, Transform::identity(), None);
}

// ---------------------------------------------------------------- bloc

/// Étendue de ce que dessinent les calques d'un bloc, en pixels du projet. Rien si l'on n'y voit rien.
fn spill(p: &Project, s: &Scene, by: u64, lt: f64, o: &Options) -> Option<Box2> {
    let flat = View { pictures: Pictures::Skip, ..View::new(p, 1.0) };
    let mut out = Box2::EMPTY;
    for l in s.layers.iter().filter(|l| board_of(l) == Some(by) && l.active_at(lt)) {
        if matches!(l.kind, Kind::Adjust(_)) {
            continue;
        }
        if matches!(l.kind, Kind::Pass(_)) {
            // Une transition agit sur toute l'image.
            out = out.union(&Box2::new(0.0, 0.0, flat.w, flat.h));
            continue;
        }
        let Some(lens) = sight(s, l, lt, flat) else { continue };
        let board = match l.block() {
            Some(b) => match spill(p, s, l.id, lt, o) {
                Some(z) => Some((blank(), z.moved(-b.pivot.x, -b.pivot.y))),
                None => continue,
            },
            None => None,
        };
        let view = flat.through(&lens);
        let t = lt - l.start;
        let far = l.shadow.as_ref().map_or(0.0, |s| s.blur * 1.6 + s.offset.x.abs().max(s.offset.y.abs()));
        let far = far.max(l.glow.as_ref().map_or(0.0, |g| g.radius * 1.6)) + l.cutout.as_ref().map_or(0.0, |c| c.width);
        let pad = (l.blur.at(t).max(0.0) + far) * view.pen().max(1.0) * 1.6 + lens.blur * 1.6 + 2.0;
        // Ce qui bouge laisse une traînée.
        for t in [t, (t + SHUTTER / o.fps).min(l.len() - 1e-4)] {
            for it in scene::made(p, l, t, view, board.as_ref()) {
                let b = ink(&it);
                if !b.is_empty() {
                    out = out.union(&b.grow(pad));
                }
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

fn blank() -> Arc<Asset> {
    static ONE: std::sync::LazyLock<Arc<Asset>> = std::sync::LazyLock::new(|| Arc::new(Asset::plain(Pixmap::new(1, 1).unwrap())));
    ONE.clone()
}

/// L'image du contenu d'un bloc, `t` secondes après son début, et la place qu'elle prend dans son plan.
/// Elle a les pixels de la sortie : à plat et droit, un bloc est aussi net que ses calques.
fn board(p: &Project, s: &Scene, l: &Layer, t: f64, view: View, dst: (u32, u32), o: &Options) -> Option<(Arc<Asset>, Box2)> {
    let (b, lt) = (l.block()?, l.start + t);
    let (pw, ph) = (p.width as f32, p.height as f32);
    let near = |b: Box2, z: Box2| Box2::new(b.x0.max(z.x0), b.y0.max(z.y0), b.x1.min(z.x1), b.y1.min(z.y1));
    // Loin hors de l'image, rien ne revient.
    let ink = near(spill(p, s, l.id, lt, o)?, Box2::new(-pw, -ph, 2.0 * pw, 2.0 * ph));
    if ink.is_empty() {
        return None;
    }
    let own = ink.moved(-b.pivot.x, -b.pivot.y);
    let proj = scene::made(p, l, t, view, Some(&(blank(), own))).first()?.proj;
    let (cx, cy) = own.center();
    let straight = proj.affine().filter(|m| m.kx.abs() < 1e-5 && m.ky.abs() < 1e-5 && m.sx > 1e-3 && (m.sx / m.sy - 1.0).abs() < 1e-4);
    // `k` : pixels de l'image par pixel du projet ; `x`, `y` : son coin, dans les mêmes pixels.
    let (k, x, y, w, h) = match straight {
        Some(m) => {
            // Sur la grille de la sortie : chaque pixel est posé tel quel.
            let r = (l.blur.at(t).max(0.0) * 1.6 + l.shadow.as_ref().map_or(0.0, |s| s.blur * 1.6 + s.offset.x.abs().max(s.offset.y.abs()))) * view.pen();
            let r = r + l.glow.as_ref().map_or(0.0, |g| g.radius * 1.6 * view.pen()) + 0.25 * dst.0.max(dst.1) as f32;
            let on = near(own.mapped(&proj), Box2::new(-r, -r, dst.0 as f32 + r, dst.1 as f32 + r));
            if on.is_empty() {
                return None;
            }
            let (x0, y0) = (on.x0.floor(), on.y0.floor());
            let (x, y) = (x0 - m.tx + b.pivot.x * m.sx, y0 - m.ty + b.pivot.y * m.sx);
            (m.sx, x, y, on.x1.ceil() - x0, on.y1.ceil() - y0)
        }
        None => {
            let k = proj.scale_near(cx, cy).within(view.k * 0.1, view.k * 2.0);
            let (x, y) = ((ink.x0 * k).floor(), (ink.y0 * k).floor());
            (k, x, y, (ink.x1 * k).ceil() - x, (ink.y1 * k).ceil() - y)
        }
    };
    // Très agrandi, un bloc ne demande pas une image démesurée.
    let most = 6.0 * dst.0 as f32 * dst.1 as f32;
    let f = (most / (w * h)).sqrt().min(1.0);
    let (k, x, y, w, h) = if f < 1.0 { (k * f, x * f, y * f, (w * f).ceil(), (h * f).ceil()) } else { (k, x, y, w, h) };
    let mut pm = Pixmap::new(w.max(1.0) as u32, h.max(1.0) as u32)?;
    let inner = View { pictures: view.pictures, show: view.show, dx: -x / k, dy: -y / k, ..View::new(p, k) };
    let size = Options { width: pm.width(), height: pm.height(), transparent: true, ..o.clone() };
    stack(&mut pm, p, s, Some(l.id), lt, inner, None, &size);
    let at = Box2::new(x / k, y / k, (x + pm.width() as f32) / k, (y + pm.height() as f32) / k);
    Some((Arc::new(Asset::plain(pm)), at.moved(-b.pivot.x, -b.pivot.y)))
}

// ---------------------------------------------------------------- calque

fn blend_mode(b: Blend) -> BlendMode {
    match b {
        Blend::Normal => BlendMode::SourceOver,
        Blend::Screen => BlendMode::Screen,
        Blend::Add => BlendMode::Plus,
        Blend::Multiply => BlendMode::Multiply,
        Blend::Overlay => BlendMode::Overlay,
    }
}

/// Étendue réellement visible d'un élément, en pixels de sortie.
fn ink(it: &Item) -> Box2 {
    let mut b = it.area.mapped(&it.proj).grow(it.blur * 3.0 + 1.5);
    if let Some(c) = &it.clip {
        let mut k = Box2::EMPTY;
        c.iter().for_each(|p| k.add(p.0, p.1));
        b = Box2::new(b.x0.max(k.x0), b.y0.max(k.y0), b.x1.min(k.x1), b.y1.min(k.y1));
    }
    b
}

/// Rectangle entier qui couvre `b`, limité à la zone utile.
fn region(b: Box2, limit: Box2) -> Option<(i32, i32, u32, u32)> {
    let x0 = b.x0.max(limit.x0).floor();
    let y0 = b.y0.max(limit.y0).floor();
    let x1 = b.x1.min(limit.x1).ceil();
    let y1 = b.y1.min(limit.y1).ceil();
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    Some((x0 as i32, y0 as i32, (x1 - x0) as u32, (y1 - y0) as u32))
}

#[allow(clippy::too_many_arguments)]
fn layer<S: Surface>(dst: &mut S, p: &Project, s: &Scene, l: &Layer, t: f64, bare: View, lens: Lens, o: &Options) {
    if matches!(l.kind, Kind::Ground) {
        return ground(dst, l, t, o);
    }
    let view = bare.through(&lens);
    let opacity = follow::resolve(p, l, t).opacity.at(t).clamp(0.0, 1.0) * lens.alpha;
    if opacity <= 0.001 {
        return;
    }
    let board = match &l.kind {
        Kind::Block(_) => match board(p, s, l, t, view, (dst.width(), dst.height()), o) {
            None => return,
            b => b,
        },
        _ => None,
    };
    let items = scene::made(p, l, t, view, board.as_ref());
    if items.is_empty() {
        return;
    }
    let k = view.pen();

    // Flou de mouvement : on compare la position au début et à la fin de l'ouverture.
    let mut sweep: Option<(f32, f32)> = None;
    let mut samples: Vec<Vec<Item>> = Vec::new();
    let fast = |m: &Option<crate::presets::Motion>| {
        m.as_ref().is_some_and(|m| m.preset.wants_motion_blur())
    };
    if l.motion_blur || fast(&l.enter) || fast(&l.exit) {
        let open = SHUTTER / o.fps;
        let end = l.len() - 1e-4;
        // Une vidéo garde la même image pendant toute l'ouverture : elle a déjà son propre flou.
        let moved = |dt: f64| {
            // La caméra aussi a bougé.
            let then = lens.eye.and_then(|_| sight(s, l, l.start + t + dt, view)).map_or(view, |z| bare.through(&z));
            let mut v = scene::made(p, l, (t + dt).min(end), View { pictures: Pictures::Skip, ..then }, board.as_ref());
            for (a, b) in v.iter_mut().zip(&items) {
                if matches!(a.geom, Geom::Image { .. }) {
                    a.geom = b.geom.clone();
                }
            }
            v
        };
        let later = moved(open);
        if later.len() == items.len() {
            let (max, uniform) = travel(&items, &later);
            if max > 1.5 {
                let straight = uniform.filter(|v| v.0.abs() < 0.6 || v.1.abs() < 0.6);
                if let Some(v) = straight.filter(|_| items.iter().all(|i| i.clip.is_none())) {
                    sweep = Some(v);
                } else {
                    let cap = if o.quality == Quality::Full { 20.0 } else { 5.0 };
                    let n = (max / 2.0).ceil().within(2.0, cap) as usize;
                    samples = (1..n)
                        .map(|i| moved(open * i as f64 / n as f64))
                        .collect();
                }
            }
        }
    }

    // Un voile de couleur sur toute l'image reste le même, net ou flou.
    let veil = lens.eye.is_some() && camera::veils(l, view.w, view.h);
    let blur = l.blur.at(t).max(0.0) * k + if veil { 0.0 } else { lens.blur * view.k };
    let layered = l.stroke.is_some() || l.extrude.is_some() || matches!(l.kind, Kind::Globe(_) | Kind::Label(_) | Kind::Banner(_) | Kind::Toon(_));
    let simple = samples.is_empty()
        && sweep.is_none()
        && blur < 0.3
        && l.cutout.is_none()
        && l.shadow.is_none()
        && l.glow.is_none()
        && l.shine.is_none()
        && l.blend == Blend::Normal
        && (opacity > 0.999 || !layered);
    if simple {
        for it in &items {
            item(dst, (0.0, 0.0), it, opacity);
        }
        return;
    }

    // Sinon, le calque est dessiné à part, traité, puis posé sur l'image.
    let mut area = Box2::EMPTY;
    for it in items.iter().chain(samples.iter().flatten()) {
        area = area.union(&ink(it));
    }
    let sheen = area;
    let mut pad = blur * 1.6 + 1.0;
    if let Some(v) = sweep {
        pad += v.0.abs().max(v.1.abs());
    }
    if let Some(c) = &l.cutout {
        pad += c.width * k + 1.0;
    }
    // Les effets débordent du calque ; ce qui est hors image peut aussi y revenir par le flou.
    let (dw, dh) = (dst.width() as f32, dst.height() as f32);
    let far = l.shadow.as_ref().map_or(0.0, |s| (s.blur * 1.6 + s.offset.x.abs().max(s.offset.y.abs())) * k);
    let far = far.max(l.glow.as_ref().map_or(0.0, |g| g.radius * 1.6 * k));
    let limit = Box2::new(0.0, 0.0, dw, dh).grow(pad + far);
    let plain = l.cutout.is_none() && l.shadow.is_none() && l.glow.is_none() && l.shine.is_none() && l.blend == Blend::Normal;
    if plain && sweep.is_none() && lens.eye.is_some() {
        let f = coarse(blur, o.quality);
        if f > 1 {
            hazy(dst, &items, &samples, region(area.grow(pad + f as f32), limit), blur, f, opacity);
            return;
        }
    }
    let Some((x, y, w, h)) = region(area.grow(pad), limit) else { return };
    let Some(mut pm) = dst.blank(w, h) else { return };
    let off = (x as f32, y as f32);
    if samples.is_empty() {
        for it in &items {
            item(&mut pm, off, it, 1.0);
        }
    } else {
        let sets: Vec<&Vec<Item>> = std::iter::once(&items).chain(&samples).collect();
        pm.mean(sets.len(), &mut |i, b| sets[i].iter().for_each(|it| item(b, off, it, 1.0)));
    }
    if let Some(s) = &l.shine {
        pm.shine(s, t as f32, sheen.x0 - off.0, sheen.x1 - off.0, sheen.h());
    }
    if let Some(c) = &l.cutout {
        pm.cutout(c.width * k, c.color);
    }
    if let Some(v) = sweep {
        // Le flou est centré : on avance d'une demi-longueur pour rester sur la trajectoire.
        pm.streak(v);
    }
    if blur >= 0.3 {
        pm.blur(blur);
    }

    let mut halo = |radius: f32, color: Color, dx: f32, dy: f32, alpha: f32| {
        let m = (radius * 1.6).ceil() as i32 + 1;
        let at = (x - m + dx.round() as i32, y - m + dy.round() as i32);
        if dst.halo(&mut pm, m as usize, at, radius, color, (alpha * opacity).clamp(0.0, 1.0)) {
            if alpha > 1.0 {
                dst.halo(&mut pm, m as usize, at, radius, color, ((alpha - 1.0) * opacity).min(1.0));
            }
            return;
        }
        let Some(mut s) = dst.blank(w + 2 * m as u32, h + 2 * m as u32) else { return };
        s.over(m, m, &mut pm, 1.0, BlendMode::SourceOver);
        s.tint(color);
        s.blur(radius);
        dst.over(at.0, at.1, &mut s, (alpha * opacity).clamp(0.0, 1.0), BlendMode::SourceOver);
        if alpha > 1.0 {
            dst.over(at.0, at.1, &mut s, ((alpha - 1.0) * opacity).min(1.0), BlendMode::SourceOver);
        }
    };
    if let Some(s) = &l.shadow {
        halo(s.blur * k, s.color, s.offset.x * k, s.offset.y * k, 1.0);
    }
    if let Some(g) = &l.glow {
        halo(g.radius * k, g.color, 0.0, 0.0, g.strength);
    }
    dst.over(x, y, &mut pm, opacity, blend_mode(l.blend));
}

/// Ombre ou lueur d'un grand rayon : l'opacité du calque est réduite, floutée, puis posée d'un seul passage.
/// `margin` : bord ajouté autour du calque ; `at` : place du coin de l'ombre. Rend `false` si le rayon est petit.
fn wide_halo(dst: &mut Pixmap, pm: &Pixmap, margin: usize, at: (i32, i32), radius: f32, color: Color, alpha: f32) -> bool {
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let (w, h) = (pw + 2 * margin, ph + 2 * margin);
    let f = shrink(radius, w, h);
    if f == 1 {
        return false;
    }
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let Some(mut small) = Pixmap::new(sw as u32, sh as u32) else { return true };
    let mut sums = vec![0u32; sw * sh];
    for (y, row) in pm.data().chunks_exact(pw * 4).enumerate() {
        let line = &mut sums[(y + margin) / f * sw..][..sw];
        for (x, p) in row.chunks_exact(4).enumerate() {
            line[(x + margin) / f] += p[3] as u32;
        }
    }
    let (k, area) = ([color.r, color.g, color.b, 255].map(|v| v as f32 / 255.0), (f * f) as f32);
    for (d, s) in small.data_mut().chunks_exact_mut(4).zip(&sums) {
        let a = *s as f32 / area * color.a as f32 / 255.0;
        for n in 0..4 {
            d[n] = (a * k[n] + 0.5) as u8;
        }
    }
    let r = radius / f as f32;
    blur_xy(&mut small, r / 2.0, r / 2.0, 3);
    let (s, one) = (small.data(), 1.0 / f as f32);
    let spot = |v: usize, n: usize| {
        let u = ((v as f32 + 0.5) * one - 0.5).max(0.0);
        let i = (u as usize).min(n - 1);
        (i, (i + 1).min(n - 1), u - i as f32)
    };
    // Seulement ce qui tombe dans l'image.
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (x0, x1) = (at.0.max(0), (at.0 + w as i32).min(dw));
    let (y0, y1) = (at.1.max(0), (at.1 + h as i32).min(dh));
    if x0 >= x1 {
        return true;
    }
    let cols: Vec<_> = (x0..x1).map(|x| spot((x - at.0) as usize, sw)).collect();
    let mut line = vec![[0.0f32; 4]; sw];
    for y in y0..y1 {
        let (a, b, t) = spot((y - at.1) as usize, sh);
        for (i, l) in line.iter_mut().enumerate() {
            let (p, q) = (&s[(a * sw + i) * 4..][..4], &s[(b * sw + i) * 4..][..4]);
            *l = std::array::from_fn(|n| (p[n] as f32 + (q[n] as f32 - p[n] as f32) * t) * alpha);
        }
        let row = &mut dst.data_mut()[(y * dw + x0) as usize * 4..(y * dw + x1) as usize * 4];
        for (d, &(a, b, t)) in row.chunks_exact_mut(4).zip(&cols) {
            let (p, q) = (&line[a], &line[b]);
            let top = p[3] + (q[3] - p[3]) * t;
            if top < 0.3 {
                continue;
            }
            let keep = 1.0 - top / 255.0;
            for n in 0..4 {
                d[n] = (p[n] + (q[n] - p[n]) * t + d[n] as f32 * keep + 0.5).min(255.0) as u8;
            }
            for n in 0..3 {
                d[n] = d[n].min(d[3]);
            }
        }
    }
    true
}

/// Plus grand déplacement entre deux instants, et déplacement commun s'il est le même partout.
fn travel(a: &[Item], b: &[Item]) -> (f32, Option<(f32, f32)>) {
    let mut max = 0f32;
    let mut same: Option<(f32, f32)> = None;
    let mut uniform = true;
    for (i, j) in a.iter().zip(b) {
        for (c, d) in i.area.corners().into_iter().zip(j.area.corners()) {
            let (p, q) = (i.proj.map(c.0, c.1), j.proj.map(d.0, d.1));
            let v = (q.0 - p.0, q.1 - p.1);
            max = max.max(v.0.hypot(v.1));
            let r = *same.get_or_insert(v);
            uniform &= (v.0 - r.0).abs() < 0.7 && (v.1 - r.1).abs() < 0.7;
        }
    }
    (max, same.filter(|_| uniform))
}

// ---------------------------------------------------------------- élément

fn item<S: Surface>(dst: &mut S, off: (f32, f32), it: &Item, alpha: f32) {
    let alpha = alpha * it.alpha;
    if it.clip.is_none() && it.blur < 0.4 && it.flash < 0.002 {
        raw(dst, &it.proj.shifted(-off.0, -off.1), it, alpha);
        return;
    }
    let b = ink(it);
    let b = Box2::new(b.x0 - off.0, b.y0 - off.1, b.x1 - off.0, b.y1 - off.1);
    let limit = Box2::new(0.0, 0.0, dst.width() as f32, dst.height() as f32).grow(it.blur * 2.0);
    let Some((x, y, w, h)) = region(b, limit) else { return };
    let Some(mut pm) = dst.blank(w, h) else { return };
    let o = (off.0 + x as f32, off.1 + y as f32);
    raw(&mut pm, &it.proj.shifted(-o.0, -o.1), it, 1.0);
    if it.flash >= 0.002 {
        pm.flash(it.flash);
    }
    if it.blur >= 0.4 {
        pm.blur(it.blur);
    }
    if let Some(c) = &it.clip {
        pm.keep(polygon(&c.iter().map(|p| (p.0 - o.0, p.1 - o.1)).collect::<Vec<_>>()));
    }
    dst.over(x, y, &mut pm, alpha, BlendMode::SourceOver);
}

fn sk(c: Color, alpha: f32) -> tiny_skia::Color {
    let f = |v: u8| v as f32 / 255.0;
    tiny_skia::Color::from_rgba(f(c.r), f(c.g), f(c.b), (f(c.a) * alpha).clamp(0.0, 1.0)).unwrap()
}

fn shader(p: &Paint, proj: &Proj, alpha: f32) -> Shader<'static> {
    let stops = |s: &[(f32, Color)]| -> Vec<GradientStop> {
        s.iter().map(|(t, c)| GradientStop::new(*t, sk(*c, alpha))).collect()
    };
    let last = |s: &[(f32, Color)]| Shader::SolidColor(sk(s.last().map_or(Color::CLEAR, |s| s.1), alpha));
    match p {
        Paint::Solid(c) => Shader::SolidColor(sk(*c, alpha)),
        Paint::Linear { a, b, stops: s } => {
            let ts = proj.affine_near((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (a, b) = (Point::from_xy(a.0, a.1), Point::from_xy(b.0, b.1));
            LinearGradient::new(a, b, stops(s), SpreadMode::Pad, ts).unwrap_or_else(|| last(s))
        }
        Paint::Radial { c, r, stops: s } => {
            let ts = proj.affine_near(c.0, c.1);
            let c = Point::from_xy(c.0, c.1);
            RadialGradient::new(c, 0.0, c, *r, stops(s), SpreadMode::Pad, ts)
                .unwrap_or_else(|| last(s))
        }
    }
}

fn raw<S: Surface>(dst: &mut S, proj: &Proj, it: &Item, alpha: f32) {
    match &it.geom {
        Geom::Path(path, even_odd) => {
            let Some(path) = proj.path(path) else { return };
            let rule = if *even_odd { FillRule::EvenOdd } else { FillRule::Winding };
            dst.path(path, shader(&it.paint, proj, alpha), rule);
        }
        Geom::Image { asset, radius, look, part, hold, edge: None, relief, grade: None } => {
            dst.photo(proj, asset, *part, hold.as_ref(), it.area, *radius, look, relief.as_ref(), alpha)
        }
        Geom::Image { asset, radius, look, part, hold, edge, relief, grade } => {
            let limit = Box2::new(0.0, 0.0, dst.width() as f32, dst.height() as f32);
            let Some((x, y, w, h)) = region(it.area.mapped(proj).grow(1.0), limit) else { return };
            let Some(mut pm) = dst.blank(w, h) else { return };
            let near = proj.shifted(-x as f32, -y as f32);
            pm.photo(&near, asset, *part, hold.as_ref(), it.area, *radius, look, relief.as_ref(), 1.0);
            if let Some(g) = grade {
                grading::grade(&mut pm, g, &near, it.area);
            }
            if let Some(edge) = edge {
                pm.keep(near.path(edge));
            }
            dst.over(x, y, &mut pm, alpha, BlendMode::SourceOver);
        }
    }
}

/// Part de l'agrandissement net, et sa force, pour `zoom` pixels d'écran par pixel d'image. Une image qui grossit y passe peu à peu.
fn finesse(look: &PhotoLook, zoom: f32) -> (f32, f32) {
    if look.fine <= 0.0 { (0.0, 0.0) } else { (smooth(zoom, 1.0, 1.25), look.fine) }
}

/// Un point entre les quatre pixels du milieu. Les pixels sont écoutés le long du contour qui passe là, pas en travers :
/// il reste net, sans marches d'escalier. Même calcul que `crisp` sur la carte graphique.
fn crisp(c: &[[[f32; 4]; 4]; 4], ax: f32, ay: f32, force: f32) -> [f32; 4] {
    let l: [[f32; 4]; 4] = std::array::from_fn(|j| std::array::from_fn(|i| (0.299 * c[j][i][0] + 0.587 * c[j][i][1] + 0.114 * c[j][i][2]) / 255.0));
    // Le sens des contours, d'après les pentes des quatre pixels du milieu.
    let w = [(1.0 - ax) * (1.0 - ay), ax * (1.0 - ay), (1.0 - ax) * ay, ax * ay];
    let gx = [l[1][2] - l[1][0], l[1][3] - l[1][1], l[2][2] - l[2][0], l[2][3] - l[2][1]];
    let gy = [l[2][1] - l[0][1], l[2][2] - l[0][2], l[3][1] - l[1][1], l[3][2] - l[1][2]];
    let sum = |a: &[f32; 4], b: &[f32; 4]| w[0] * a[0] * b[0] + w[1] * a[1] * b[1] + w[2] * a[2] * b[2] + w[3] * a[3] * b[3];
    let (xx, yy, xy) = (sum(&gx, &gx), sum(&gy, &gy), sum(&gx, &gy));
    let gap = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
    let clear = gap / (xx + yy + 1e-3);
    // Direction en travers du contour.
    let (dx, dy) = if xx >= yy { (xx - yy + gap, 2.0 * xy) } else { (2.0 * xy, yy - xx + gap) };
    let long = (dx * dx + dy * dy).sqrt();
    let (dx, dy) = if long > 1e-6 { (dx / long, dy / long) } else { (1.0, 0.0) };
    let across = 1.0 + (1.0 / dx.abs().max(dy.abs()) - 1.0) * clear;
    let along = 1.0 - 0.5 * clear;
    let lobe = 0.5 - 0.29 * clear;
    let edge = 1.0 / lobe;
    let x = [-1.0 - ax, -ax, 1.0 - ax, 2.0 - ax];
    let (mut sum, mut all) = ([0.0; 4], 0.0);
    let (mut soft, mut much) = ([0.0; 4], 0.0);
    for (j, row) in c.iter().enumerate() {
        let y = j as f32 - 1.0 - ay;
        let w: [f32; 4] = std::array::from_fn(|i| {
            let (u, v) = ((x[i] * dx + y * dy) * across, (y * dx - x[i] * dy) * along);
            let d = u * u + v * v;
            let d = if d < edge { d } else { edge };
            let (a, b) = (0.4 * d - 1.0, lobe * d - 1.0);
            (1.5625 * a * a - 0.5625) * b * b
        });
        let g: [f32; 4] = std::array::from_fn(|i| {
            let g = 1.0 - (x[i] * x[i] + y * y) / 4.0;
            let g = if g > 0.0 { g } else { 0.0 };
            g * g
        });
        for (i, p) in row.iter().enumerate() {
            for n in 0..4 {
                sum[n] += w[i] * p[n];
                soft[n] += g[i] * p[n];
            }
        }
        all += w[0] + w[1] + w[2] + w[3];
        much += g[0] + g[1] + g[2] + g[3];
    }
    let mut out: [f32; 4] = std::array::from_fn(|n| {
        let four = [c[1][1][n], c[1][2][n], c[2][1][n], c[2][2][n]];
        let (lo, hi) = (four.iter().copied().fold(f32::MAX, f32::min), four.iter().copied().fold(f32::MIN, f32::max));
        let v = sum[n] / all;
        // Un peu de marge pour le piqué, sans liseré clair autour des contours.
        let room = (hi - lo) * 0.08 * force;
        (v + (v - soft[n] / much) * force * 1.6).clamp(lo - room, hi + room).clamp(0.0, 255.0)
    });
    for n in 0..3 {
        out[n] = out[n].min(out[3]);
    }
    out
}

/// Dessine une image, en perspective s'il le faut, avec son traitement d'affiche.
#[allow(clippy::too_many_arguments)]
fn photo(
    dst: &mut Pixmap,
    proj: &Proj,
    asset: &Asset,
    part: [f32; 4],
    hold: Option<&Homo>,
    area: Box2,
    radius: f32,
    look: &PhotoLook,
    relief: Option<&Lit>,
    alpha: f32,
) {
    let Some(inv) = proj.inverse() else { return };
    // Une partie de l'image est derrière la caméra.
    let crossed = !area.corners().iter().all(|c| proj.faces(c.0, c.1));
    let limit = Box2::new(0.0, 0.0, dst.width() as f32, dst.height() as f32);
    let Some((x0, y0, w, h)) = region(area.mapped(proj).grow(1.0), limit) else { return };
    let (cx, cy) = area.center();
    let scale = proj.scale_near(cx, cy).max(1e-4);
    let (pw, ph) = (part[2] - part[0], part[3] - part[1]);
    let img = asset.level(scale * area.w() / (pw * asset.image.width() as f32));
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let (src, line) = (img.data(), img.width() as usize);
    let hold = hold.map(|h| h.pixels(img.width() as usize, img.height() as usize).0.map(|v| v as f32));
    let lit = relief.map(|r| (r, asset.slopes(img)));
    let side = area.w().max(area.h()) / pw.max(ph);
    let texel = |x: i32, y: i32| -> [f32; 4] {
        let x = x.within(0, img.width() as i32 - 1) as usize;
        let y = y.within(0, img.height() as i32 - 1) as usize;
        let i = (y * img.width() as usize + x) * 4;
        [src[i] as f32, src[i + 1] as f32, src[i + 2] as f32, src[i + 3] as f32]
    };
    let fine = finesse(look, scale * area.w() / (pw * iw));
    let radius = radius.within(0.0, area.w().min(area.h()) / 2.0);
    let (hw, hh) = (area.w() / 2.0, area.h() / 2.0);
    let rgb = |c: Color| [c.r as f32, c.g as f32, c.b as f32];
    let (dark, light) = (rgb(look.dark), rgb(look.light));
    let treated = look.tone != PhotoTone::Original || look.contrast != 0.0 || look.halftone > 0.0;
    // La trame devient invisible, puis moirée, quand ses points sont plus petits qu'un pixel.
    let cell = look.dot.max(2.0);
    let ht = look.halftone.clamp(0.0, 1.0) * smooth(cell * scale, 1.6, 3.2);
    let freq = std::f32::consts::TAU / cell * std::f32::consts::FRAC_1_SQRT_2;
    let soft = (1.4 / (cell * scale)).clamp(0.05, 0.5);
    let stride = dst.width() as usize * 4;
    let data = dst.data_mut();
    let one = |py: i32, row: &mut [u8]| {
        let row = &mut row[x0 as usize * 4..(x0 as usize + w as usize) * 4];
        for (i, d) in row.chunks_exact_mut(4).enumerate() {
            let at = (x0 as f32 + i as f32 + 0.5, py as f32 + 0.5);
            if crossed && inv.ahead(at.0, at.1).is_none() {
                continue;
            }
            let (x, y) = Proj::unmap(&inv, at.0, at.1);
            // Distance au bord du rectangle arrondi, pour un contour lisse.
            let (ex, ey) = ((x - cx).abs() - hw + radius, (y - cy).abs() - hh + radius);
            let far = ex.max(ey);
            let dist = if far <= 0.0 { far } else { ex.max(0.0).hypot(ey.max(0.0)) } - radius;
            let cover = (0.5 - dist * scale).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let u = (part[0] + (x - area.x0) / area.w() * pw) * iw - 0.5;
            let v = (part[1] + (y - area.y0) / area.h() * ph) * ih - 0.5;
            let (u, v) = hold.map_or((u, v), |m| {
                let (u, v) = (u + 0.5, v + 0.5);
                let z = m[6] * u + m[7] * v + m[8];
                ((m[0] * u + m[1] * v + m[2]) / z - 0.5, (m[3] * u + m[4] * v + m[5]) / z - 0.5)
            });
            let (fu, fv) = (u.floor(), v.floor());
            let (ax, ay) = (u - fu, v - fv);
            let (iu, iv) = (fu as i32, fv as i32);
            let (a, b, c, e) = if iu >= 0 && iv >= 0 && iu + 1 < img.width() as i32 && iv + 1 < img.height() as i32 {
                // Loin des bords, les quatre points se suivent en mémoire.
                let at = (iv as usize * line + iu as usize) * 4;
                let (top, low) = (&src[at..at + 8], &src[at + line * 4..at + line * 4 + 8]);
                let four = |s: &[u8]| [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32];
                (four(&top[..4]), four(&top[4..]), four(&low[..4]), four(&low[4..]))
            } else {
                (texel(iu, iv), texel(iu + 1, iv), texel(iu, iv + 1), texel(iu + 1, iv + 1))
            };
            let mut px: [f32; 4] = std::array::from_fn(|n| {
                let top = a[n] + (b[n] - a[n]) * ax;
                let bottom = c[n] + (e[n] - c[n]) * ax;
                top + (bottom - top) * ay
            });
            if fine.0 > 0.0 {
                let near: [[[f32; 4]; 4]; 4] = if iu >= 1 && iv >= 1 && iu + 2 < img.width() as i32 && iv + 2 < img.height() as i32 {
                    let at = ((iv as usize - 1) * line + iu as usize - 1) * 4;
                    std::array::from_fn(|j| {
                        let s: &[u8; 16] = src[at + j * line * 4..][..16].try_into().unwrap();
                        std::array::from_fn(|i| std::array::from_fn(|n| s[i * 4 + n] as f32))
                    })
                } else {
                    std::array::from_fn(|j| std::array::from_fn(|i| texel(iu + i as i32 - 1, iv + j as i32 - 1)))
                };
                let sharp = crisp(&near, ax, ay, fine.1);
                px = std::array::from_fn(|n| px[n] + (sharp[n] - px[n]) * fine.0);
            }
            if px[3] <= 0.2 {
                continue;
            }
            if treated {
                let un = 1.0 / px[3];
                let col: [f32; 3] = std::array::from_fn(|n| (px[n] * un).min(1.0));
                let mut lum = 0.299 * col[0] + 0.587 * col[1] + 0.114 * col[2];
                let gain = 1.0 + look.contrast * 1.6;
                lum = ((lum - 0.5) * gain + 0.5).clamp(0.0, 1.0);
                let mut screen = 1.0;
                if ht > 0.0 {
                    let (p, q) = ((x + y) * freq, (x - y) * freq);
                    let level = 0.5 + 0.25 * (p.cos() + q.cos());
                    screen = smooth(lum, level - soft, level + soft);
                }
                let out: [f32; 3] = match look.tone {
                    PhotoTone::Original => std::array::from_fn(|n| {
                        let c = ((col[n] - 0.5) * gain + 0.5).clamp(0.0, 1.0);
                        c * (1.0 - ht * 0.6 * (1.0 - screen)) * 255.0
                    }),
                    PhotoTone::Mono => {
                        let l = lum + (screen - lum) * ht;
                        [l * 255.0; 3]
                    }
                    PhotoTone::Duo => {
                        let l = lum + (screen - lum) * ht;
                        std::array::from_fn(|n| dark[n] + (light[n] - dark[n]) * l)
                    }
                };
                for n in 0..3 {
                    px[n] = out[n] * px[3] / 255.0;
                }
            }
            if let Some((r, slopes)) = &lit {
                r.shine(&mut px, slopes.at(iu, iv, ax, ay), ((x - cx) / side, (y - cy) / side));
            }
            let m = cover * alpha;
            if m >= 1.0 && px[3] >= 254.99 {
                for n in 0..3 {
                    d[n] = (px[n] + 0.5).min(255.0) as u8;
                }
                d[3] = 255;
                continue;
            }
            let keep = 1.0 - px[3] * m / 255.0;
            for n in 0..4 {
                d[n] = (px[n] * m + d[n] as f32 * keep + 0.5).min(255.0) as u8;
            }
            // Le format prémultiplié interdit une couleur plus forte que l'opacité.
            for n in 0..3 {
                d[n] = d[n].min(d[3]);
            }
        }
    };
    let rows = &mut data[y0 as usize * stride..(y0 as usize + h as usize) * stride];
    let threads = if fine.0 > 0.0 && w * h > 60_000 { std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8) } else { 1 };
    let each = (h as usize).div_ceil(threads).max(1);
    let band = |(k, band): (usize, &mut [u8])| band.chunks_exact_mut(stride).enumerate().for_each(|(i, row)| one(y0 + (k * each + i) as i32, row));
    if threads == 1 {
        return band((0, rows));
    }
    std::thread::scope(|s| {
        let band = &band;
        rows.chunks_mut(each * stride).enumerate().for_each(|x| drop(s.spawn(move || band(x))));
    });
}

// ---------------------------------------------------------------- effets

/// Remplace les couleurs par une seule, en gardant la silhouette.
fn tint(pm: &mut Pixmap, c: Color) {
    let a = c.a as u32;
    let k = [c.r as u32, c.g as u32, c.b as u32];
    for d in pm.data_mut().chunks_exact_mut(4) {
        let m = d[3] as u32 * a / 255;
        for n in 0..3 {
            d[n] = (k[n] * m / 255) as u8;
        }
        d[3] = m as u8;
    }
}

/// Où passe le reflet à l'instant `t`, sur une image de cette hauteur. Rien : il est entre deux passages.
fn sheen(s: &Shine, t: f32, x0: f32, x1: f32, h: f32, tall: f32) -> Option<((f32, f32), (f32, f32))> {
    let t = t - s.delay;
    let sweep = s.sweep.max(0.05);
    let c = t % s.every.max(sweep);
    if t < 0.0 || c >= sweep {
        return None;
    }
    let w = (x1 - x0).max(1.0);
    let half = (w * s.width).max(2.0);
    let e = crate::Ease::Smooth.apply(c / sweep);
    let x = x0 - half - h * 0.4 + (w + 2.0 * half + h * 0.8) * e;
    let y = tall / 2.0;
    let (dx, dy) = (half * 0.94, half * 0.34);
    Some(((x - dx, y - dy), (x + dx, y + dy)))
}

fn shine(pm: &mut Pixmap, s: &Shine, t: f32, x0: f32, x1: f32, h: f32) {
    let Some((a, b)) = sheen(s, t, x0, x1, h, pm.height() as f32) else { return };
    let stops = vec![
        GradientStop::new(0.0, sk(s.color.alpha(0), 1.0)),
        GradientStop::new(0.5, sk(s.color, 1.0)),
        GradientStop::new(1.0, sk(s.color.alpha(0), 1.0)),
    ];
    let (a, b) = (Point::from_xy(a.0, a.1), Point::from_xy(b.0, b.1));
    let Some(sh) = LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity()) else {
        return;
    };
    let paint = tiny_skia::Paint { shader: sh, blend_mode: BlendMode::SourceAtop, ..Default::default() };
    if let Some(r) = Rect::from_xywh(0.0, 0.0, pm.width() as f32, pm.height() as f32) {
        pm.fill_rect(r, &paint, Transform::identity(), None);
    }
}

/// Élargit la silhouette d'une bordure unie, comme une photo découpée aux ciseaux.
fn cutout(pm: &mut Pixmap, width: f32, c: Color) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    // Vecteur vers le point plein le plus proche, propagé en deux passes.
    const FAR: (i16, i16) = (8000, 8000);
    let mut near: Vec<(i16, i16)> =
        pm.data().chunks_exact(4).map(|p| if p[3] > 127 { (0, 0) } else { FAR }).collect();
    let len = |v: (i16, i16)| v.0 as i32 * v.0 as i32 + v.1 as i32 * v.1 as i32;
    let mut relax = |i: usize, j: usize, dx: i16, dy: i16| {
        let o = near[j];
        if o == FAR {
            return;
        }
        let v = (o.0 + dx, o.1 + dy);
        if len(v) < len(near[i]) {
            near[i] = v;
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                relax(i, i - 1, -1, 0);
            }
            if y > 0 {
                relax(i, i - w, 0, -1);
                if x > 0 {
                    relax(i, i - w - 1, -1, -1);
                }
                if x + 1 < w {
                    relax(i, i - w + 1, 1, -1);
                }
            }
        }
        for x in (0..w.saturating_sub(1)).rev() {
            relax(y * w + x, y * w + x + 1, 1, 0);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                relax(i, i + 1, 1, 0);
            }
            if y + 1 < h {
                relax(i, i + w, 0, 1);
                if x > 0 {
                    relax(i, i + w - 1, -1, 1);
                }
                if x + 1 < w {
                    relax(i, i + w + 1, 1, 1);
                }
            }
        }
        for x in 1..w {
            relax(y * w + x, y * w + x - 1, -1, 0);
        }
    }
    let k = [c.r as f32, c.g as f32, c.b as f32, 255.0];
    let alpha = c.a as f32 / 255.0;
    // Opacité de chaque pixel avant dessin : elle situe le bord à une fraction de pixel près.
    let edge: Vec<u8> = pm.data().chunks_exact(4).map(|p| p[3]).collect();
    for (i, (d, v)) in pm.data_mut().chunks_exact_mut(4).zip(&near).enumerate() {
        if d[3] == 255 || *v == FAR {
            continue;
        }
        let seed = (i as i64 + v.0 as i64 + v.1 as i64 * w as i64) as usize;
        let inner = edge.get(seed).map_or(0.5, |a| (*a as f32 / 255.0 - 0.5).max(0.0));
        let cover = (width + 0.5 + inner - (len(*v) as f32).sqrt()).clamp(0.0, 1.0) * alpha;
        let under = cover * (255 - d[3]) as f32 / 255.0;
        for n in 0..4 {
            d[n] = (d[n] as f32 + k[n] * under + 0.5).min(255.0) as u8;
        }
        for n in 0..3 {
            d[n] = d[n].min(d[3]);
        }
    }
}

/// Moyenne de plusieurs images, pour le flou de mouvement.
struct Accum {
    sum: Vec<u16>,
    n: u16,
    w: u32,
    h: u32,
}

impl Accum {
    fn new(w: u32, h: u32) -> Accum {
        Accum { sum: vec![0; w as usize * h as usize * 4], n: 0, w, h }
    }
    fn add(&mut self, p: &Pixmap) {
        for (s, v) in self.sum.iter_mut().zip(p.data()) {
            *s += *v as u16;
        }
        self.n += 1;
    }
    fn finish(self) -> Pixmap {
        let mut out = Pixmap::new(self.w, self.h).unwrap();
        let n = self.n.max(1);
        for (d, s) in out.data_mut().iter_mut().zip(&self.sum) {
            *d = ((s + n / 2) / n) as u8;
        }
        out
    }
}

type Px = [f32; 4];

/// Moyenne glissante sur une ligne. `half` peut être fractionnaire : le flou grandit sans à-coups.
fn box_line(src: &[Px], dst: &mut [Px], half: f32) {
    let n = src.len() as i32;
    let h = half.floor() as i32;
    let f = half - h as f32;
    let k = 1.0 / (2.0 * half + 1.0);
    let at = |i: i32| if i >= 0 && i < n { src[i as usize] } else { [0.0; 4] };
    let mut sum = [0.0f32; 4];
    for i in 0..=h.min(n - 1) {
        let p = at(i);
        for c in 0..4 {
            sum[c] += p[c];
        }
    }
    for i in 0..n {
        let (a, b) = (at(i - h - 1), at(i + h + 1));
        for c in 0..4 {
            dst[i as usize][c] = (sum[c] + f * (a[c] + b[c])) * k;
            // Fenêtre suivante.
            sum[c] += b[c];
        }
        let out = at(i - h);
        for c in 0..4 {
            sum[c] -= out[c];
        }
    }
}

/// Applique `passes` moyennes glissantes à chaque ligne et écrit le résultat tourné de 90°.
fn lines_transposed(src: &[u8], w: usize, h: usize, half: f32, passes: u32) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    let mut a = vec![[0.0f32; 4]; w];
    let mut b = a.clone();
    for y in 0..h {
        let row = &src[y * w * 4..(y + 1) * w * 4];
        for (d, s) in a.iter_mut().zip(row.chunks_exact(4)) {
            *d = [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32];
        }
        if half > 0.0 {
            for _ in 0..passes {
                box_line(&a, &mut b, half);
                std::mem::swap(&mut a, &mut b);
            }
        }
        for (x, p) in a.iter().enumerate() {
            let i = (x * h + y) * 4;
            for c in 0..4 {
                out[i + c] = (p[c] + 0.5) as u8;
            }
        }
    }
    out
}

fn blur_xy(pm: &mut Pixmap, hx: f32, hy: f32, passes: u32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let turned = lines_transposed(pm.data(), w, h, hx, passes);
    let back = lines_transposed(&turned, h, w, hy, passes);
    pm.data_mut().copy_from_slice(&back);
}

/// Traînée le long d'un déplacement horizontal ou vertical.
fn streak(pm: &mut Pixmap, v: (f32, f32)) {
    blur_xy(pm, v.0.abs() / 2.0, v.1.abs() / 2.0, 1);
}


/// Réduction qui ne se voit pas une fois l'image floutée de ce rayon.
fn shrink(radius: f32, w: usize, h: usize) -> usize {
    let mut f = 1;
    while radius / f as f32 > 9.0 && w.min(h) / f > 8 {
        f *= 2;
    }
    f
}

/// Combien de fois réduire un calque que la mise au point trouble de ce rayon : il n'a plus de détail à perdre.
fn coarse(radius: f32, q: Quality) -> usize {
    let finest = if q == Quality::Full { 5.0 } else { 1.9 };
    let mut f = 1;
    while f < 8 && radius / f as f32 > finest {
        f *= 2;
    }
    f
}

/// Dessine un calque trouble en petit, le floute, puis le pose agrandi. `place` : ce qu'il couvre à l'image.
fn hazy<S: Surface>(dst: &mut S, items: &[Item], samples: &[Vec<Item>], place: Option<(i32, i32, u32, u32)>, blur: f32, f: usize, opacity: f32) {
    let Some((x, y, w, h)) = place else { return };
    let n = f as i32;
    let (x0, y0) = (x.div_euclid(n), y.div_euclid(n));
    let size = |a: i32, long: u32, a0: i32| ((a + long as i32 - a0 * n) as u32).div_ceil(f as u32);
    let (sw, sh) = (size(x, w, x0), size(y, h, y0));
    let sets: Vec<&[Item]> = std::iter::once(items).chain(samples.iter().map(|s| &s[..])).collect();
    let draw = |set: &[Item], pm: &mut S| set.iter().for_each(|it| item(pm, (x0 as f32, y0 as f32), &it.scaled(1.0 / f as f32), 1.0));
    let Some(mut small) = dst.blank(sw, sh) else { return };
    if samples.is_empty() {
        draw(items, &mut small);
    } else {
        small.mean(sets.len(), &mut |i, pm| draw(sets[i], pm));
    }
    small.blur(even(blur, f as f32));
    dst.enlarge(&mut small, (x0, y0), f, (x, y, w, h), opacity);
}

/// Agrandit `f` fois une petite image et la pose, d'un seul passage. `from` : son coin, en pixels à elle.
fn enlarge(dst: &mut Pixmap, small: &Pixmap, (x0, y0): (i32, i32), f: usize, (x, y, w, h): (i32, i32, u32, u32), opacity: f32) {
    let (sw, sh) = (small.width(), small.height());
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (left, right) = (x.max(0), (x + w as i32).min(dw));
    let (top, bottom) = (y.max(0), (y + h as i32).min(dh));
    if left >= right || top >= bottom {
        return;
    }
    let (sw, sh, k) = (sw as usize, sh as usize, 1.0 / f as f32);
    let find = |at: i32, from: i32, n: usize| {
        let u = ((at as f32 + 0.5) * k - from as f32 - 0.5).within(0.0, n as f32 - 1.0);
        let i = (u as usize).min(n - 1);
        (i, (i + 1).min(n - 1), u - i as f32)
    };
    let cols: Vec<(usize, usize, f32)> = (left..right).map(|x| find(x, x0, sw)).collect();
    let s = small.data();
    let stride = dw as usize * 4;
    let mut line = vec![[0f32; 4]; sw];
    let data = dst.data_mut();
    for y in top..bottom {
        let (a, b, v) = find(y, y0, sh);
        let (r0, r1) = (&s[a * sw * 4..][..sw * 4], &s[b * sw * 4..][..sw * 4]);
        for ((d, p), q) in line.iter_mut().zip(r0.chunks_exact(4)).zip(r1.chunks_exact(4)) {
            *d = std::array::from_fn(|c| (p[c] as f32 + (q[c] as f32 - p[c] as f32) * v) * opacity);
        }
        let row = &mut data[y as usize * stride..][left as usize * 4..right as usize * 4];
        for (d, &(a, b, u)) in row.chunks_exact_mut(4).zip(&cols) {
            let (p, q) = (&line[a], &line[b]);
            let px: [f32; 4] = std::array::from_fn(|c| p[c] + (q[c] - p[c]) * u);
            if px[3] < 0.25 {
                continue;
            }
            let keep = 1.0 - px[3] / 255.0;
            for c in 0..4 {
                d[c] = (px[c] + d[c] as f32 * keep + 0.5).min(255.0) as u8;
            }
            for c in 0..3 {
                d[c] = d[c].min(d[3]);
            }
        }
    }
}

/// Rayon à donner à l'image réduite `f` fois pour que l'ensemble soit aussi flou qu'à pleine taille : réduire puis
/// agrandir floute déjà un peu.
fn even(radius: f32, f: f32) -> f32 {
    let spread = (radius * radius + 2.0 * radius) / 4.0 - (f * f - 1.0) / 12.0 - f * f / 6.0;
    (1.0 + 4.0 * spread.max(0.0) / (f * f)).sqrt() - 1.0
}

/// Flou doux. Les grands rayons sont calculés sur une image réduite : même aspect, bien plus vite.
pub fn blur_pixmap(pm: &mut Pixmap, radius: f32) {
    if radius < 0.3 {
        return;
    }
    let f = shrink(radius, pm.width() as usize, pm.height() as usize) as u32;
    if f == 1 {
        blur_xy(pm, radius / 2.0, radius / 2.0, 3);
        return;
    }
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let fu = f as usize;
    // Bord compris : la dernière case peut dépasser l'image, elle compte alors du vide.
    let (sw, sh) = (w.div_ceil(fu), h.div_ceil(fu));
    let Some(mut small) = Pixmap::new(sw as u32, sh as u32) else { return };
    {
        let src = pm.data();
        let area = (fu * fu) as u32;
        let mut sums = vec![[0u32; 4]; sw];
        for (sy, out) in small.data_mut().chunks_exact_mut(sw * 4).enumerate() {
            sums.fill([0; 4]);
            for y in sy * fu..((sy + 1) * fu).min(h) {
                for (x, p) in src[y * w * 4..(y + 1) * w * 4].chunks_exact(4).enumerate() {
                    let s = &mut sums[x / fu];
                    for c in 0..4 {
                        s[c] += p[c] as u32;
                    }
                }
            }
            for (d, s) in out.chunks_exact_mut(4).zip(&sums) {
                for c in 0..4 {
                    d[c] = ((s[c] + area / 2) / area) as u8;
                }
            }
        }
    }
    let r = radius / f as f32;
    blur_xy(&mut small, r / 2.0, r / 2.0, 3);
    let s = small.data();
    let k = 1.0 / f as f32;
    // Agrandissement bilinéaire.
    let cols: Vec<(usize, usize, f32)> = (0..w)
        .map(|x| {
            let u = ((x as f32 + 0.5) * k - 0.5).max(0.0);
            let i = (u as usize).min(sw - 1);
            (i * 4, (i + 1).min(sw - 1) * 4, u - i as f32)
        })
        .collect();
    for (y, row) in pm.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let v = ((y as f32 + 0.5) * k - 0.5).max(0.0);
        let j = (v as usize).min(sh - 1);
        let fy = v - j as f32;
        let r0 = &s[j * sw * 4..][..sw * 4];
        let r1 = &s[(j + 1).min(sh - 1) * sw * 4..][..sw * 4];
        for (d, &(a, b, fx)) in row.chunks_exact_mut(4).zip(&cols) {
            for c in 0..4 {
                let top = r0[a + c] as f32 * (1.0 - fx) + r0[b + c] as f32 * fx;
                let bottom = r1[a + c] as f32 * (1.0 - fx) + r1[b + c] as f32 * fx;
                d[c] = (top + (bottom - top) * fy + 0.5) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------- fond et grain

/// Bruit fixe et réparti, entre -0,5 et 0,5 : évite les bandes dans les dégradés sombres.
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0 - 0.5
}

type BackKey = (FillMode, Color, Color, u32, u32, u32);
static BACKS: Mutex<Vec<(BackKey, Arc<Pixmap>)>> = Mutex::new(Vec::new());

/// Un calque de fond. Une vidéo transparente n'en montre aucun.
fn ground<S: Surface>(dst: &mut S, l: &Layer, t: f64, o: &Options) {
    let alpha = l.opacity.at(t).clamp(0.0, 1.0) * scene::fading(l, t);
    if o.transparent && board_of(l).is_none() || alpha <= 0.001 || l.fill.mode == FillMode::None {
        return;
    }
    let clear = |c: Color| l.fill.mode != FillMode::Solid && c.a < 255;
    if alpha >= 0.999 && l.blend == Blend::Normal && !clear(l.fill.c1.at(t)) && !clear(l.fill.c2.at(t)) {
        return dst.back(&l.fill, t);
    }
    let Some(mut b) = dst.blank(dst.width(), dst.height()) else { return };
    b.back(&l.fill, t);
    dst.over(0, 0, &mut b, alpha, blend_mode(l.blend));
}

fn background(dst: &mut Pixmap, f: &Fill, t: f64) {
    let (c1, c2) = (f.c1.at(t), f.c2.at(t));
    let (w, h) = (dst.width(), dst.height());
    match f.mode {
        FillMode::None => {}
        FillMode::Solid => dst.fill(sk(c1, 1.0)),
        FillMode::Linear | FillMode::Radial => {
            let key = (f.mode, c1, c2, f.angle.to_bits(), w, h);
            let hit = BACKS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|e| e.0 == key).map(|e| e.1.clone());
            let pm = hit.unwrap_or_else(|| {
                let pm = Arc::new(gradient(f.mode, c1, c2, f.angle, w, h));
                let mut m = BACKS.lock().unwrap_or_else(|e| e.into_inner());
                if m.len() >= 6 {
                    m.remove(0);
                }
                m.push((key, pm.clone()));
                pm
            });
            dst.data_mut().copy_from_slice(pm.data());
        }
    }
}

fn gradient(mode: FillMode, c1: Color, c2: Color, angle: f32, w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    let f = |c: Color| {
        let a = c.a as f32 / 255.0;
        [c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, c.a as f32]
    };
    let (a, b) = (f(c1), f(c2));
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (s, c) = angle.to_radians().sin_cos();
    let len = w as f32 * c.abs() + h as f32 * s.abs();
    let radius = cx.hypot(cy);
    for (y, row) in pm.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        let dy = y as f32 + 0.5 - cy;
        for (x, d) in row.chunks_exact_mut(4).enumerate() {
            let dx = x as f32 + 0.5 - cx;
            let t = if mode == FillMode::Linear {
                (dx * c + dy * s) / len + 0.5
            } else {
                dx.hypot(dy) / radius
            };
            let t = t.clamp(0.0, 1.0);
            let n = noise(x as u32, y as u32);
            d[3] = (a[3] + (b[3] - a[3]) * t + 0.5) as u8;
            for i in 0..3 {
                d[i] = ((a[i] + (b[i] - a[i]) * t + n + 0.5).max(0.0) as u8).min(d[3]);
            }
        }
    }
    pm
}

/// Grain de papier : fixe, de la même taille apparente quelle que soit la définition.
fn grain(pm: &mut Pixmap, amount: f32, k: f32) {
    let w = pm.width() as usize;
    let cell = (k * 1.25).max(1.0);
    let amp = amount * 34.0;
    let cols: Vec<u32> = (0..w).map(|x| (x as f32 / cell) as u32).collect();
    for (y, row) in pm.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let v = (y as f32 / cell) as u32;
        for (d, &u) in row.chunks_exact_mut(4).zip(&cols) {
            // Un bruit fin et un bruit plus large : l'aspect d'un papier plutôt que d'un écran.
            let n = noise(u, v) * 0.7 + noise(u / 3 + 7919, v / 3) * 0.3;
            let n = n * amp;
            for c in 0..3 {
                d[c] = (d[c] as f32 + n + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{Motion, Preset, Unit};

    fn project(layers: Vec<Layer>) -> Project {
        let mut p = Project::blank(Aspect::Square);
        p.next_id = 100;
        p.scenes[0].background = Fill::solid(Color::BLACK);
        p.scenes[0].layers = layers;
        p
    }

    fn rect(w: f32, h: f32, c: Color) -> Layer {
        let kind = Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h));
        let mut l = Layer::new(1, "r", kind, 0.0, 5.0);
        l.pos = vec2(540.0, 540.0).into();
        l.fill = Fill::solid(c);
        l
    }

    fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * pm.width() + x) * 4) as usize;
        pm.data()[i..i + 4].try_into().unwrap()
    }

    fn shot(p: &Project, t: f64, w: u32) -> Pixmap {
        render(p, t, &Options::fit(p, w))
    }

    #[test]
    fn draws_a_shape_where_it_should_be() {
        let p = project(vec![rect(400.0, 200.0, Color::hex(0xFF3A0A))]);
        let pm = shot(&p, 1.0, 1080);
        assert_eq!(px(&pm, 540, 540), [255, 58, 10, 255]);
        assert_eq!(px(&pm, 345, 445), [255, 58, 10, 255]);
        assert_eq!(px(&pm, 335, 540), [0, 0, 0, 255]);
    }

    #[test]
    fn same_picture_at_every_size() {
        let mut l = rect(300.0, 300.0, Color::WHITE);
        l.rot = 30.0.into();
        l.tilt_y = 40.0.into();
        let p = project(vec![l]);
        let (small, big) = (shot(&p, 1.0, 270), shot(&p, 1.0, 2160));
        for (x, y) in [(135, 135), (100, 150), (170, 120), (20, 20), (90, 90)] {
            let (a, b) = (px(&small, x, y)[0], px(&big, x * 8 + 4, y * 8 + 4)[0]);
            assert!((a as i32 - b as i32).abs() < 40, "({x},{y}) {a} {b}");
        }
    }

    #[test]
    fn rendering_is_repeatable() {
        let mut p = project(vec![rect(300.0, 300.0, Color::WHITE)]);
        p.grain = 0.5;
        p.scenes[0].background = Fill::radial(Color::hex(0x333344), Color::BLACK);
        assert_eq!(shot(&p, 1.0, 200).data(), shot(&p, 1.0, 200).data());
    }

    #[test]
    fn layers_only_show_during_their_time() {
        let mut l = rect(300.0, 300.0, Color::WHITE);
        (l.start, l.end) = (1.0, 2.0);
        let p = project(vec![l]);
        assert_eq!(px(&shot(&p, 0.5, 108), 54, 54)[0], 0);
        assert_eq!(px(&shot(&p, 1.5, 108), 54, 54)[0], 255);
        assert_eq!(px(&shot(&p, 2.0, 108), 54, 54)[0], 0);
    }

    #[test]
    fn transparent_export_keeps_an_empty_background() {
        let p = project(vec![rect(300.0, 300.0, Color::WHITE)]);
        let o = Options { transparent: true, ..Options::fit(&p, 108) };
        let pm = render(&p, 1.0, &o);
        assert_eq!(px(&pm, 5, 5), [0; 4]);
        assert_eq!(px(&pm, 54, 54), [255; 4]);
    }

    #[test]
    fn whip_transition_empties_the_scene_then_shows_the_next() {
        let mut p = project(vec![rect(300.0, 300.0, Color::WHITE)]);
        let mut n = p.clone_scene(0);
        n.background = Fill::solid(Color::hex(0xFF0000));
        n.layers.clear();
        p.scenes.push(n);
        assert_eq!(px(&shot(&p, 4.0, 108), 54, 54), [255; 4]);
        // Juste avant la coupe, le contenu est sorti et le fond a changé.
        let end = px(&shot(&p, 4.999, 108), 54, 54);
        assert!(end[0] > 245 && end[1] < 10, "{end:?}");
        assert_eq!(px(&shot(&p, 5.0, 108), 54, 54), [255, 0, 0, 255]);
    }

    #[test]
    fn every_transition_starts_on_the_old_scene_and_ends_on_the_new_one() {
        for (kind, name) in TransitionKind::ALL {
            for (dir, _) in Dir::ALL {
                let mut p = project(vec![]);
                let mut n = p.clone_scene(0);
                n.background = Fill::solid(Color::WHITE);
                p.scenes.push(n);
                p.scenes[0].transition = Transition { kind, dir, dur: 0.5, color: None, late: false };
                assert_eq!(px(&shot(&p, 4.4, 54), 27, 27)[0], 0, "{name}");
                assert_eq!(px(&shot(&p, 5.0, 54), 27, 27)[0], 255, "{name}");
                if kind != TransitionKind::Cut {
                    assert!(px(&shot(&p, 4.999, 54), 27, 27)[0] > 235, "{name}");
                }
            }
        }
    }

    /// Un carré blanc à gauche dans la première scène, un carré rouge à droite dans la suivante.
    fn two(kind: TransitionKind, dir: Dir) -> Project {
        let mut p = project(vec![rect(200.0, 200.0, Color::WHITE)]);
        let mut n = p.clone_scene(0);
        n.layers[0].fill = Fill::solid(Color::hex(0xFF0000));
        p.scenes.push(n);
        p.scenes[0].transition = Transition { kind, dir, dur: 1.0, color: None, late: false };
        p
    }

    #[test]
    fn a_blurred_glide_carries_both_scenes_the_same_way() {
        let p = two(TransitionKind::Glide, Dir::Left);
        // Où se trouve chaque carré : le milieu de ce qu'on en voit, sur la ligne du centre.
        let place = |t: f64| {
            let pm = shot(&p, t, 270);
            let mid = |f: &dyn Fn([u8; 4]) -> f32| {
                let v: Vec<f32> = (0..270).map(|x| f(px(&pm, x, 135))).collect();
                let all: f32 = v.iter().sum();
                (all, v.iter().enumerate().map(|(x, v)| x as f32 * v).sum::<f32>() / all.max(1.0))
            };
            (mid(&|c| c[1] as f32), mid(&|c| (c[0] - c[1]) as f32))
        };
        let (a, b) = (place(4.3), place(4.5));
        assert!(a.0.0 > 500.0 && a.0.1 < 125.0, "l'ancien part à gauche : {a:?}");
        assert!(b.1.0 > 500.0 && b.1.1 > 145.0, "le nouveau arrive de la droite : {b:?}");
        assert!(b.0.1 < a.0.1 && b.0.0 < a.0.0, "l'ancien s'efface en partant : {a:?} {b:?}");
        // À la fin, le nouveau est exactement à sa place.
        assert_eq!(shot(&p, 5.0, 270).data(), {
            let mut q = p.clone();
            q.scenes.remove(0);
            shot(&q, 0.0, 270)
        }.data());
    }

    #[test]
    fn a_growing_disc_starts_from_the_disc_of_the_scene_and_covers_everything() {
        let mut p = two(TransitionKind::Disc, Dir::Up);
        let mut l = rect(300.0, 300.0, Color::hex(0x00A040));
        if let Kind::Shape(s) = &mut l.kind {
            s.shape = ShapeKind::Ellipse;
        }
        (l.id, l.pos) = (77, vec2(300.0, 300.0).into());
        p.scenes[0].layers.insert(0, l);
        let green = [0, 0xA0, 0x40, 255];
        let count = |t: f64| shot(&p, t, 108).pixels().iter().filter(|c| c.green() > 100 && c.red() < 30).count();
        // Il grandit autour de son centre, par-dessus le reste, puis il n'y a plus que lui.
        assert_eq!(px(&shot(&p, 4.02, 108), 30, 30), green);
        assert!(count(4.02) < 1200 && count(4.3) > count(4.02) + 500, "{} {}", count(4.02), count(4.3));
        assert_eq!(count(4.56), 108 * 108, "tout est couvert avant de montrer la suite");
        // Sans rond, il part du milieu avec la couleur la plus vive.
        let q = two(TransitionKind::Disc, Dir::Up);
        assert_eq!(px(&shot(&q, 4.56, 108), 2, 2), [255, 0, 0, 255]);
    }

    #[test]
    fn a_mosaic_brings_the_next_scene_square_by_square_with_white_flashes() {
        let mut p = Project::empty("t", 1920, 1080);
        let red = Fill::solid(Color::hex(0xB00000));
        p.scenes.push(Scene::new(1, "a", 2.0, Fill::solid(Color::BLACK)));
        p.scenes.push(Scene::new(2, "b", 2.0, red));
        p.scenes[0].transition = Transition { kind: TransitionKind::Mosaic, dir: Dir::Right, dur: 1.0, color: None, late: false };
        let (cols, rows) = scene::tiles(1920.0, 1080.0, 4.0);
        assert_eq!((cols, rows), (7, 4));
        assert_eq!(scene::tiles(1080.0, 1920.0, 4.0), (4, 7));
        let cells = |t: f64| -> Vec<[u8; 4]> {
            let pm = shot(&p, t, 192);
            (0..rows)
                .flat_map(|j| (0..cols).map(move |i| (i, j)))
                .map(|(i, j)| {
                    let at = |dx: u32, dy: u32| px(&pm, (i * 192 + dx) / cols, (j * 108 + dy) / rows);
                    // Un carreau est d'une seule couleur, jusqu'à ses bords.
                    assert_eq!(at(20, 15), at(172, 93));
                    at(96, 54)
                })
                .collect()
        };
        let mid = cells(1.5);
        let old = mid.iter().filter(|c| c[0] < 10).count();
        let new = mid.iter().filter(|c| c[0] > 160 && c[1] < 10).count();
        assert!(old >= 5 && new >= 5, "{old} anciens, {new} nouveaux");
        // Vers la droite : le côté gauche arrive avant le côté droit.
        let side = |c: u32| (0..rows).map(|j| mid[(j * cols + c) as usize][0] as u32).sum::<u32>();
        assert!(side(0) > side(6) + 200, "{} {}", side(0), side(6));
        let white = (0..20).flat_map(|k| cells(1.0 + k as f64 * 0.05)).filter(|c| c[1] > 240).count();
        assert!((3..60).contains(&white), "{white} carreaux blancs");
        assert!(cells(2.0).iter().all(|c| *c == [0xB0, 0, 0, 255]));
    }

    /// Un ciel, une tour rouge devant.
    fn town() -> Arc<Asset> {
        let mut pm = Pixmap::new(640, 360).unwrap();
        for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 640, i / 640);
            let c = if (280..360).contains(&x) && y > 60 || y > 280 { [150, 40, 30] } else { [150 + (y / 6) as u8, 190, 235] };
            d.copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
        Arc::new(Asset::plain(pm))
    }

    fn over_town(tuck: Option<Tuck>, flash: Option<Flash>) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.assets.insert(9, town());
        let s = &mut p.scenes[0];
        s.layers.clear();
        let kind = Kind::Image(ImageProps { flash, ..ImageProps::new(9, vec2(1920.0, 1080.0)) });
        let mut photo = Layer::new(1, "ville", kind, 0.0, 3.0);
        photo.pos = vec2(960.0, 540.0).into();
        let bar = ShapeProps::new(ShapeKind::Rect, 1600.0, 200.0);
        let mut title = Layer::new(2, "titre", Kind::Shape(bar), 0.0, 3.0);
        (title.pos, title.fill, title.tuck) = (vec2(960.0, 400.0).into(), Fill::solid(Color::hex(0x00FF00)), tuck);
        s.layers.extend([photo, title]);
        p
    }

    fn color(p: &Project, t: f64, x: u32, y: u32) -> [u8; 3] {
        let pm = render(p, t, &Options::fit(p, 640));
        let c = pm.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    #[test]
    fn a_title_slips_between_the_sky_and_the_buildings() {
        let (free, held) = (over_town(None, None), over_town(Some(Tuck::Sky), None));
        // Devant le ciel, mais derrière la tour.
        assert_eq!((color(&free, 1.0, 100, 133), color(&held, 1.0, 100, 133)), ([0, 255, 0], [0, 255, 0]));
        assert_eq!((color(&free, 1.0, 320, 133), color(&held, 1.0, 320, 133)), ([0, 255, 0], [150, 40, 30]));
        // L'enregistrement s'en souvient, et une photo sans ciel ne cache rien.
        assert!(serde_json::to_string(&held.scenes[0]).unwrap().contains("tuck") && !serde_json::to_string(&free.scenes[0]).unwrap().contains("tuck"));
        let mut dark = over_town(Some(Tuck::Sky), None);
        dark.assets.insert(9, Arc::new(Asset::plain({ let mut pm = Pixmap::new(64, 36).unwrap(); pm.fill(tiny_skia::Color::from_rgba8(20, 60, 20, 255)); pm })));
        assert_eq!(color(&dark, 1.0, 320, 133), [0, 255, 0]);
    }

    #[test]
    fn a_tucked_title_stays_behind_during_a_transition() {
        let mut p = over_town(Some(Tuck::Sky), None);
        let t = Transition { dur: 0.6, ..Transition::of(TransitionKind::Whip) };
        p.scenes[0].layers.push(Layer::new(3, "passage", Kind::Pass(t), 2.7, 3.3));
        // Le balayage démarre à peine : la tour cache toujours le titre.
        let c = color(&p, 2.72, 320, 133);
        assert!(c[0] > 100 && c[1] < 90, "{c:?}");
        assert!(color(&p, 2.72, 100, 133)[1] > 200);
    }

    #[test]
    fn the_scenery_flashes_and_the_sky_stays() {
        let flash = Flash { on: FlashOn::Scenery, at: 0.5, ..Flash::default() };
        let p = over_town(None, Some(flash));
        let tower = |t| color(&p, t, 320, 260);
        assert_eq!((tower(0.4), tower(0.55), tower(2.0)), ([150, 40, 30], [255; 3], [150, 40, 30]));
        assert!(tower(0.8)[1] > 60 && tower(0.8)[1] < 250, "il s'éteint peu à peu : {:?}", tower(0.8));
        assert!(color(&p, 0.55, 30, 20)[0] < 160);
        // En tranches, la gauche s'allume avant la droite.
        let p = over_town(None, Some(Flash { on: FlashOn::All, slices: true, ..flash }));
        assert!(color(&p, 0.54, 20, 300) == [255; 3] && color(&p, 0.54, 620, 300) == [150, 40, 30]);
    }

    #[test]
    fn a_flash_turns_white_whatever_its_shape_then_shows_its_colours() {
        let mut l = rect(400.0, 400.0, Color::hex(0x0000C0));
        if let Kind::Shape(s) = &mut l.kind {
            s.shape = ShapeKind::Ellipse;
        }
        l.enter = Some(Motion::new(Preset::Flash, 1.0));
        let p = project(vec![l]);
        assert_eq!(px(&shot(&p, 0.2, 540), 270, 270), [255; 4]);
        // Le blanc garde la forme du calque.
        assert_eq!(px(&shot(&p, 0.2, 540), 180, 180), [0, 0, 0, 255]);
        let half = px(&shot(&p, 0.65, 540), 270, 270);
        assert!(half[0] > 60 && half[0] < 200, "{half:?}");
        assert_eq!(px(&shot(&p, 1.0, 540), 270, 270), [0, 0, 0xC0, 255]);
    }

    #[test]
    fn light_tiles_shine_square_by_square_and_change_with_time() {
        let d = DecorProps { style: DecorStyle::Tiles, size: vec2(1080.0, 1080.0), count: 4, scale: 1.0, speed: 1.0, angle: 0.0, seed: 5 };
        let mut l = Layer::new(1, "c", Kind::Decor(d), 0.0, 5.0);
        l.pos = vec2(540.0, 540.0).into();
        l.fill = Fill::solid(Color::WHITE);
        let p = project(vec![l]);
        let see = |t: f64| {
            let pm = shot(&p, t, 432);
            let c: Vec<u8> = (0..16u32).map(|i| px(&pm, (i % 4) * 108 + 54, (i / 4) * 108 + 54)[0]).collect();
            (0..16u32).for_each(|i| assert_eq!(px(&pm, (i % 4) * 108 + 40, (i / 4) * 108 + 70)[0], c[i as usize]));
            c
        };
        let (a, b) = (see(1.0), see(3.0));
        assert!(a.iter().max().unwrap() - a.iter().min().unwrap() > 40, "{a:?}");
        assert_ne!(a, b);
    }

    #[test]
    fn blur_spreads_light_without_losing_much_of_it() {
        for r in [2.0, 7.5, 40.0] {
            let mut pm = Pixmap::new(300, 300).unwrap();
            let c = tiny_skia::Paint { shader: Shader::SolidColor(tiny_skia::Color::WHITE), ..Default::default() };
            pm.fill_rect(Rect::from_xywh(120.0, 120.0, 60.0, 60.0).unwrap(), &c, Transform::identity(), None);
            let sum = |p: &Pixmap| p.data().iter().map(|v| *v as f64).sum::<f64>();
            let before = sum(&pm);
            blur_pixmap(&mut pm, r);
            let after = sum(&pm);
            assert!((after / before - 1.0).abs() < 0.05, "rayon {r} : {before} -> {after}");
            assert!(px(&pm, 117, 150)[3] > 0);
        }
    }

    #[test]
    fn a_hazy_layer_drawn_small_looks_like_the_careful_one() {
        let mut p = project(vec![rect(700.0, 500.0, Color::WHITE), rect(420.0, 300.0, Color::hex(0x2246D2))]);
        for (i, l) in p.scenes[0].layers.iter_mut().enumerate() {
            (l.rot, l.away) = (20.0.into(), 1.0 + i as f32);
        }
        let pose = crate::Pose { x: 0.12, ..Default::default() };
        p.scenes[0].camera = Some(crate::Camera { path: pose.into(), ..Default::default() });
        // Une ombre invisible oblige à dessiner le calque en pleine finesse.
        let mut careful = p.clone();
        careful.scenes[0].layers.iter_mut().for_each(|l| l.shadow = Some(Shadow { color: Color::CLEAR, offset: vec2(0.0, 0.0), blur: 0.0 }));
        // En lecture, le bord d'un calque à peine flou peut varier un peu.
        for (q, most) in [(Quality::Full, (16, 0.4)), (Quality::Draft, (45, 0.9))] {
            for blur in [0.3, 0.6, 1.0] {
                let see = |p: &mut Project| {
                    p.scenes[0].camera.as_mut().unwrap().blur = blur;
                    let mut o = Options::fit(p, 1200);
                    o.quality = q;
                    render(p, 1.0, &o)
                };
                let (a, b) = (see(&mut p), see(&mut careful));
                let gap = |a: &u8, b: &u8| a.abs_diff(*b) as u64;
                let worst = a.data().iter().zip(b.data()).map(|(a, b)| gap(a, b)).max().unwrap();
                let mean = a.data().iter().zip(b.data()).map(|(a, b)| gap(a, b)).sum::<u64>() as f64 / a.data().len() as f64;
                assert!(worst > 0 && worst < most.0 && mean < most.1, "{q:?} {blur} : {worst} {mean:.2}");
            }
        }
    }

    #[test]
    fn cutout_adds_a_border_of_the_right_width() {
        let mut l = rect(200.0, 200.0, Color::hex(0xFF0000));
        l.cutout = Some(Stroke { color: Color::WHITE, width: 20.0 });
        let pm = shot(&project(vec![l]), 1.0, 1080);
        assert_eq!(px(&pm, 540, 540), [255, 0, 0, 255]);
        assert_eq!(px(&pm, 430, 540), [255; 4]);
        assert_eq!(px(&pm, 415, 540), [0, 0, 0, 255]);
    }

    #[test]
    fn photo_duotone_uses_the_two_chosen_colors() {
        let mut src = Pixmap::new(64, 32).unwrap();
        for (i, d) in src.data_mut().chunks_exact_mut(4).enumerate() {
            let v = if i % 64 < 32 { 0 } else { 255 };
            d.copy_from_slice(&[v, v, v, 255]);
        }
        let asset = Asset::decode("t.png", src.encode_png().unwrap()).unwrap();
        let look = PhotoLook {
            tone: PhotoTone::Duo,
            dark: Color::hex(0x102030),
            light: Color::hex(0xF0E0C0),
            ..Default::default()
        };
        let kind = Kind::Image(ImageProps { look, ..ImageProps::new(9, vec2(800.0, 400.0)) });
        let mut l = Layer::new(1, "photo", kind, 0.0, 5.0);
        l.pos = vec2(540.0, 540.0).into();
        let mut p = project(vec![l]);
        p.assets.insert(9, Arc::new(asset));
        let pm = shot(&p, 1.0, 1080);
        assert_eq!(px(&pm, 300, 540), [0x10, 0x20, 0x30, 255]);
        assert_eq!(px(&pm, 800, 540), [0xF0, 0xE0, 0xC0, 255]);
        assert_eq!(px(&pm, 100, 540), [0, 0, 0, 255]);
    }

    #[test]
    fn words_appear_one_after_another() {
        let mut l = Layer::new(1, "t", Kind::Text(TextProps::new("MMM MMM", "Inter Tight", 900, 200.0)), 0.0, 5.0);
        l.pos = vec2(540.0, 540.0).into();
        l.enter = Some(Motion::new(Preset::Blur, 1.0).by(Unit::Word, 0.9));
        let p = project(vec![l]);
        let ink = |t: f64| {
            let pm = shot(&p, t, 540);
            let side = |a: u32, b: u32| {
                (a..b).map(|x| (200..340).map(|y| px(&pm, x, y)[0] as u32).sum::<u32>()).sum::<u32>()
            };
            (side(0, 265), side(275, 540))
        };
        let (left, right) = ink(0.4);
        assert!(left > 100_000 && right < 1000, "{left} {right}");
        let (left, right) = ink(2.0);
        assert!(left > 100_000 && right > 100_000, "{left} {right}");
    }

    #[test]
    fn spoken_words_land_when_they_are_said_whatever_the_entrance() {
        let shown = |enter: Option<Motion>, spoken: &[f32], t: f64| {
            let mut tp = TextProps::new("MM MM MM", "Inter Tight", 900, 150.0);
            tp.spoken = spoken.to_vec();
            let mut l = Layer::new(1, "t", Kind::Text(tp), 0.0, 5.0);
            l.pos = vec2(540.0, 540.0).into();
            l.enter = enter;
            let pm = shot(&project(vec![l]), t, 540);
            let ink = |a: u32, b: u32| (a..b).flat_map(|x| (200..340).map(move |y| (x, y))).map(|(x, y)| px(&pm, x, y)[0] as f32 / 255.0).sum::<f32>();
            [(0, 175), (185, 355), (365, 540)].map(|(a, b)| ink(a, b))
        };
        let full = shown(None, &[], 1.0);
        for enter in [Some(Motion::new(Preset::Fade, 0.3)), Some(Motion::new(Preset::Fade, 0.3).by(Unit::Letter, 0.5).delay(3.0)), None] {
            let at = |t: f64| {
                let v = shown(enter, &[0.5, 0.8, 2.0], t);
                [0, 1, 2].map(|i| (v[i] / full[i] * 20.0).round() as i32 * 5)
            };
            assert_eq!(at(0.3), [0, 0, 0]);
            assert_eq!(at(1.2), [100, 100, 0], "{enter:?}");
            assert_eq!(at(2.4), [100, 100, 100]);
        }
        // À l'instant dit, le mot est à moitié là.
        let half = shown(Some(Motion::new(Preset::Fade, 0.4)), &[1.0, 1.5, 2.0], 1.0)[0] / full[0];
        assert!((0.3..0.7).contains(&half), "{half}");
        // Un mot ajouté après coup, sans instant, arrive après les autres.
        let v = shown(None, &[0.5, 0.8], 0.9);
        assert!(v[1] > full[1] * 0.9 && v[2] == 0.0, "{v:?}");
        assert!(shown(None, &[0.5, 0.8], 1.6)[2] > full[2] * 0.9);
    }

    /// Un bord penché, en petit : `fine` règle son agrandissement.
    fn grown(fine: f32, size: f32) -> Pixmap {
        let mut src = Pixmap::new(24, 24).unwrap();
        for (i, d) in src.data_mut().chunks_exact_mut(4).enumerate() {
            let v = if (i % 24) as f32 + (i / 24) as f32 * 0.5 < 18.0 { 40 } else { 220 };
            d.copy_from_slice(&[v, v, v, 255]);
        }
        let asset = Asset::decode("t.png", src.encode_png().unwrap()).unwrap();
        let look = PhotoLook { fine, ..Default::default() };
        let mut l = Layer::new(1, "photo", Kind::Image(ImageProps { look, ..ImageProps::new(9, vec2(size, size)) }), 0.0, 5.0);
        l.pos = vec2(540.0, 540.0).into();
        let mut p = project(vec![l]);
        p.assets.insert(9, Arc::new(asset));
        shot(&p, 1.0, 1080)
    }

    #[test]
    fn an_enlarged_edge_stays_crisp() {
        // Points encore entre les deux tons : moins il y en a, plus le bord est net.
        let grey = |pm: &Pixmap| (300..780).flat_map(|y| (300..780).map(move |x| (x, y))).filter(|(x, y)| (70..190).contains(&px(pm, *x, *y)[0])).count();
        let (soft, crisp) = (grown(0.0, 800.0), grown(0.5, 800.0));
        assert!(grey(&crisp) * 10 < grey(&soft) * 8, "{} {}", grey(&soft), grey(&crisp));
        // Et rien ne déborde des deux tons, à une petite marge près.
        for (x, y) in (300..780).map(|k| (k, 1080 - k)) {
            let v = px(&crisp, x, y)[0];
            assert!((18..=242).contains(&v), "{v}");
        }
    }

    #[test]
    fn a_picture_that_is_not_enlarged_is_unchanged() {
        assert_eq!(grown(0.0, 24.0).data(), grown(1.0, 24.0).data());
        assert_eq!(grown(0.0, 16.0).data(), grown(1.0, 16.0).data());
    }
}
