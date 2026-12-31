//! Un montage, plusieurs formats. Changer de format refait la mise en page : un modèle prend celle qu'il a pour ce
//! format, et ce qu'on a posé soi-même garde son côté de l'image, à une taille lisible.
//!
//! Chaque calque retient sa place dans chaque format où on l'a retouché. Le reste (textes, couleurs, moments,
//! réglages des photos) est commun : corrigé dans l'un, il l'est partout.

use crate::Within;
use crate::anim::{Anim, Lerp};
use crate::camera::{Make, Pose, focal};
use crate::geom::Box2;
use crate::label::LabelProps;
use crate::list::Words;
use crate::model::*;
use crate::templates;
use crate::{captions, scene};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// Largeur et hauteur d'un format.
pub type Size = (u32, u32);

/// D'où vient une place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum How {
    /// Du modèle, dessiné pour ce format.
    Made,
    /// Calculée. Tant qu'on n'y touche pas, elle est recalculée à chaque fois.
    Auto,
    /// Réglée par la personne.
    Hand,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    size: Size,
    how: How,
    place: Place,
}

/// Les places d'un calque dans les autres formats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Forms {
    /// Le format où il a été posé.
    home: Size,
    list: Vec<Entry>,
}

impl Forms {
    fn at(&self, size: Size) -> Option<&Entry> {
        self.list.iter().find(|e| e.size == size)
    }

    fn put(&mut self, size: Size, how: How, place: Place) {
        self.list.retain(|e| e.size != size);
        self.list.push(Entry { size, how, place });
        self.list.sort_by_key(|e| e.size);
    }

    /// Les images clés du calque ont changé d'instant : celles des autres formats aussi.
    pub(crate) fn time(&mut self, f: &dyn Fn(f64) -> f64) {
        for e in &mut self.list {
            e.place.pos.time_keys(f);
            e.place.scale.time_keys(f);
            e.place.rot.time_keys(f);
            match &mut e.place.gauge {
                Gauge::Shape { size, .. } | Gauge::Image { size, .. } => size.time_keys(f),
                Gauge::Camera { path, .. } => path.time_keys(f),
                _ => {}
            }
        }
    }
}

/// Ce qui change d'un format à l'autre : où est un calque, et de quelle taille.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    pos: Anim<Vec2>,
    scale: Anim<Vec2>,
    rot: Anim<f32>,
    /// Sens d'un dégradé, et la transparence de ses deux bouts.
    angle: f32,
    ends: [u8; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edge: Option<f32>,
    /// Décalage et flou de l'ombre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shade: Option<[f32; 3]>,
    gauge: Gauge,
}

/// Les mesures propres à chaque sorte de calque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Gauge {
    None,
    Text {
        text: String,
        size: f32,
        fit: f32,
        align: Align,
        tracking: f32,
        line: f32,
        ticker: f32,
        echo: Option<Echo>,
        font: String,
        weight: u16,
    },
    Shape { size: Anim<Vec2>, radius: f32, slant: f32, inner: f32 },
    Image { size: Anim<Vec2>, radius: f32, crop: Option<[f32; 3]> },
    Decor { size: Vec2, count: u32, scale: f32 },
    Globe(f32),
    Banner { size: f32, fit: f32, right: bool },
    Label { size: f32, arm: Vec2, left: bool, pin: Option<Vec2> },
    Camera { make: Option<Make>, path: Anim<Pose> },
    Block { pivot: Vec2, area: [f32; 4], list: Option<Zone> },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Zone {
    zone: [f32; 4],
    scale: f32,
    pitch: f32,
    free: f32,
    middle: bool,
    right: bool,
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split_whitespace()
}

fn same_words(a: &str, b: &str) -> bool {
    words(a).eq(words(b))
}

/// Les valeurs de l'une, aux instants de l'autre quand elles ont autant d'images clés.
fn meld<T: Lerp + Clone>(now: &mut Anim<T>, to: &Anim<T>) {
    if now.keys.len() == to.keys.len() {
        now.v = to.v.clone();
        now.keys.iter_mut().zip(&to.keys).for_each(|(a, b)| a.v = b.v.clone());
    } else {
        *now = to.clone();
    }
}

fn values<T: Lerp + PartialEq>(a: &Anim<T>, b: &Anim<T>) -> bool {
    a.v == b.v && a.keys.len() == b.keys.len() && a.keys.iter().zip(&b.keys).all(|(a, b)| a.v == b.v)
}

impl Place {
    fn of(l: &Layer) -> Place {
        let gauge = match &l.kind {
            Kind::Text(t) => Gauge::Text { text: t.text.clone(), size: t.size, fit: t.fit, align: t.align, tracking: t.tracking, line: t.line_height, ticker: t.ticker_width, echo: t.echo, font: t.font.clone(), weight: t.weight },
            Kind::Shape(s) => Gauge::Shape { size: s.size.clone(), radius: s.radius, slant: s.slant, inner: s.inner },
            Kind::Image(i) => Gauge::Image { size: i.size.clone(), radius: i.radius, crop: i.mount.as_ref().map(|m| [m.x, m.y, m.zoom]) },
            Kind::Decor(d) => Gauge::Decor { size: d.size, count: d.count, scale: d.scale },
            Kind::Globe(g) => Gauge::Globe(g.radius),
            Kind::Banner(b) => Gauge::Banner { size: b.size, fit: b.fit, right: b.right },
            Kind::Label(b) => Gauge::Label { size: b.size, arm: b.arm, left: b.left, pin: b.pin },
            Kind::Camera(Rig { camera: Some(c), .. }) => Gauge::Camera { make: c.make, path: c.path.clone() },
            Kind::Block(b) => Gauge::Block {
                pivot: b.pivot,
                area: b.area,
                list: b.list.as_ref().map(|l| Zone { zone: l.zone, scale: l.scale, pitch: l.pitch, free: l.free, middle: l.middle, right: l.right }),
            },
            _ => Gauge::None,
        };
        Place {
            pos: l.pos.clone(),
            scale: l.scale.clone(),
            rot: l.rot.clone(),
            angle: l.fill.angle,
            ends: [l.fill.c1.v.a, l.fill.c2.v.a],
            edge: l.stroke.as_ref().map(|s| s.width),
            shade: l.shadow.as_ref().map(|s| [s.offset.x, s.offset.y, s.blur]),
            gauge,
        }
    }

    fn text(&self) -> Option<&str> {
        if let Gauge::Text { text, .. } = &self.gauge { Some(text) } else { None }
    }

    /// La même place, quels que soient les mots et les instants.
    fn close(&self, o: &Place) -> bool {
        use Gauge::*;
        let same = match (&self.gauge, &o.gauge) {
            (Text { size: a, fit: b, align: c, tracking: d, line: e, ticker: f, .. }, Text { size: g, fit: h, align: i, tracking: j, line: k, ticker: l, .. }) => (a, b, c, d, e, f) == (g, h, i, j, k, l),
            (Shape { size: a, radius: b, slant: c, inner: d }, Shape { size: e, radius: f, slant: g, inner: h }) => values(a, e) && (b, c, d) == (f, g, h),
            (Image { size: a, radius: b, crop: c }, Image { size: d, radius: e, crop: f }) => values(a, d) && (b, c) == (e, f),
            (Camera { make: a, path: b }, Camera { make: c, path: d }) => a == c && values(b, d),
            (Block { pivot: a, list: b, .. }, Block { pivot: c, list: d, .. }) => (a, b) == (c, d),
            (a, b) => a == b,
        };
        same && values(&self.pos, &o.pos) && values(&self.scale, &o.scale) && values(&self.rot, &o.rot) && self.angle == o.angle
    }

    /// Autant d'images clés : le même mouvement, réglé autrement.
    fn moves_like(&self, o: &Place) -> bool {
        let path = |p: &Place| if let Gauge::Camera { path, .. } = &p.gauge { path.keys.len() } else { 0 };
        self.pos.keys.len() == o.pos.keys.len() && self.scale.keys.len() == o.scale.keys.len() && path(self) == path(o)
    }

    /// Met le calque à cette place.
    fn give(&self, l: &mut Layer) {
        meld(&mut l.pos, &self.pos);
        meld(&mut l.scale, &self.scale);
        meld(&mut l.rot, &self.rot);
        l.fill.angle = self.angle;
        let (a, b) = (l.fill.c1.v.a, l.fill.c2.v.a);
        // Un dégradé qui s'éteint de l'autre côté.
        if (a < b && self.ends[0] > self.ends[1]) || (a > b && self.ends[0] < self.ends[1]) {
            std::mem::swap(&mut l.fill.c1, &mut l.fill.c2);
        }
        if let (Some(s), Some(w)) = (&mut l.stroke, self.edge) {
            s.width = w;
        }
        if let (Some(s), Some([x, y, b])) = (&mut l.shadow, self.shade) {
            (s.offset, s.blur) = (vec2(x, y), b);
        }
        match (&mut l.kind, &self.gauge) {
            (Kind::Text(t), Gauge::Text { text, size, fit, align, tracking, line, ticker, echo, font, weight }) => {
                t.text.clone_from(text);
                t.font.clone_from(font);
                t.weight = *weight;
                (t.size, t.fit, t.align, t.tracking, t.line_height, t.ticker_width) = (*size, *fit, *align, *tracking, *line, *ticker);
                if t.echo.is_some() && echo.is_some() {
                    t.echo = *echo;
                }
            }
            (Kind::Shape(s), Gauge::Shape { size, radius, slant, inner }) => {
                meld(&mut s.size, size);
                (s.radius, s.slant, s.inner) = (*radius, *slant, *inner);
            }
            (Kind::Image(i), Gauge::Image { size, radius, crop }) => {
                let (now, to) = (i.size.v, size.v);
                let ratio = |z: Vec2| z.x / z.y.abs().max(1e-3);
                if i.mount.is_none() && (ratio(now) / ratio(to) - 1.0).abs() > 0.01 {
                    // La photo a été remplacée depuis : elle garde ses proportions.
                    let k = (to.x / now.x.max(1.0)).max(to.y / now.y.max(1.0));
                    i.size.map(|z| *z = vec2(z.x * k, z.y * k));
                } else {
                    meld(&mut i.size, size);
                }
                i.radius = *radius;
                if let (Some(m), Some([x, y, zoom])) = (&mut i.mount, crop) {
                    (m.x, m.y, m.zoom) = (*x, *y, *zoom);
                }
            }
            (Kind::Decor(d), Gauge::Decor { size, count, scale }) => (d.size, d.count, d.scale) = (*size, *count, *scale),
            (Kind::Globe(g), Gauge::Globe(r)) => g.radius = *r,
            (Kind::Banner(b), Gauge::Banner { size, fit, right }) => (b.size, b.fit, b.right) = (*size, *fit, *right),
            (Kind::Label(b), Gauge::Label { size, arm, left, pin }) => {
                (b.size, b.arm, b.left) = (*size, *arm, *left);
                // Rendu à l'objet, ou retenu à sa place : c'est le choix qu'on a fait en dernier.
                if b.pin.is_some() && pin.is_some() {
                    b.pin = *pin;
                }
            }
            (Kind::Camera(Rig { camera: Some(c), .. }), Gauge::Camera { make, path }) => {
                if let (Some(a), Some(b)) = (&mut c.make, make)
                    && a.kind == b.kind
                {
                    a.force = b.force;
                }
                meld(&mut c.path, path);
            }
            (Kind::Block(b), Gauge::Block { pivot, area, list }) => {
                (b.pivot, b.area) = (*pivot, *area);
                if let (Some(l), Some(z)) = (&mut b.list, list) {
                    (l.zone, l.scale, l.pitch, l.free, l.middle, l.right) = (z.zone, z.scale, z.pitch, z.free, z.middle, z.right);
                }
            }
            _ => {}
        }
    }
}

/// Le même texte réécrit, sur autant de lignes que l'ancien.
fn rewrap(now: &TextProps, old: &str) -> String {
    let rows = |s: &str| s.trim().split('\n').count();
    let (n, k) = (rows(old), rows(&now.text));
    if n == k {
        return now.text.clone();
    }
    let flat = words(&now.text).collect::<Vec<_>>().join(" ");
    if n == 1 {
        return flat;
    }
    let w = Words::like(now, &flat);
    let (mut lo, mut hi) = (w.longest(), w.whole().max(w.longest()) * 1.01);
    for _ in 0..16 {
        let m = (lo + hi) / 2.0;
        if w.cut(m).len() > n { lo = m } else { hi = m }
    }
    w.cut(hi).join("\n")
}

/// Un bloc dont chaque calque a sa propre place dans l'image.
fn is_deep(l: &Layer, size: Size) -> bool {
    let Some(b) = l.block().filter(|b| b.list.is_none()) else { return false };
    b.layers.iter().any(|l| l.forms.is_some()) || scene::covers(&frame(size), l, l.rest_time() - l.start)
}

/// Un projet vide de cette taille, pour y mesurer des calques.
fn frame((w, h): Size) -> Project {
    Project::empty("", w, h)
}

fn turn_layers(layers: &mut [Layer], from: Size, to: Size) {
    let deep: Vec<bool> = layers.iter().map(|l| is_deep(l, from)).collect();
    for l in layers.iter_mut() {
        let now = Place::of(l);
        let mut f = l.forms.take().map_or(Forms { home: from, list: Vec::new() }, |f| *f);
        let old = f.at(from).cloned();
        if let (Some(old), Kind::Text(t)) = (&old, &l.kind)
            && old.place.text().is_some_and(|s| !same_words(s, &t.text))
        {
            // Un texte corrigé ici l'est dans tous les formats.
            for e in &mut f.list {
                if let Gauge::Text { text, .. } = &mut e.place.gauge {
                    *text = rewrap(t, text);
                }
            }
        }
        if let (Some(Gauge::Text { font, weight, .. }), Kind::Text(t)) = (old.as_ref().map(|e| &e.place.gauge), &l.kind)
            && (font, weight) != (&t.font, &t.weight)
        {
            for e in &mut f.list {
                if let Gauge::Text { font, weight, .. } = &mut e.place.gauge {
                    (*font, *weight) = (t.font.clone(), t.weight);
                }
            }
        }
        if let Some(old) = &old
            && from == f.home
            && !old.place.moves_like(&now)
        {
            // Un mouvement ajouté ou retiré : la place du modèle n'est plus la bonne.
            f.list.retain(|e| e.how != How::Made);
        }
        match old {
            Some(e) if e.how == How::Auto && e.place.close(&now) => f.list.retain(|e| e.size != from),
            Some(e) if e.how == How::Made && e.place.close(&now) => f.put(from, How::Made, now),
            _ => f.put(from, How::Hand, now),
        }
        l.forms = Some(Box::new(f));
    }
    // Ce qui n'a pas encore de place dans ce format en reçoit une, calculée depuis celui où il a été posé.
    let mut homes: BTreeMap<Size, Vec<usize>> = BTreeMap::new();
    for (i, l) in layers.iter().enumerate() {
        let f = l.forms.as_ref().unwrap();
        if f.at(to).is_none() {
            homes.entry(f.home).or_default().push(i);
        }
    }
    for (home, ids) in homes {
        let mut there: Vec<Layer> = ids.iter().map(|i| layers[*i].clone()).collect();
        for l in &mut there {
            if let Some(e) = l.forms.as_ref().and_then(|f| f.at(home).cloned()) {
                e.place.give(l);
            }
        }
        lay_out(&mut there, home, to);
        for (i, l) in ids.into_iter().zip(&there) {
            layers[i].forms.as_mut().unwrap().put(to, How::Auto, Place::of(l));
        }
    }
    for (l, deep) in layers.iter_mut().zip(deep) {
        let f = l.forms.take().unwrap();
        f.at(to).unwrap().place.give(l);
        l.forms = (f.home != to || f.list.len() > 1).then_some(f);
        if deep && let Some(b) = l.block_mut() {
            turn_layers(&mut b.layers, from, to);
        }
    }
}

// ---------------------------------------------------------------- mise en page

/// Le plus près du bord qu'un élément s'approche, en parts de l'image.
const EDGE: f32 = 0.05;
/// Deux éléments plus proches que cela, en part du petit côté, vont ensemble : un nom et sa fonction.
const NEAR: f32 = 0.03;
/// Un texte seul passe à la ligne plutôt que de rétrécir, jusqu'à ce nombre de lignes.
const LINES: usize = 4;

/// Hauteurs où l'on pose des éléments : en vertical, le bas est caché par les boutons des réseaux.
fn band((w, h): (f32, f32)) -> (f32, f32) {
    if h > w * 1.2 { (h * 0.08, h * 0.82) } else { (h * EDGE, h * 0.94) }
}

#[derive(Clone)]
struct Piece {
    ids: Vec<usize>,
    /// Sa place d'avant.
    old: Box2,
    /// Sa nouvelle place, et de combien il grandit.
    new: Box2,
    k: f32,
    time: (f64, f64),
    /// Une photo ou une vidéo en prend l'essentiel.
    picture: bool,
    /// Un panneau de haut en bas : il fait partie du décor.
    panel: bool,
}

fn center(b: &Box2) -> (f32, f32) {
    ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

fn sized((x, y): (f32, f32), w: f32, h: f32) -> Box2 {
    Box2::new(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

fn meet(a: &Box2, b: &Box2, slack: f32) -> bool {
    a.x0 < b.x1 + slack && b.x0 < a.x1 + slack && a.y0 < b.y1 + slack && b.y0 < a.y1 + slack
}

/// Place, de 0 à 1, d'un morceau entre deux bords. Presque au milieu, il y est.
fn share(a: f32, b: f32, lo: f32, hi: f32, all: f32) -> f32 {
    let (before, after) = (a - lo, hi - b);
    if (a + b - all).abs() < all * 0.04 {
        return 0.5;
    }
    if before + after <= 1.0 {
        return if before <= after { 0.0 } else { 1.0 };
    }
    (before / (before + after)).within(0.0, 1.0)
}

fn scale(l: &mut Layer, k: f32) {
    l.scale.map(|s| *s = vec2(s.x * k, s.y * k));
}

fn moved(l: &mut Layer, k: f32, a: (f32, f32), b: (f32, f32)) {
    l.pos.map(|p| *p = vec2((p.x - a.0) * k + b.0, (p.y - a.1) * k + b.1));
}

/// Refait la mise en page de ces calques, posés pour `from`.
fn lay_out(layers: &mut [Layer], from: Size, to: Size) {
    let (ow, oh, nw, nh) = (from.0 as f32, from.1 as f32, to.0 as f32, to.1 as f32);
    let side = nw.min(nh) / ow.min(oh);
    let (kx, ky, least, most) = (nw / ow, nh / oh, (nw / ow).min(nh / oh), (nw / ow).max(nh / oh));
    let page = frame(from);
    let across = |b: &Box2| b.x0 <= ow * 0.03 && b.x1 >= ow * 0.97;
    let along = |b: &Box2| b.y0 <= oh * 0.03 && b.y1 >= oh * 0.97;
    let mut boxes: Vec<Option<Box2>> = Vec::new();
    // Ceux dont on étire un côté avec l'image.
    let mut spans = vec![(false, false); layers.len()];
    let mut full: Vec<u64> = Vec::new();
    for (i, l) in layers.iter_mut().enumerate() {
        boxes.push(None);
        if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind {
            // Le même glissement, en part de l'image.
            let (x, y) = (kx * focal(ow, oh) / focal(nw, nh), ky * focal(ow, oh) / focal(nw, nh));
            c.path.map(|p| *p = Pose { x: p.x * x, y: p.y * y, pan: p.pan * x, tilt: p.tilt * y, ..*p });
        }
        if l.is_whole() || l.follow.is_some() {
            continue;
        }
        let t = l.rest_time() - l.start;
        let b = scene::content_area(l, t).mapped(&scene::layer_proj(&page, l, t));
        let flat = l.rot.at(t).abs() < 0.5 && matches!(l.kind, Kind::Shape(_) | Kind::Decor(_));
        if across(&b) && along(&b) {
            full.push(l.id);
            if l.block().is_some_and(|b| b.list.is_none()) {
                let b = l.block_mut().unwrap();
                let (old, new) = (b.pivot, vec2(b.pivot.x * kx, b.pivot.y * ky));
                b.pivot = new;
                moved(l, side, (old.x, old.y), (new.x, new.y));
                continue;
            }
            if flat {
                stretch(l, kx, ky);
                l.pos.map(|p| *p = vec2(p.x * kx, p.y * ky));
            } else {
                scale(l, most);
                moved(l, most, (ow / 2.0, oh / 2.0), (nw / 2.0, nh / 2.0));
            }
            continue;
        }
        let ticker = l.text().is_some_and(|t| t.ticker != 0.0);
        let picture = matches!(l.kind, Kind::Image(_));
        spans[i] = ((flat || ticker || picture) && across(&b), flat && along(&b));
        boxes[i] = Some(b);
    }
    // Ce qui se touche au même moment reste ensemble.
    let mut pieces: Vec<Piece> = Vec::new();
    for (i, l) in layers.iter().enumerate() {
        let Some(b) = boxes[i] else { continue };
        let mut p = Piece { ids: vec![i], old: b, new: b, k: side, time: (l.start, l.end), picture: false, panel: false };
        let near = NEAR * ow.min(oh);
        while let Some(j) = pieces.iter().position(|q| q.time.0 < p.time.1 - 0.1 && p.time.0 < q.time.1 - 0.1 && touches(q, &p, &boxes, near)) {
            let q = pieces.swap_remove(j);
            p.ids.extend(q.ids);
            p.old = p.old.union(&q.old);
            p.time = (p.time.0.min(q.time.0), p.time.1.max(q.time.1));
        }
        pieces.push(p);
    }
    let (top, low) = band((nw, nh));
    let (old_top, old_low) = band((ow, oh));
    for p in &mut pieces {
        p.ids.sort();
        // Ce qui va d'un bord à l'autre s'étire à part : il ne compte que dans l'autre sens.
        let own = |f: &dyn Fn(usize) -> bool| p.ids.iter().filter(|i| !f(**i)).filter_map(|i| boxes[*i]).reduce(|a, b| a.union(&b));
        let (wide, tall) = (own(&|i| spans[i].0), own(&|i| spans[i].1));
        let b = Box2::new(wide.map_or(p.old.x0, |b| b.x0), tall.map_or(p.old.y0, |b| b.y0), wide.map_or(p.old.x1, |b| b.x1), tall.map_or(p.old.y1, |b| b.y1));
        p.old = b;
        let area = |i: &usize| boxes[*i].map_or(0.0, |b| b.w() * b.h());
        let pictures: f32 = p.ids.iter().filter(|i| matches!(layers[**i].kind, Kind::Image(_))).map(area).fold(0.0, f32::max);
        p.picture = pictures > b.w() * b.h() * 0.5;
        p.panel = wide.is_none() || tall.is_none() && p.ids.len() == 1;
        if tall.is_none() && p.ids.len() == 1 {
            // Un panneau garde sa part de l'image.
            spans[p.ids[0]] = (true, true);
            continue;
        }
        let inside = b.x0 >= 0.0 && b.x1 <= ow;
        let room = nw * if inside && b.x0.min(ow - b.x1) > ow * 0.02 { 1.0 - 2.0 * EDGE } else { 1.0 };
        let (mut w, mut h) = (b.w() * side, b.h() * side);
        if let [i] = p.ids[..]
            && w > room
            && let Some(z) = wrap(&mut layers[i], room, side)
        {
            // Le texte a changé de lignes : il se place d'après sa nouvelle étendue.
            (w, h) = (z.w() * side, z.h() * side);
            p.old = z;
        } else if w > room && wide.is_some() && tall.is_some() {
            // Un titre et sa date : le titre passe à la ligne et pousse la date.
            let mut rows = p.ids.clone();
            rows.sort_by(|a, b| boxes[*a].map_or(0.0, |b| b.y0).total_cmp(&boxes[*b].map_or(0.0, |b| b.y0)));
            for i in rows {
                let Some(o) = boxes[i] else { continue };
                let on = |j: &usize| *j != i && boxes[*j].is_some_and(|q| o.x0 > q.x0 - 1.0 && o.x1 < q.x1 + 1.0 && center(&o).1 > q.y0 && center(&o).1 < q.y1);
                if o.w() * side <= room || p.ids.iter().any(on) {
                    continue;
                }
                let Some(z) = wrap(&mut layers[i], room, side) else { continue };
                let more = z.h() - o.h();
                for j in &p.ids {
                    let Some(q) = boxes[*j] else { continue };
                    let d = if *j == i { more / 2.0 } else if center(&q).1 > center(&o).1 { more } else { 0.0 };
                    let q = if *j == i { z } else { q };
                    boxes[*j] = Some(Box2::new(q.x0, q.y0 + d, q.x1, q.y1 + d));
                    layers[*j].pos.map(|p| p.y += d);
                }
            }
            if let Some(z) = p.ids.iter().filter_map(|i| boxes[*i]).reduce(|a, b| a.union(&b)) {
                (w, h) = (z.w() * side, z.h() * side);
                p.old = z;
            }
        }
        let b = p.old;
        let inside = b.x0 >= 0.0 && b.x1 <= ow;
        let most = if along(&b) { nh } else { low - top };
        let k = (room / w).min(most / h).min(1.0);
        p.k = if wide.is_none() { side } else { (side * k).max(least) };
        (w, h) = (w * p.k / side, h * p.k / side);
        let x = if inside {
            let edge = ((nw - w) / 2.0).min(nw * EDGE).min(b.x0.min(ow - b.x1).max(0.0) * side);
            edge + (nw - 2.0 * edge - w).max(0.0) * share(b.x0, b.x1, edge / side, ow - edge / side, ow) + w / 2.0
        } else if center(&b).0 < ow / 2.0 {
            b.x0 * p.k + w / 2.0
        } else {
            nw - (ow - b.x1) * p.k - w / 2.0
        };
        let y = if b.y0 >= -1.0 && b.y1 <= oh + 1.0 {
            let mid = (b.y0 + b.y1 - oh).abs() < oh * 0.04;
            if mid { nh / 2.0 } else { top + (low - top - h).max(0.0) * share(b.y0, b.y1, old_top, old_low, 0.0) + h / 2.0 }
        } else if center(&b).1 < oh / 2.0 {
            b.y0 * p.k + h / 2.0
        } else {
            nh - (oh - b.y1) * p.k - h / 2.0
        };
        p.new = sized((x, y), w, h);
    }
    spread_out(&mut pieces, (ow, oh), (nw, nh));
    for p in &pieces {
        let (a, b) = (center(&p.old), center(&p.new));
        for i in &p.ids {
            let l = &mut layers[*i];
            let (x, y) = spans[*i];
            if let Kind::Block(block) = &mut l.kind
                && let Some(list) = &mut block.list
            {
                // Une liste refait ses lignes dans sa nouvelle place, plus haute si elle devient plus étroite.
                let alone = p.ids.len() == 1;
                let taller = if alone { (side / p.k).within(1.0, 1.6) } else { 1.0 };
                let k = if alone { side } else { p.k };
                let (w, h) = ((list.zone[2] - list.zone[0]) * p.k, (list.zone[3] - list.zone[1]) * p.k * taller);
                moved(l, p.k, a, b);
                let Kind::Block(block) = &mut l.kind else { unreachable!() };
                let list = block.list.as_mut().unwrap();
                block.pivot = l.pos.v;
                let c = (block.pivot.x, block.pivot.y);
                list.zone = [c.0 - w / 2.0, c.1 - h / 2.0, c.0 + w / 2.0, c.1 + h / 2.0];
                (list.scale, list.pitch, list.free) = (list.scale * k, list.pitch * k, list.free * p.k);
                block.area = [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0];
                continue;
            }
            if !x && !y {
                scale(l, p.k);
                moved(l, p.k, a, b);
                continue;
            }
            let old = l.pos.clone();
            if matches!(l.kind, Kind::Image(_)) {
                scale(l, kx);
            } else if let Kind::Text(t) = &mut l.kind {
                t.ticker_width *= kx / p.k;
                scale(l, p.k);
            } else {
                stretch(l, if x { kx } else { p.k }, if y { ky } else { p.k });
            }
            moved(l, p.k, a, b);
            for (now, old) in l.pos.keys.iter_mut().map(|k| &mut k.v).chain([&mut l.pos.v]).zip(old.keys.iter().map(|k| &k.v).chain([&old.v])) {
                if x {
                    now.x = old.x * kx;
                }
                if y {
                    now.y = old.y * ky;
                }
            }
        }
    }
    for l in layers.iter_mut().filter(|l| l.follow.is_some()) {
        scale(l, side);
        l.pos.map(|p| *p = vec2(p.x * side, p.y * side));
        let on_all = l.follow.as_ref().is_some_and(|f| full.contains(&f.on));
        if let Kind::Label(LabelProps { pin: Some(p), .. }) = &mut l.kind {
            let k = if on_all { most } else { side };
            let at = |v: f32, o: f32, n: f32| ((v - o / 2.0) * k + n / 2.0).within(n * 0.1, n * 0.9);
            *p = vec2(at(p.x, ow, nw), at(p.y, oh, nh));
        }
    }
}

fn touches(q: &Piece, p: &Piece, boxes: &[Option<Box2>], near: f32) -> bool {
    q.ids.iter().any(|i| p.ids.iter().any(|j| matches!((&boxes[*i], &boxes[*j]), (Some(a), Some(b)) if meet(a, b, near))))
}

fn stretch(l: &mut Layer, kx: f32, ky: f32) {
    match &mut l.kind {
        Kind::Shape(s) => s.size.map(|z| *z = vec2(z.x * kx, z.y * ky)),
        Kind::Decor(d) => d.size = vec2(d.size.x * kx, d.size.y * ky),
        _ => {}
    }
}

/// Coupe un texte seul en lignes qui tiennent dans `room`, une fois `k` fois plus grand. Rend sa nouvelle étendue.
fn wrap(l: &mut Layer, room: f32, k: f32) -> Option<Box2> {
    let across = l.scale.v.x.abs().max(1e-3) * k;
    let Kind::Text(t) = &l.kind else { return None };
    let bare = t.ticker == 0.0 && t.spoken.is_empty() && t.punch.is_none() && t.next.is_none() && t.echo.is_none() && t.tally.is_none();
    if !bare || l.scale.animated() {
        return None;
    }
    let w = Words::like(t, &t.text);
    let rows = w.even(room / across / t.size.max(1.0) * 0.98);
    let had = t.text.split('\n').count();
    if rows.len() <= had || rows.len() > LINES.max(had + 1) {
        return None;
    }
    let mut t = t.clone();
    t.text = rows.join("\n");
    if t.fit > 0.0 {
        t.fit = t.fit.min(room / across);
    }
    let was = l.pos.v;
    l.kind = Kind::Text(t);
    let a = scene::content_area(l, l.rest_time() - l.start);
    let s = l.scale.v;
    Some(Box2::new(was.x + a.x0 * s.x, was.y + a.y0 * s.y, was.x + a.x1 * s.x, was.y + a.y1 * s.y))
}

/// Des éléments côte à côte ne tiennent plus en largeur : ils passent l'un sous l'autre. Et l'inverse.
fn spread_out(pieces: &mut [Piece], (ow, oh): (f32, f32), (nw, nh): (f32, f32)) {
    let (top, low) = band((nw, nh));
    let slack = -nw.min(nh) * 0.01;
    let clash = |a: &Piece, b: &Piece| a.time.0 < b.time.1 - 0.1 && b.time.0 < a.time.1 - 0.1 && meet(&a.new, &b.new, slack);
    let first = pieces.to_vec();
    let mut groups: Vec<Vec<usize>> = (0..pieces.len()).filter(|i| !pieces[*i].panel).map(|i| vec![i]).collect();
    // Ceux qui se gênent sont rangés ensemble ; s'ils en gênent alors un autre, il les rejoint.
    loop {
        let hit = |a: &[usize], b: &[usize]| a.iter().any(|i| b.iter().any(|j| clash(&pieces[*i], &pieces[*j])));
        let Some((a, b)) = (0..groups.len()).flat_map(|b| (0..b).map(move |a| (a, b))).find(|(a, b)| hit(&groups[*a], &groups[*b])) else { return };
        let more = groups.swap_remove(b);
        groups[a].extend(more);
        let mut group = groups[a].clone();
        group.iter().for_each(|i| pieces[*i] = first[*i].clone());
        // Dans l'ordre où on les lit : de haut en bas, puis de gauche à droite.
        let order = |p: &Piece| center(&p.old).1 / oh * 2.0 + center(&p.old).0 / ow;
        group.sort_by(|a, b| order(&pieces[*a]).total_cmp(&order(&pieces[*b])));
        let gap = nw.min(nh) * 0.05;
        let high = |ids: &[usize]| ids.iter().map(|i| pieces[*i].new.h()).sum::<f32>();
        let gaps = |ids: &[usize]| gap * ids.len().saturating_sub(1) as f32;
        let fit = |ids: &[usize], w: f32| {
            let wide = ids.iter().map(|i| pieces[*i].new.w()).fold(1.0, f32::max);
            ((low - top - gaps(ids)) / high(ids).max(1.0)).min(w / wide).min(1.0)
        };
        let room = nw * (1.0 - 2.0 * EDGE);
        let (pictures, texts): (Vec<usize>, Vec<usize>) = group.iter().partition(|i| pieces[**i].picture);
        let one = fit(&group, nw);
        let half = (room - gap) / 2.0;
        let two = if pictures.is_empty() || texts.is_empty() || nh > nw * 1.2 { 0.0 } else { fit(&pictures, half).min(fit(&texts, half)) };
        let wide = group.iter().map(|i| pieces[*i].new.w()).sum::<f32>();
        let row = if nh > nw * 1.2 { 0.0 } else { ((room - gaps(&group)) / wide.max(1.0)).min(1.0) };
        if row > one && row >= two {
            let mut x = (nw - wide * row - gaps(&group)) / 2.0;
            for i in &group {
                let p = &mut pieces[*i];
                let (w, h) = (p.new.w() * row, p.new.h() * row);
                p.new = sized((x + w / 2.0, center(&p.new).1.within(top + h / 2.0, low - h / 2.0)), w, h);
                p.k *= row;
                x += w + gap;
            }
            continue;
        }
        let split = two > one;
        let columns = if split { vec![(texts, two, Some(nw * EDGE)), (pictures, two, Some(nw * EDGE + half + gap))] } else { vec![(group, one, None)] };
        for (ids, k, at) in columns {
            let full = high_of(pieces, &ids) * k + gap * ids.len().saturating_sub(1) as f32;
            // La colonne reste à la hauteur où étaient ses éléments, sans sortir.
            let mid = ids.iter().map(|i| center(&pieces[*i].new).1).sum::<f32>() / ids.len().max(1) as f32;
            let mid = if at.is_some() { nh / 2.0 } else { mid };
            let mut y = (mid - full / 2.0).within(top, (low - full).max(top));
            for i in ids {
                let p = &mut pieces[i];
                let (w, h) = (p.new.w() * k, p.new.h() * k);
                let x = match at {
                    Some(x) => x + half / 2.0,
                    // Une photo seule sur sa ligne y est au milieu.
                    None if p.picture => nw / 2.0,
                    None if center(&p.new).0 < nw / 2.0 - 1.0 => p.new.x0 + w / 2.0,
                    None if center(&p.new).0 > nw / 2.0 + 1.0 => p.new.x1 - w / 2.0,
                    None => nw / 2.0,
                };
                p.new = sized((x, y + h / 2.0), w, h);
                p.k *= k;
                y += h + gap;
            }
        }
    }
}

fn high_of(pieces: &[Piece], ids: &[usize]) -> f32 {
    ids.iter().map(|i| pieces[*i].new.h()).sum()
}

// ---------------------------------------------------------------- modèles

/// Sorte d'un calque, et son nom sans retours à la ligne : ce qui le fait reconnaître d'un format à l'autre.
fn key(l: &Layer) -> (std::mem::Discriminant<Kind>, String) {
    (std::mem::discriminant(&l.kind), words(&l.name).collect::<Vec<_>>().join(" "))
}

/// Les mêmes calques dans deux versions d'un modèle dont l'une en a de plus, dans le même ordre.
fn align(mine: &[Layer], theirs: &[Layer]) -> Vec<Option<usize>> {
    let (n, m) = (mine.len(), theirs.len());
    let (a, b): (Vec<_>, Vec<_>) = (mine.iter().map(key).collect(), theirs.iter().map(key).collect());
    let like = |i: usize, j: usize| {
        let (x, y) = (&mine[i], &theirs[j]);
        let looks = [x.fill == y.fill, x.stroke.is_some() == y.stroke.is_some(), x.enter == y.enter, (x.start, x.end) == (y.start, y.end)];
        if a[i] == b[j] { 4 + looks.iter().filter(|s| **s).count() } else { 0 }
    };
    let mut best = vec![vec![0; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let k = like(i, j);
            best[i][j] = best[i + 1][j].max(best[i][j + 1]).max(if k > 0 { k + best[i + 1][j + 1] } else { 0 });
        }
    }
    let (mut j, mut out) = (0, vec![None; n]);
    for i in 0..n {
        while j < m && best[i][j] == best[i][j + 1] {
            j += 1;
        }
        if j < m && best[i][j] != best[i + 1][j] {
            out[i] = Some(j);
            j += 1;
        }
    }
    out
}

/// Donne à ces calques les places qu'ont leurs pareils dans le même modèle, dessiné pour un autre format.
fn learn(mine: &mut [Layer], home: Size, theirs: &[Option<&Layer>], size: Size) {
    for (l, mate) in mine.iter_mut().zip(theirs) {
        let now = Place::of(l);
        let Some(o) = *mate else {
            // Ce format se passe de lui : il n'y est pas montré.
            if !l.is_whole() {
                let mut f = l.forms.take().map_or(Forms { home, list: vec![Entry { size: home, how: How::Made, place: now.clone() }] }, |f| *f);
                f.put(size, How::Made, Place { scale: vec2(0.0, 0.0).into(), ..now });
                l.forms = Some(Box::new(f));
            }
            continue;
        };
        let mut f = l.forms.take().map_or(Forms { home, list: vec![Entry { size: home, how: How::Made, place: now }] }, |f| *f);
        f.put(size, How::Made, Place::of(o));
        l.forms = Some(Box::new(f));
        if let (Kind::Block(a), Kind::Block(b)) = (&mut l.kind, &o.kind)
            && a.list.is_none()
        {
            let mates: Vec<Option<&Layer>> = pair(&a.layers, &b.layers).into_iter().map(|j| Some(&b.layers[j?])).collect();
            learn(&mut a.layers, home, &mates, size);
        }
    }
}

/// Le pareil de chaque calque dans l'autre version : son rang.
fn pair(mine: &[Layer], theirs: &[Layer]) -> Vec<Option<usize>> {
    let kinds = |v: &[Layer]| v.iter().map(|l| key(l).0).collect::<Vec<_>>();
    if kinds(mine) == kinds(theirs) {
        (0..mine.len()).map(Some).collect()
    } else {
        align(mine, theirs)
    }
}

impl templates::Template {
    /// Le modèle dans ce format, sans scènes. Il connaît sa mise en page dans les deux autres.
    pub fn make(&self, a: Aspect) -> Project {
        let raw = (self.build)(a);
        let mut p = raw.clone().unrolled();
        let home = (p.width, p.height);
        for (o, _) in Aspect::ALL.into_iter().filter(|o| o.0 != a) {
            let other = (self.build)(o);
            let q = other.clone().unrolled();
            let size = (q.width, q.height);
            // Écran par écran, ses calques vont par paires ; ceux qui remplacent les scènes, dans l'ordre du temps.
            let mut pairs: HashMap<u64, u64> = HashMap::new();
            for (s, t) in raw.scenes.iter().zip(&other.scenes) {
                let ids = pair(&s.layers, &t.layers).into_iter().zip(&s.layers);
                pairs.extend(ids.filter_map(|(j, l)| Some((l.id, t.layers[j?].id))));
            }
            let own: Vec<u64> = raw.scenes.iter().flat_map(|s| &s.layers).map(|l| l.id).collect();
            let theirs = q.scenes[0].layers.iter();
            let rest: Vec<&Layer> = theirs.clone().filter(|l| l.is_whole()).collect();
            let mates: Vec<Option<&Layer>> = p.scenes[0].layers.iter().map(|l| {
                if own.contains(&l.id) {
                    let id = pairs.get(&l.id)?;
                    theirs.clone().find(|o| o.id == *id)
                } else {
                    rest.iter().find(|o| key(o) == key(l) && (o.start - l.start).abs() < 0.02).copied()
                }
            }).collect();
            learn(&mut p.scenes[0].layers, home, &mates, size);
            for (s, t) in p.series.iter_mut().zip(&q.series) {
                s.learn(t, size);
            }
        }
        p
    }
}

/// Un calque d'un modèle : de quoi le reconnaître dans un ancien projet.
type Known = HashMap<String, Vec<(usize, usize)>>;

fn mark(l: &Layer) -> String {
    let mut p = Place::of(l);
    p.pos.keys.iter_mut().for_each(|k| k.t = 0.0);
    p.scale.keys.iter_mut().for_each(|k| k.t = 0.0);
    p.rot.keys.iter_mut().for_each(|k| k.t = 0.0);
    match &mut p.gauge {
        Gauge::Text { text, .. } => text.clear(),
        Gauge::Shape { size, .. } | Gauge::Image { size, .. } => size.keys.iter_mut().for_each(|k| k.t = 0.0),
        Gauge::Camera { path, .. } => path.keys.iter_mut().for_each(|k| k.t = 0.0),
        Gauge::Block { area, .. } => *area = [0.0; 4],
        _ => {}
    }
    serde_json::to_string(&p).unwrap_or_default()
}

/// Les modèles de ce format, et leurs calques d'après leur place.
fn models(a: Aspect) -> &'static (Vec<Project>, Known) {
    static ALL: [OnceLock<(Vec<Project>, Known)>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    ALL[a as usize].get_or_init(|| {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let made = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().min(8)) {
                sc.spawn(|| {
                    while let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                        && let Some(t) = templates::ALL.get(i)
                    {
                        let mut p = t.make(a);
                        // Ses photos ne servent pas ici.
                        (p.assets, p.audios, p.sounds) = Default::default();
                        made.lock().unwrap().push((i, p));
                    }
                });
            }
        });
        let mut made = made.into_inner().unwrap();
        made.sort_by_key(|m| m.0);
        let all: Vec<Project> = made.into_iter().map(|m| m.1).collect();
        let mut known = Known::new();
        for (i, p) in all.iter().enumerate() {
            for (j, l) in p.scenes[0].layers.iter().enumerate().filter(|(_, l)| l.forms.is_some()) {
                known.entry(mark(l)).or_default().push((i, j));
            }
        }
        (all, known)
    })
}

impl Project {
    /// Reconnaît les modèles posés avant qu'ils ne retiennent leurs formats : à la place où ils ont été faits, un
    /// calque du modèle est exactement là où il l'a mis.
    fn know_models(&mut self) {
        let size = (self.width, self.height);
        let Some((a, _)) = Aspect::ALL.into_iter().find(|a| a.0.size() == size) else { return };
        let plain = |l: &Layer| l.forms.is_none() && !matches!(l.kind, Kind::Ground | Kind::Pass(_) | Kind::Adjust(_));
        if self.scenes.iter().flat_map(|s| &s.layers).filter(|l| plain(l)).count() < 2 {
            return;
        }
        let (all, known) = models(a);
        for s in &mut self.scenes {
            let mut found: Vec<(usize, Vec<(usize, usize)>)> = s.layers.iter().enumerate().filter(|(_, l)| plain(l)).filter_map(|(i, l)| Some((i, known.get(&mark(l))?.clone()))).collect();
            loop {
                let mut hits: BTreeMap<usize, std::collections::BTreeSet<usize>> = BTreeMap::new();
                // Un calque que beaucoup de modèles partagent, une ombre, en dit peu sur le sien.
                let mut rare: BTreeMap<usize, f32> = BTreeMap::new();
                for (_, at) in &found {
                    let mut of: Vec<usize> = at.iter().map(|a| a.0).collect();
                    of.dedup();
                    of.iter().for_each(|m| *rare.entry(*m).or_default() += 1.0 / of.len() as f32);
                    at.iter().for_each(|(m, j)| _ = hits.entry(*m).or_default().insert(*j));
                }
                let part = |m: usize, n: usize| n as f32 / all[m].scenes[0].layers.len().max(1) as f32;
                let Some((m, n)) = hits.iter().map(|(m, v)| (*m, v.len())).max_by(|a, b| rare[&a.0].total_cmp(&rare[&b.0]).then(part(a.0, a.1).total_cmp(&part(b.0, b.1)))) else { break };
                if n < 3 && part(m, n) < 0.5 {
                    break;
                }
                let mut used = std::collections::BTreeSet::new();
                found.retain(|(i, at)| {
                    let Some((_, j)) = at.iter().find(|(k, j)| *k == m && !used.contains(j)) else { return true };
                    used.insert(*j);
                    let model = &all[m].scenes[0].layers[*j];
                    let l = &mut s.layers[*i];
                    l.forms.clone_from(&model.forms);
                    if let (Kind::Block(a), Kind::Block(b)) = (&mut l.kind, &model.kind)
                        && a.layers.len() == b.layers.len()
                    {
                        a.layers.iter_mut().zip(&b.layers).for_each(|(a, b)| a.forms.clone_from(&b.forms));
                    }
                    // Ses textes ont pu changer depuis : ce sont ceux-là qu'on garde.
                    false
                });
            }
        }
        for s in self.series.iter_mut().filter(|s| s.is_plain()) {
            if let Some(t) = all.iter().flat_map(|p| &p.series).find(|t| t.name == s.name) {
                s.recall(t);
            }
        }
    }

    /// Passe à un autre format et refait la mise en page. Ce qu'on y avait réglé revient ; le format d'où l'on vient
    /// garde la sienne.
    pub fn turn(&mut self, w: u32, h: u32) {
        let (from, to) = ((self.width, self.height), (w, h));
        if from == to {
            return;
        }
        self.know_models();
        self.parts_mut().for_each(|s| turn_layers(&mut s.layers, from, to));
        (self.width, self.height) = to;
        self.turn_series(from, to);
        if let Some(t) = &mut self.captions {
            t.turn(from, to);
            if !t.arranged {
                self.recut();
            }
        }
        self.relay_blocks(to);
    }

    /// Les listes refont leurs lignes, et les blocs dont la place vient d'être calculée sont mesurés.
    fn relay_blocks(&mut self, to: Size) {
        let mut next = self.next_id;
        let mut new: Vec<u64> = Vec::new();
        let size = (to.0 as f32, to.1 as f32);
        for s in self.parts_mut() {
            for l in &mut s.layers {
                l.each_deep(&mut |l| {
                    let (away, len) = (l.away, l.len());
                    let auto = l.forms.as_ref().is_some_and(|f| f.at(to).is_some_and(|e| e.how == How::Auto));
                    let id = l.id;
                    let Some(b) = l.block_mut() else { return };
                    if b.list.is_some() {
                        let count = b.layers.len();
                        b.relist(size, away, len, &mut || {
                            next += 1;
                            next - 1
                        });
                        if count != b.layers.len() {
                            new.push(id);
                        }
                    } else if auto {
                        new.push(id);
                    }
                });
            }
        }
        self.next_id = next;
        for id in new {
            let Some(mut b) = self.layer(id).and_then(|l| l.block()).cloned() else { continue };
            b.measure(self);
            if let Some(l) = self.part_of(id).and_then(|p| self.part_mut(p).layer_mut(id))
                && let Some(old) = l.block_mut()
            {
                old.area = b.area;
                // La place retenue est celle qu'on compare, au prochain changement de format.
                let now = Place::of(l);
                if let Some(e) = l.forms.as_mut().and_then(|f| f.list.iter_mut().find(|e| e.size == to)) {
                    e.place = now;
                }
            }
        }
    }

    /// Le même montage dans cet autre format, sans toucher à celui-ci.
    pub fn turned(&self, a: Aspect) -> Project {
        let mut p = self.clone();
        let (w, h) = a.size();
        p.turn(w, h);
        p
    }
}

/// Ce que `captions` retient d'un format.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub size: f32,
    pub rows: u8,
}

impl Frame {
    pub fn of(l: &captions::Look) -> Frame {
        Frame { x: l.x, y: l.y, width: l.width, size: l.size, rows: l.rows as u8 }
    }

    pub fn give(&self, l: &mut captions::Look) {
        (l.x, l.y, l.width, l.size, l.rows) = (self.x, self.y, self.width, self.size, self.rows as _);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Options, render};
    use crate::ShapeKind;
    use crate::{BannerProps, BannerStyle, Color, Fill, Key, ShapeProps};
    use Aspect::*;

    fn model(name: &str, a: Aspect) -> Project {
        templates::ALL.iter().find(|t| t.name == name).unwrap().make(a)
    }

    fn turn(p: &mut Project, a: Aspect) {
        let (w, h) = a.size();
        p.turn(w, h);
    }

    /// Où est ce calque dans l'image.
    fn seen(p: &Project, id: u64) -> Box2 {
        let l = p.layer(id).unwrap();
        let t = l.rest_time() - l.start;
        scene::content_area(l, t).mapped(&scene::layer_proj(p, l, t))
    }

    fn same(a: &Project, b: &Project, t: f64) -> bool {
        let shot = |p: &Project| render(p, t, &Options::fit(p, 160)).data().to_vec();
        shot(a).iter().zip(shot(b)).all(|(x, y)| x.abs_diff(y) <= 1)
    }

    fn add(p: &mut Project, kind: Kind, x: f32, y: f32) -> u64 {
        let id = p.new_id();
        let mut l = Layer::new(id, "le mien", kind, 0.0, 5.0);
        l.pos = vec2(x, y).into();
        l.fill = Fill::solid(Color::WHITE);
        p.scenes[0].layers.push(l);
        p.scenes[0].duration = p.scenes[0].duration.max(5.0);
        id
    }

    fn say(p: &mut Project, id: u64, s: &str) {
        let Kind::Text(t) = &mut p.scenes[0].layer_mut(id).unwrap().kind else { panic!() };
        t.text = s.into();
    }

    fn text(s: &str, size: f32, align: crate::Align) -> Kind {
        Kind::Text(TextProps { align, ..TextProps::new(s, "Montserrat", 800, size) })
    }

    /// Une fiche de nom en bas à gauche, comme on la pose.
    fn lower(p: &mut Project, style: BannerStyle) -> u64 {
        let b = BannerProps::fresh(style, 1920.0, 1080.0);
        let id = add(p, Kind::Banner(b), 0.0, 0.0);
        let r = seen(p, id);
        p.scenes[0].layer_mut(id).unwrap().pos = vec2(96.0 - r.x0, 1000.0 - r.y1).into();
        id
    }

    #[test]
    fn a_model_takes_its_own_drawing_in_every_shape_and_comes_back() {
        for name in ["Conférence", "Citation", "Inscriptions"] {
            for (from, to) in [(Wide, Tall), (Tall, Wide), (Wide, Square)] {
                let start = model(name, from);
                let mut p = start.clone();
                turn(&mut p, to);
                assert!(same(&p, &model(name, to), 3.5), "{name} {from:?} {to:?}");
                turn(&mut p, from);
                assert!(same(&p, &start, 3.5), "{name} revient de {to:?}");
            }
        }
    }

    #[test]
    fn a_model_laid_before_this_is_recognised() {
        let old = templates::ALL.iter().find(|t| t.name == "Conférence").unwrap();
        let mut p = (old.build)(Wide).unrolled();
        assert!(p.layers().all(|l| l.forms.is_none()));
        turn(&mut p, Tall);
        assert!(same(&p, &model("Conférence", Tall), 3.5));
    }

    #[test]
    fn my_words_follow_in_every_shape_with_the_right_lines() {
        let mut p = model("Conférence", Wide);
        let id = p.layers().find(|l| l.text().is_some_and(|t| t.text.contains("Le titre"))).unwrap().id;
        say(&mut p, id, "La santé\ndes étudiants");
        turn(&mut p, Tall);
        assert_eq!(p.layer(id).unwrap().text().unwrap().text, "La santé\ndes étudiants");
        say(&mut p, id, "Bien\ndormir");
        turn(&mut p, Wide);
        assert_eq!(p.layer(id).unwrap().text().unwrap().text, "Bien\ndormir");
    }

    #[test]
    fn every_lower_third_keeps_its_corner_and_stays_readable() {
        for (style, name) in BannerStyle::ALL {
            let mut p = Project::fresh(Wide);
            let id = lower(&mut p, style);
            let was = seen(&p, id);
            turn(&mut p, Tall);
            let r = seen(&p, id);
            assert!(r.x0 >= 20.0 && r.x0 < 130.0, "{name} n'est plus à gauche : {r:?}");
            assert!(r.x1 <= 1060.0, "{name} sort de l'image : {r:?}");
            // Au-dessus des boutons de TikTok, mais dans le bas de l'image.
            assert!(r.y1 < 1920.0 * 0.83 && r.y1 > 1920.0 * 0.72, "{name} : {r:?}");
            assert!(r.h() > was.h() * 0.55, "{name} est trop petit : {r:?}");
            turn(&mut p, Wide);
            let back = seen(&p, id);
            assert!((back.x0 - was.x0).abs() < 0.01 && (back.y1 - was.y1).abs() < 0.01 && (back.h() - was.h()).abs() < 0.01);
        }
    }

    #[test]
    fn a_retouch_belongs_to_its_shape() {
        let mut p = Project::fresh(Wide);
        let id = lower(&mut p, BannerStyle::Boxes);
        let start = p.layer(id).unwrap().pos.v;
        turn(&mut p, Tall);
        p.scenes[0].layer_mut(id).unwrap().pos.v.y = 700.0;
        turn(&mut p, Wide);
        assert_eq!(p.layer(id).unwrap().pos.v, start);
        // Le bas de la version large ne ramène pas celle qu'on a réglée.
        p.scenes[0].layer_mut(id).unwrap().pos.v.x += 40.0;
        turn(&mut p, Tall);
        assert_eq!(p.layer(id).unwrap().pos.v.y, 700.0);
        turn(&mut p, Wide);
        assert_eq!(p.layer(id).unwrap().pos.v.x, start.x + 40.0);
    }

    #[test]
    fn what_was_not_retouched_follows_the_first_shape() {
        let mut p = Project::fresh(Wide);
        let id = lower(&mut p, BannerStyle::Boxes);
        turn(&mut p, Tall);
        assert!(seen(&p, id).x0 < 130.0);
        turn(&mut p, Wide);
        let r = seen(&p, id);
        p.scenes[0].layer_mut(id).unwrap().pos.v.x += 1824.0 - r.x1;
        turn(&mut p, Tall);
        assert!(seen(&p, id).x1 > 950.0, "il devait passer à droite");
    }

    #[test]
    fn a_long_title_goes_on_several_lines_above_its_date() {
        let mut p = Project::fresh(Wide);
        let title = add(&mut p, text("Une sortie à Morondava avec les étudiants", 76.0, crate::Align::Center), 960.0, 520.0);
        let date = add(&mut p, text("Décembre 2026", 40.0, crate::Align::Center), 960.0, 600.0);
        let was = seen(&p, title).h();
        turn(&mut p, Tall);
        let (a, b) = (seen(&p, title), seen(&p, date));
        assert!(p.layer(title).unwrap().text().unwrap().text.contains('\n'));
        assert!(a.x0 >= 40.0 && a.x1 <= 1040.0 && a.h() > was * 2.0, "{a:?}");
        assert!(b.y0 >= a.y1 - 4.0 && ((b.x0 + b.x1) / 2.0 - 540.0).abs() < 5.0, "{a:?} {b:?}");
        turn(&mut p, Wide);
        assert!(!p.layer(title).unwrap().text().unwrap().text.contains('\n'));
    }

    #[test]
    fn side_by_side_becomes_one_above_the_other_without_covering() {
        let mut p = Project::fresh(Wide);
        let t = add(&mut p, text("Le culte\ndu sabbat", 110.0, crate::Align::Left), 120.0, 500.0);
        let s = add(&mut p, Kind::Shape(ShapeProps::new(ShapeKind::Rect, 800.0, 600.0)), 1400.0, 540.0);
        for a in [Tall, Square] {
            let q = p.turned(a);
            let (x, y) = (seen(&q, t), seen(&q, s));
            assert!(!meet(&x, &y, 0.0), "{a:?} {x:?} {y:?}");
            for r in [x, y] {
                assert!(r.x0 >= 0.0 && r.x1 <= q.width as f32 && r.y0 >= 0.0 && r.y1 <= q.height as f32, "{a:?} {r:?}");
            }
        }
    }

    #[test]
    fn a_film_that_filled_the_image_fills_it_still() {
        let mut p = Project::fresh(Wide);
        let id = add(&mut p, Kind::Shape(ShapeProps::new(ShapeKind::Rect, 1920.0, 1080.0)), 960.0, 540.0);
        let band = add(&mut p, Kind::Shape(ShapeProps::new(ShapeKind::Rect, 1920.0, 150.0)), 960.0, 950.0);
        turn(&mut p, Tall);
        let (a, b) = (seen(&p, id), seen(&p, band));
        assert!(a.x0 <= 0.5 && a.y0 <= 0.5 && a.x1 >= 1079.5 && a.y1 >= 1919.5, "{a:?}");
        assert!(b.x0 <= 0.5 && b.x1 >= 1079.5 && b.h() > 140.0 && b.h() < 160.0, "{b:?}");
    }

    #[test]
    fn moves_keep_their_times_and_copies_their_shapes() {
        let mut p = Project::fresh(Wide);
        let id = add(&mut p, text("Bonjour", 90.0, crate::Align::Center), 300.0, 200.0);
        let k = |t, x| Key { t, v: vec2(x, 200.0), ease: crate::Ease::Linear };
        p.scenes[0].layer_mut(id).unwrap().pos.keys = vec![k(0.0, 300.0), k(2.0, 1500.0)];
        turn(&mut p, Tall);
        let keys = &p.layer(id).unwrap().pos.keys;
        assert_eq!(keys.iter().map(|k| k.t).collect::<Vec<_>>(), [0.0, 2.0]);
        // Un temps changé ici l'est partout ; la copie garde les places de chaque format.
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.pos.keys[1].t = 3.0;
        let mut copy = l.clone();
        copy.id = 900;
        p.scenes[0].layers.push(copy);
        turn(&mut p, Wide);
        for id in [id, 900] {
            let keys = &p.layer(id).unwrap().pos.keys;
            assert_eq!(keys.iter().map(|k| (k.t, k.v.x)).collect::<Vec<_>>(), [(0.0, 300.0), (3.0, 1500.0)]);
        }
    }

    #[test]
    fn the_shapes_are_kept_in_the_file() {
        let mut p = model("Citation", Wide);
        lower(&mut p, BannerStyle::Boxes);
        turn(&mut p, Tall);
        let mut q = Project::from_json(&p.to_json().unwrap()).unwrap();
        turn(&mut p, Wide);
        turn(&mut q, Wide);
        assert_eq!(p.to_json().unwrap(), q.to_json().unwrap());
        // Un projet qui n'a jamais changé de format n'écrit rien de plus.
        assert!(!Project::fresh(Wide).to_json().unwrap().contains("forms"));
    }

    #[test]
    fn many_turns_change_nothing() {
        for t in templates::ALL.iter().step_by(9) {
            let mut p = t.make(Wide);
            turn(&mut p, Tall);
            turn(&mut p, Square);
            let first = p.clone();
            for a in [Wide, Tall, Square, Tall, Wide, Square] {
                turn(&mut p, a);
            }
            let (a, b) = (p.to_json().unwrap(), first.to_json().unwrap());
            let i = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(0);
            assert!(a == b, "{} {}\n{}", t.name, &a[i.saturating_sub(300)..(i + 80).min(a.len())], &b[i.saturating_sub(300)..(i + 80).min(b.len())]);
        }
    }
}
