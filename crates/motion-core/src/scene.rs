//! Traduit un calque à un instant donné en une liste d'éléments à dessiner.

use crate::banner::{Act, BannerProps, Tone};
use crate::camera::Eye;
use crate::cloud::Lens;
use crate::detail;
use crate::follow;
use crate::geom::{Box2, M3, Proj, polygon, trim};
use crate::globe;
use crate::grade::{Grade, Shape};
use crate::grade::ready::{Place, Prep, Ready};
use crate::cut::Cut;
use crate::label::{self, LabelProps};
use crate::model::*;
use crate::paper::{self, MountStyle, TAPE};
use crate::presets::*;
use crate::relief::Lit;
use crate::steady::{self, Calm};
use crate::text::{LAYOUTS, Layout};
use crate::texture;
use crate::video::{Held, Homo, Laid, Shot, Video};
use std::sync::{Arc, LazyLock};
use tiny_skia::{LineCap, LineJoin, Path, PathBuilder, Transform};

pub type Pt = (f32, f32);

/// Distance de l'œil à l'image, par rapport à son plus grand côté.
pub(crate) const FOCAL: f32 = 1.1;

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Color),
    Linear { a: Pt, b: Pt, stops: Vec<(f32, Color)> },
    Radial { c: Pt, r: f32, stops: Vec<(f32, Color)> },
}

#[derive(Clone)]
pub enum Geom {
    Path(Arc<Path>, bool),
    /// `part` : portion montrée (gauche, haut, droite, bas). `edge` : contour qui la découpe. `relief` : sa lumière.
    Image { asset: Arc<Asset>, radius: f32, look: PhotoLook, part: [f32; 4], hold: Option<Homo>, edge: Option<Arc<Path>>, relief: Option<Lit>, grade: Option<Arc<Ready>> },
}

#[derive(Clone)]
pub struct Item {
    pub geom: Geom,
    pub paint: Paint,
    pub proj: Proj,
    /// Étendue dans le plan du calque.
    pub area: Box2,
    pub alpha: f32,
    /// Flou en pixels de sortie.
    pub blur: f32,
    /// Zone visible, en pixels de sortie.
    pub clip: Option<Vec<Pt>>,
    /// 1 = tout blanc.
    pub flash: f32,
}

impl Item {
    /// Le même élément, sur une image `k` fois plus grande.
    pub(crate) fn scaled(&self, k: f32) -> Item {
        let clip = self.clip.as_ref().map(|c| c.iter().map(|p| (p.0 * k, p.1 * k)).collect());
        Item { proj: self.proj.scaled(k), blur: self.blur * k, clip, ..self.clone() }
    }
}

/// Cadrage : passage des pixels du projet à ceux de l'image rendue, et caméra de la scène.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Pixels de sortie par pixel de projet.
    pub k: f32,
    pub w: f32,
    pub h: f32,
    pub dx: f32,
    pub dy: f32,
    pub zoom: f32,
    /// Ce que la caméra de la scène voit du calque dessiné. Rien : il est à plat, face à elle.
    pub eye: Option<Eye>,
    pub pictures: Pictures,
    /// Zone d'étalonnage à montrer : son calque, et le rang de la correction.
    pub show: Option<(u64, usize)>,
}

/// D'où viennent les images des vidéos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pictures {
    /// Du fichier d'origine.
    Exact,
    /// De la copie légère, pour un aperçu fluide.
    Light,
    /// Aucune : seule la position du calque compte.
    Skip,
}

impl View {
    pub fn new(p: &Project, k: f32) -> View {
        let (w, h) = (p.width as f32, p.height as f32);
        View { k, w, h, dx: 0.0, dy: 0.0, zoom: 1.0, eye: None, pictures: Pictures::Exact, show: None }
    }

    /// Le même cadrage, à travers la caméra de la scène.
    pub fn through(self, lens: &Lens) -> View {
        match lens.eye {
            Some(e) => View { eye: Some(e), ..self },
            None => View { zoom: self.zoom * lens.zoom, ..self },
        }
    }

    /// Pixels de sortie par point du projet, sur le calque : pour l'épaisseur des traits et la finesse des images.
    pub fn pen(&self) -> f32 {
        self.k * self.zoom * self.eye.map_or(1.0, |e| e.mag)
    }

    fn focal(&self) -> f32 {
        self.w.max(self.h) * FOCAL
    }

    fn proj(&self, m: &M3, depth: f32, pos: Vec2) -> Proj {
        if let Some(e) = &self.eye {
            let at = M3 { t: m.apply([0.0, 0.0, depth]), ..*m };
            let (x, y) = (self.w / 2.0, self.h / 2.0);
            let a = e.look(&at, pos.x - x, pos.y - y);
            return Proj::new(&a, 0.0, self.focal(), self.k * self.zoom * e.zoom, (x + self.dx) * self.k, (y + self.dy) * self.k);
        }
        let x = (pos.x - self.w / 2.0) * self.zoom + self.w / 2.0 + self.dx;
        let y = (pos.y - self.h / 2.0) * self.zoom + self.h / 2.0 + self.dy;
        Proj::new(m, depth, self.focal(), self.k * self.zoom, x * self.k, y * self.k)
    }
}

/// Étendue du contenu d'un calque dans son propre plan, à l'instant `t` du calque.
pub fn content_area(l: &Layer, t: f64) -> Box2 {
    match &l.kind {
        Kind::Text(p) if p.ticker != 0.0 => ticker_area(p),
        Kind::Text(p) => LAYOUTS.get(&p.shown(t)).area.unwrap_or(Box2::centered(1.0, 1.0)),
        Kind::Shape(s) => {
            let z = s.size.at(t);
            Box2::centered(z.x.abs().max(1.0), z.y.abs().max(1.0))
        }
        Kind::Image(i) => {
            let z = i.size.at(t);
            Box2::centered(z.x.abs().max(1.0), z.y.abs().max(1.0))
        }
        Kind::Globe(g) => Box2::centered(g.radius * 2.0, g.radius * 2.0),
        Kind::Decor(d) => Box2::centered(d.size.x, d.size.y),
        Kind::Label(p) => p.plan().area,
        Kind::Banner(p) => p.plan().area,
        Kind::Toon(p) => p.area(t as f32),
        // Un calque de transition n'a pas de place à lui : il agit sur toute l'image.
        Kind::Pass(_) | Kind::Ground | Kind::Camera(_) | Kind::Adjust(_) => Box2::centered(1.0, 1.0),
        Kind::Block(b) => Box2::new(b.area[0], b.area[1], b.area[2].max(b.area[0] + 1.0), b.area[3].max(b.area[1] + 1.0)),
    }
}

fn ticker_area(p: &TextProps) -> Box2 {
    Box2::centered(p.ticker_width.max(10.0), p.size * 1.3)
}

pub(crate) fn layer_matrix(l: &Layer, t: f64) -> M3 {
    let s = l.scale.at(t);
    M3::rotate(l.tilt_x.at(t), l.tilt_y.at(t), l.rot.at(t)).after(&M3::scale(s.x, s.y))
}

/// Vrai si le calque remplit toute l'image à l'instant `t`.
pub fn covers(p: &Project, l: &Layer, t: f64) -> bool {
    let b = content_area(l, t).mapped(&layer_proj(p, l, t));
    let (w, h) = (p.width as f32, p.height as f32);
    b.x0 <= w * 0.03 && b.y0 <= h * 0.03 && b.x1 >= w * 0.97 && b.y1 >= h * 0.97
}

/// Projection d'un calque hors animations toutes prêtes : sert à le sélectionner et le manipuler.
pub fn layer_proj(p: &Project, l: &Layer, t: f64) -> Proj {
    let l = &*follow::resolve(p, l, t);
    View::new(p, 1.0).proj(&layer_matrix(l, t), 0.0, l.pos.at(t))
}

/// Place de l'image de `size` pixels que montre un calque : dans son plan, la partie visible, et ce plan dans le
/// projet, animations comprises.
pub fn picture_place(p: &Project, l: &Layer, t: f64, size: (f32, f32)) -> (Box2, [f32; 4], Proj) {
    let l = &*follow::resolve(p, l, t);
    let Kind::Image(i) = &l.kind else { return (Box2::centered(1.0, 1.0), [0.0, 0.0, 1.0, 1.0], layer_proj(p, l, t)) };
    let (b, part) = framed(i, content_area(l, t), size.0, size.1);
    let items = build(p, l, t, View { pictures: Pictures::Skip, ..View::new(p, 1.0) });
    let shown = items.iter().find(|i| matches!(i.geom, Geom::Image { .. })).map(|i| i.proj);
    (b, part, shown.unwrap_or_else(|| layer_proj(p, l, t)))
}

/// Transformation 3D d'un élément autour de son centre.
fn fx_matrix(fx: &Fx, c: Pt) -> M3 {
    let x = c.0 * (1.0 + fx.spread) + fx.dx;
    let y = c.1 + fx.dy;
    M3::translate(x, y, 0.0)
        .after(&M3::rotate(fx.rx, fx.ry, fx.rz))
        .after(&M3::scale(fx.sx, fx.sy))
        .after(&M3::translate(-c.0, -c.1, 0.0))
}

/// Un morceau de calque animable séparément, avant animation.
struct Bit {
    path: Arc<Path>,
    even_odd: bool,
    area: Box2,
    /// Numéro du morceau pour chaque découpage : tout, ligne, mot, lettre.
    idx: [usize; 4],
    frame: Box2,
}

fn unit_slot(u: Unit) -> usize {
    match u {
        Unit::Whole => 0,
        Unit::Line => 1,
        Unit::Word => 2,
        Unit::Letter => 3,
    }
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    l: &'a Layer,
    t: f64,
    view: View,
    base: M3,
    pos: Vec2,
    area: Box2,
    counts: [usize; 4],
    step: f32,
    /// Seule bande visible, pour la copie coupée d'un texte.
    slice: Option<Box2>,
}

/// Éléments du calque `l`, `t` secondes après son début, du plus lointain au plus proche.
pub fn build(p: &Project, l: &Layer, t: f64, view: View) -> Vec<Item> {
    made(p, l, t, view, None)
}

/// Comme `build`. `board` : pour un bloc, l'image de son contenu et la place qu'elle prend dans son plan.
pub(crate) fn made(p: &Project, l: &Layer, t: f64, view: View, board: Option<&(Arc<Asset>, Box2)>) -> Vec<Item> {
    let l = &*follow::resolve(p, l, t);
    let longer = view.eye.and_then(|e| e.spill(l, t, view.w, view.h));
    let l = longer.as_ref().unwrap_or(l);
    let area = content_area(l, t);
    let mut base = layer_matrix(l, t);
    let step = match &l.kind {
        Kind::Text(p) => p.size * 0.9,
        _ => (area.w().min(area.h()) * 0.5).clamp(40.0, 320.0),
    };
    if let Some(r) = l.repeat.as_ref().filter(|r| !r.preset.by_letter()) {
        let fx = loop_fx(r, t as f32, 0, 1, step);
        base = base.after(&fx_matrix(&fx, area.center()));
    }
    let mut c = Ctx { l, t, view, base, pos: l.pos.at(t), area, counts: [1; 4], step, slice: None };
    let mut out = Vec::new();
    match &l.kind {
        Kind::Text(tp) => {
            let turning = tp.next.as_ref().filter(|n| tp.ticker == 0.0 && (1e-3..=0.999).contains(&n.progress(t)));
            if let Some(n) = turning {
                turned(&c, tp, n, &mut out);
                return out;
            }
            let tp = &*tp.shown(t);
            let lay = LAYOUTS.get(tp);
            let bits = if tp.ticker != 0.0 { ticker_bits(tp, &lay, t) } else { text_bits(l, &lay, t) };
            c.counts = [1, lay.frames.len().max(1), lay.words.len().max(1), lay.letters.len().max(1)];
            if tp.ticker == 0.0 {
                marker(&c, &lay, &mut out);
            }
            if let Some(e) = tp.echo.as_ref().filter(|_| tp.ticker == 0.0) {
                echoes(&c, &lay, e, &mut out);
            }
            for b in &bits {
                vector(&c, b, tp.ticker != 0.0, &mut out);
            }
            if tp.caret && tp.ticker == 0.0 {
                caret(&c, &lay, &mut out);
            }
        }
        Kind::Shape(s) => {
            let part = if s.shape.is_detail() { fx_at(&c, &[0; 4], area, area).draw } else { 1.0 };
            if let Some(path) = shape_path(s, t, part) {
                let full_ring = s.shape == ShapeKind::Ring;
                let b = Bit { path, even_odd: full_ring, area, idx: [0; 4], frame: area };
                vector(&c, &b, false, &mut out);
            }
        }
        Kind::Image(i) => {
            let fx = fx_at(&c, &[0; 4], area, area);
            // Pixels affichés par pixel d'une source de cette taille.
            let (window, _) = framed(i, area, 1.0, 1.0);
            let scale = |w: u32, h: u32| {
                let s = l.scale.at(t);
                let (_, p) = framed(i, area, w as f32, h as f32);
                let (pw, ph) = ((p[2] - p[0]) * w as f32, (p[3] - p[1]) * h as f32);
                let (x, y) = (window.w() * s.x * fx.sx / pw, window.h() * s.y * fx.sy / ph);
                view.pen() * x.abs().max(y.abs())
            };
            let mut hold = None;
            let asset = match &i.video {
                None => p.assets.get(&i.asset).map(|a| if i.light && i.wipe.is_none() { a.bright().unwrap_or(a) } else { a }).map(|a| match view.pictures {
                    Pictures::Skip => a.clone(),
                    _ => a.shown(&i.cut, i.wipe.as_ref(), scale(a.image.width(), a.image.height())),
                }),
                Some(take) => p.videos.get(&i.asset).map(|v| {
                    // Stabilisée, l'image est un peu agrandie.
                    let calm = steady::plan(p, l);
                    let k = calm.as_ref().map_or(1.0, |c| c.zoom as f32);
                    let (a, h) = moment(v, take.shot(t, v.duration), scale(v.width, v.height) * k, view.pictures, i, calm.as_deref());
                    hold = h;
                    a
                }),
            };
            if let Some(asset) = asset {
                let put = |g: Geom, color: Color, ink: Box2, out: &mut Vec<Item>| push(&c, g, Paint::Solid(color), ink, area, area, &fx, 0.0, out);
                let path = |p: Path| (Box2::of_path(&p), Geom::Path(Arc::new(p), false));
                let m = i.mount.as_ref();
                if let Some((ink, g)) = m.and_then(|m| m.sheet(area)).map(path) {
                    put(g, m.unwrap().color, ink, &mut out);
                }
                let (_, part) = framed(i, area, asset.image.width() as f32, asset.image.height() as f32);
                // Peinte au pinceau, une photo se dévoile à mesure que le pinceau passe.
                let painted = m.is_some_and(|m| m.style == MountStyle::Brush);
                let edge = m.and_then(|m| m.edge(area, if painted { fx.draw } else { 1.0 })).map(Arc::new);
                if painted && edge.is_none() {
                    return out;
                }
                let radius = if window == area { i.radius } else { 0.0 };
                // Dessinée : ses traits d'abord, au crayon, puis l'image elle-même.
                let sketch = (fx.draw < 1.0 && !painted && i.video.is_none()).then(|| asset.clone());
                let there = if sketch.is_some() { ((fx.draw - 0.72) / 0.28).max(0.0) } else { 1.0 };
                let (sx, sy) = (window.w() / (part[2] - part[0]), window.h() / (part[3] - part[1]));
                // Du carré de l'image entière vers sa place dans le calque.
                let at = Transform::from_translate(-part[0], -part[1]).post_scale(sx, sy).post_translate(window.x0, window.y0);
                if let Some(e) = l.extrude.as_ref().filter(|e| e.depth > 0.0 && sketch.is_none()) {
                    let whole = part == [0.0, 0.0, 1.0, 1.0] && edge.is_none() && radius == 0.0;
                    let side = match &edge {
                        Some(e) => Some((**e).clone()),
                        None if whole => asset.silhouette().and_then(|p| p.clone().transform(at)),
                        None => rounded(&window.corners(), radius),
                    };
                    // Dans la pénombre, la tranche ne brille pas non plus.
                    let shade = 1.0 - 0.7 * i.relief.as_ref().map_or(0.0, |r| r.dim.clamp(0.0, 1.0));
                    let e = &Extrude { color: e.color.shade(shade), ..e.clone() };
                    if let Some(g) = side.map(|p| Geom::Path(Arc::new(p), whole)) {
                        thickness(&c, e, &g, window, area, &fx, &mut out);
                    }
                }
                if there > 0.0 {
                    let relief = i.relief.as_ref().map(|r| r.at(t, &c.base));
                    let place = Place { full: Box2::new(at.tx, at.ty, sx + at.tx, sy + at.ty) };
                    let grade = i.grade.as_ref().filter(|_| view.pictures != Pictures::Skip).and_then(|g| graded(p, l, i, g, t, view, place, part, scale)).map(Arc::new);
                    let mut look = i.look.clone();
                    if view.pictures == Pictures::Light {
                        // Pendant la lecture, l'image passe trop vite pour qu'on le voie. À la pause, il revient.
                        look.fine = 0.0;
                    }
                    let g = Geom::Image { asset, radius, look, part, hold, edge, relief, grade };
                    let lit = i.flash.filter(|f| view.pictures != Pictures::Skip && f.lit(t as f32)).and_then(|f| Some((f, bright(p, i, &f, &g, t, view, scale)?)));
                    put(g, Color::WHITE.alpha((255.0 * there).round() as u8), window, &mut out);
                    if let Some((f, g)) = lit {
                        let levels = f.levels(t as f32);
                        let n = if f.slices { Flash::SLICES } else { 1 };
                        let wide = window.w() / n as f32;
                        for (k, level) in levels.into_iter().take(n).enumerate().filter(|l| l.1 > 0.004) {
                            let x = window.x0 + wide * k as f32;
                            let c = Ctx { slice: f.slices.then(|| Box2 { x0: x, x1: x + wide, ..window }), ..c };
                            let fx = Fx { flash: 1.0, alpha: fx.alpha * there * level, ..fx };
                            push(&c, g.clone(), Paint::Solid(Color::WHITE), window, area, area, &fx, 0.0, &mut out);
                        }
                    }
                }
                if let Some(a) = sketch {
                    let own = l.stroke.as_ref().filter(|s| s.width > 0.0);
                    let width = own.map_or((sx.max(sy) * 0.0035).max(1.0), |s| s.width);
                    let c = Ctx { slice: (part != [0.0, 0.0, 1.0, 1.0]).then_some(window), ..c };
                    let fx = Fx { alpha: fx.alpha * (1.0 - there).min(1.0), ..fx };
                    for (color, path) in a.outline().drawn((fx.draw / 0.78).min(1.0), at) {
                        let pen = own.map_or(color, |s| s.color);
                        if let Some(line) = pencil(&path, width, view.pen()) {
                            let ink = Box2::of_path(&line);
                            push(&c, Geom::Path(Arc::new(line), false), Paint::Solid(pen), ink, area, area, &fx, 0.0, &mut out);
                        }
                    }
                    return out;
                }
                if let Some((ink, g)) = m.and_then(|m| m.strip(area)).map(path) {
                    put(g, TAPE, ink, &mut out);
                }
            }
        }
        Kind::Globe(g) => globe_items(&c, g, &mut out),
        Kind::Decor(d) => decor_items(&c, d, &mut out),
        Kind::Label(p) => label_items(&c, p, &mut out),
        Kind::Pass(_) | Kind::Ground | Kind::Camera(_) | Kind::Adjust(_) => {}
        Kind::Block(_) => {
            if let Some((asset, ink)) = board {
                let fx = fx_at(&c, &[0; 4], area, area);
                let whole = [0.0, 0.0, 1.0, 1.0];
                let g = Geom::Image { asset: asset.clone(), radius: 0.0, look: PhotoLook::default(), part: whole, hold: None, edge: None, relief: None, grade: None };
                push(&c, g, Paint::Solid(Color::WHITE), *ink, area, area, &fx, 0.0, &mut out);
            }
        }
        Kind::Banner(b) => banner_items(&c, b, b.logo.and_then(|id| p.assets.get(&id)), &mut out),
        Kind::Toon(p_) => {
            let fx = fx_at(&c, &[0; 4], area, area);
            dabs(&c, crate::toon::figure(p_, l.fill.c1.at(t), t as f32, voice(p, l, p_.voice, t)), &fx, &mut out);
        }
    }
    out
}

/// La même image, où il ne reste que ce qui s'illumine. Rien tant que le sujet n'est pas reconnu.
fn bright(p: &Project, i: &ImageProps, f: &Flash, g: &Geom, t: f64, view: View, scale: impl Fn(u32, u32) -> f32) -> Option<Geom> {
    let Geom::Image { asset, radius, part, hold, edge, .. } = g else { return None };
    let asset = match f.cut().filter(|_| i.cut.is_none()) {
        None => asset.clone(),
        Some(cut) => {
            let a = match &i.video {
                None => p.assets.get(&i.asset)?.clone(),
                Some(take) => {
                    let v = p.videos.get(&i.asset)?;
                    let shot = take.shot(t, v.duration);
                    // L'image elle-même est déjà à l'écran : sa silhouette n'a pas besoin de tous les détails.
                    let k = scale(v.width, v.height) * 0.5;
                    let a = match view.pictures {
                        Pictures::Exact => v.picture_cut(shot, k, &cut, None)?,
                        _ => v.held_sketch(shot, k, &cut, None, None, None)?.0,
                    };
                    if cut.mode == crate::CutMode::Auto && !v.people_seen(shot) {
                        return None;
                    }
                    a
                }
            };
            if i.video.is_some() {
                a
            } else {
                let cut = a.shown(&cut, None, scale(a.image.width(), a.image.height()));
                if f.on == FlashOn::Subject && a.mask_ready().is_none() {
                    return None;
                }
                cut
            }
        }
    };
    Some(Geom::Image { asset, radius: *radius, look: PhotoLook::default(), part: *part, hold: *hold, edge: edge.clone(), relief: None, grade: None })
}

/// L'objet que suit une forme, à cet instant.
fn tied(p: &Project, l: &Layer, t: f64, s: &Shape) -> Option<Held> {
    let still = |m: &crate::video::Mark| Held { x: m.x, y: m.y, scale: 1.0, seen: 1.0, sure: true };
    let film = match &l.kind {
        Kind::Image(i) => i.video.as_ref().and_then(|k| Some((k, p.videos.get(&i.asset)?))),
        _ => None,
    };
    let Some((k, v)) = film else { return s.marks.first().map(still) };
    let shot = k.shot(t, v.duration);
    let near = s.marks.iter().min_by(|a, b| (a.at - shot.t).abs().total_cmp(&(b.at - shot.t).abs()))?;
    Some(v.held(&s.marks, shot, steady::plan(p, l).as_deref()).unwrap_or(still(near)))
}

/// Où l'image entière d'un calque se pose dans son plan. Pour un étalonnage de tout : l'image de la vidéo.
pub fn picture_box(p: &Project, l: &Layer, t: f64) -> Option<Box2> {
    match &l.kind {
        Kind::Adjust(_) => Some(Box2::new(0.0, 0.0, p.width as f32, p.height as f32)),
        Kind::Image(i) => {
            let (w, h) = match &i.video {
                Some(_) => p.videos.get(&i.asset).map(|v| (v.width, v.height))?,
                None => p.assets.get(&i.asset).map(|a| (a.image.width(), a.image.height()))?,
            };
            let (b, part) = framed(i, content_area(l, t), w as f32, h as f32);
            let (sx, sy) = (b.w() / (part[2] - part[0]), b.h() / (part[3] - part[1]));
            let (x, y) = (b.x0 - part[0] * sx, b.y0 - part[1] * sy);
            Some(Box2::new(x, y, x + sx, y + sy))
        }
        _ => None,
    }
}

/// Milieu d'une forme dans l'image, de 0 à 1, et son grossissement : elle a pu suivre un objet.
pub fn shape_center(p: &Project, l: &Layer, t: f64, s: &Shape) -> (Pt, f32) {
    let held = (!s.marks.is_empty()).then(|| tied(p, l, t, s)).flatten();
    held.map_or(((s.at.x, s.at.y), 1.0), |h| ((h.x + s.at.x, h.y + s.at.y), h.scale))
}

/// Rang de l'image, pour que le grain change à chaque fois.
fn beat(p: &Project, t: f64) -> u32 {
    (t * p.fps as f64 + 0.01).max(0.0) as u32
}

/// L'étalonnage d'une photo ou d'une vidéo à cet instant, ses zones posées là où elles sont.
#[allow(clippy::too_many_arguments)]
fn graded(p: &Project, l: &Layer, i: &ImageProps, g: &Grade, t: f64, view: View, place: Place, part: [f32; 4], scale: impl Fn(u32, u32) -> f32) -> Option<Ready> {
    let film = i.video.as_ref().and_then(|k| Some((k, p.videos.get(&i.asset)?)));
    let calm = steady::plan(p, l);
    let held = |s: &Shape| tied(p, l, t, s);
    let who = |cut: &Cut| match film {
        Some((k, v)) => {
            let zoom = calm.as_ref().map_or(1.0, |c| c.zoom as f32);
            // Une zone n'a pas besoin de tous les détails de l'image.
            let scale = scale(v.width, v.height) * zoom * 0.5;
            let shot = k.shot(t, v.duration);
            let found = match view.pictures {
                Pictures::Exact => v.held_picture(shot, scale, cut, i.neat, None, calm.as_deref()),
                _ => v.held_sketch(shot, scale, cut, i.neat, None, calm.as_deref()),
            };
            found.map(|(a, h)| (a, part, h))
        }
        None => p.assets.get(&i.asset).map(|a| (a.shown(cut, None, scale(a.image.width(), a.image.height())), part, None)),
    };
    let show = view.show.filter(|s| s.0 == l.id).map(|s| s.1);
    g.ready(&Prep { cubes: &p.luts, place, seed: beat(p, l.start + t), held: &held, who: &who, show })
}

/// L'étalonnage de toute l'image, à l'instant `t` du projet.
pub(crate) fn overall(p: &Project, g: &Grade, t: f64, show: Option<usize>) -> Option<Ready> {
    let place = Place { full: Box2::new(0.0, 0.0, p.width as f32, p.height as f32) };
    let still = |s: &Shape| s.marks.first().map(|m| Held { x: m.x, y: m.y, scale: 1.0, seen: 1.0, sure: true });
    g.ready(&Prep { cubes: &p.luts, place, seed: beat(p, t), held: &still, who: &|_| None, show })
}

/// Le plan de toute l'image, et ce qu'on en voit.
pub(crate) fn overall_place(view: View) -> (Proj, Box2) {
    let k = view.k;
    (Proj([k, 0.0, view.dx * k, 0.0, k, view.dy * k, 0.0, 0.0, 1.0]), Box2::new(0.0, 0.0, view.w, view.h))
}

/// Étendue d'un calque à l'écran, en pixels de sortie.
pub fn place(p: &Project, l: &Layer, t: f64, view: View) -> Box2 {
    let l = &*follow::resolve(p, l, t);
    content_area(l, t).mapped(&view.proj(&layer_matrix(l, t), 0.0, l.pos.at(t)))
}

/// Place d'une image de `w` × `h` dans son calque, et la partie qu'on en montre.
pub(crate) fn framed(i: &ImageProps, area: Box2, w: f32, h: f32) -> (Box2, [f32; 4]) {
    let b = i.mount.as_ref().map_or(area, |m| m.window(area));
    let part = i.mount.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |m| m.part(b, w.max(1.0), h.max(1.0)));
    (b, i.view.unwrap_or(part))
}

/// Point d'une image de taille `size`, entre 0 et 1, montré à l'endroit `p` du plan de son calque.
pub fn picture_at(l: &Layer, t: f64, size: (f32, f32), p: Pt) -> Option<Pt> {
    let Kind::Image(i) = &l.kind else { return None };
    let (b, part) = framed(i, content_area(l, t), size.0, size.1);
    let at = |v: f32, a: f32, b: f32, lo: f32, hi: f32| lo + (hi - lo) * (v - a) / (b - a);
    let found = (at(p.0, b.x0, b.x1, part[0], part[2]), at(p.1, b.y0, b.y1, part[1], part[3]));
    b.contains(p.0, p.1).then_some(found)
}

/// Image d'une vidéo, ou un motif gris quand son fichier manque.
fn moment(v: &Video, shot: Shot, scale: f32, pictures: Pictures, i: &ImageProps, calm: Option<&Calm>) -> Laid {
    static GRAY: LazyLock<Arc<Asset>> = LazyLock::new(|| {
        let mut pm = tiny_skia::Pixmap::new(320, 180).unwrap();
        for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let v = if (i % 320 + i / 320) / 20 % 2 == 0 { 66 } else { 78 };
            c.copy_from_slice(&[v, v, v + 6, 255]);
        }
        Arc::new(Asset::plain(pm))
    });
    let found = match pictures {
        Pictures::Exact => v.held_picture(shot, scale, &i.cut, i.neat, i.wipe.as_ref(), calm),
        Pictures::Light => v.held_sketch(shot, scale, &i.cut, i.neat, i.wipe.as_ref(), calm),
        Pictures::Skip => None,
    };
    found.unwrap_or_else(|| (GRAY.clone(), None))
}

/// Découpage le plus fin demandé par les animations en cours.
fn active_unit(l: &Layer, t: f64) -> Unit {
    let mut u = Unit::Whole;
    let mut want = |v: Unit| {
        if unit_slot(v) > unit_slot(u) {
            u = v;
        }
    };
    if l.entrance().is_some_and(|(_, end)| t < end as f64) {
        want(if l.speech().is_some() { Unit::Word } else { l.enter.map_or(Unit::Whole, |m| m.unit) });
    }
    if let Some(m) = &l.exit {
        if t > l.len() - m.dur as f64 {
            want(m.unit);
        }
    }
    if l.repeat.as_ref().is_some_and(|r| r.preset.by_letter()) {
        want(Unit::Letter);
    }
    u
}

/// Traits de surligneur, un par ligne, qui se suivent.
fn marker(c: &Ctx, lay: &Layout, out: &mut Vec<Item>) {
    let Some(m) = &c.l.marker else { return };
    let whole: f32 = lay.lines.iter().map(|l| l.area.w()).sum();
    let p = crate::Ease::Smooth.apply(((c.t as f32 - m.delay) / m.dur.max(0.01)).clamp(0.0, 1.0));
    let mut done = p * whole;
    for l in &lay.lines {
        let (a, w) = (l.area, l.area.w());
        let (cap, part) = (a.h(), (done / w.max(1.0)).min(1.0));
        done -= w;
        if part <= 0.0 {
            break;
        }
        let b = Box2::new(a.x0 - cap * 0.2, a.y0 - cap * 0.18, a.x1 + cap * 0.2, a.y1 + cap * 0.24);
        let first = |v: &[crate::text::Piece]| v.iter().position(|p| p.line == l.line).unwrap_or(0);
        let fx = fx_at(c, &[0, l.line, first(&lay.words), first(&lay.letters)], b, b);
        if let Some(path) = paper::mark(b, part, 3 + l.line as u32) {
            push(c, Geom::Path(Arc::new(path), false), Paint::Solid(m.color), b, b, b, &fx, 0.0, out);
        }
    }
}

/// Curseur derrière la dernière lettre écrite ; il clignote dès qu'on n'écrit plus.
fn caret(c: &Ctx, lay: &Layout, out: &mut Vec<Item>) {
    let typing = c.l.enter.as_ref().filter(|m| m.preset == Preset::Typewriter && c.l.speech().is_none());
    let n = lay.letters.len();
    let t = c.t as f32;
    let shown = typing.map_or(n, |m| (0..n).filter(|i| m.progress(t - m.delay, *i, n) > 0.0).count());
    let still = t - typing.map_or(0.0, |m| m.delay);
    let busy = shown > 0 && shown < n;
    if !busy && still.rem_euclid(1.0) > 0.55 {
        return;
    }
    let Some(l) = lay.letters.get(shown.max(1) - 1) else { return };
    let (a, cap) = (l.area, l.area.h());
    let x = if shown == 0 { a.x0 } else { a.x1 + cap * 0.1 };
    let b = Box2::new(x, a.y0 - cap * 0.16, x + cap * 0.1, a.y1 + cap * 0.16);
    // Le curseur est là avant les lettres : il ne suit pas leur entrée.
    let bare = Layer { enter: c.l.enter.filter(|m| m.preset != Preset::Typewriter), ..c.l.clone() };
    let c = Ctx { l: &bare, ..*c };
    let fx = fx_at(&c, &[0, l.line, 0, shown.max(1) - 1], b, b);
    if let (Some(path), Some(paint)) = (polygon(&b.corners()), fill_paint(&bare.fill, c.t, c.area, false)) {
        push(&c, Geom::Path(Arc::new(path), false), paint, b, b, b, &fx, 0.0, out);
    }
}

/// Copies coupées d'un texte, de la plus haute à la plus proche. Elles arrivent après lui, l'une après l'autre.
fn echoes(c: &Ctx, lay: &Layout, e: &Echo, out: &mut Vec<Item>) {
    // L'encre elle-même : la boîte du texte garde de la place pour les accents.
    let a = lay.whole.iter().fold(Box2::EMPTY, |a, p| a.union(&Box2::of_path(&p.path)));
    if a.is_empty() {
        return;
    }
    for (i, (up, tall)) in e.rows(a.h()).into_iter().enumerate().rev() {
        let late = 0.09 * (i + 1) as f64;
        let t = if c.t < c.l.len() / 2.0 { c.t - late } else { c.t };
        let top = a.y0 - up;
        let c = Ctx { t, slice: Some(Box2::new(a.x0 - a.h(), top - 1.0, a.x1 + a.h(), top + tall)), ..*c };
        let moved = |b: Box2| Box2::new(b.x0, b.y0 - up, b.x1, b.y1 - up);
        for b in text_bits(c.l, lay, t) {
            let Some(path) = (*b.path).clone().transform(Transform::from_translate(0.0, -up)) else { continue };
            vector(&c, &Bit { path: Arc::new(path), area: moved(b.area), frame: moved(b.frame), ..b }, false, out);
        }
    }
}

fn text_bits(l: &Layer, lay: &Layout, t: f64) -> Vec<Bit> {
    let u = active_unit(l, t);
    let area = lay.area.unwrap_or(Box2::centered(1.0, 1.0));
    lay.pieces(u)
        .iter()
        .enumerate()
        .map(|(i, p)| {
            // Une lettre appartient au mot dont la boîte contient son centre.
            let word = match u {
                Unit::Letter => {
                    let x = p.area.center().0;
                    let same = |w: &crate::text::Piece| w.line == p.line && w.area.x1 >= x;
                    lay.words.iter().position(same).unwrap_or(0)
                }
                Unit::Word => i,
                _ => 0,
            };
            let frame = if u == Unit::Whole { area } else { lay.frames[p.line] };
            Bit {
                path: p.path.clone(),
                even_odd: false,
                area: p.area,
                idx: [0, p.line, word, if u == Unit::Letter { i } else { 0 }],
                frame: if u == Unit::Whole && lay.frames.len() == 1 { lay.frames[0] } else { frame },
            }
        })
        .collect()
}

/// Un texte qui en devient un autre : ce qui ne change pas reste en place, le reste tourne comme un compteur.
fn turned(c: &Ctx, tp: &TextProps, n: &Next, out: &mut Vec<Item>) {
    let (old, new) = (tp.clone(), TextProps { text: n.text.clone(), ..tp.clone() });
    let e = crate::Ease::Smooth.apply(n.progress(c.t));
    let rows = |p: &TextProps| {
        let lay = LAYOUTS.get(p);
        let text = if p.caps { p.text.to_uppercase() } else { p.text.clone() };
        let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        // Deux lettres soudées par la police : on ne sait plus laquelle est laquelle, tout tourne.
        let known = chars.len() == lay.letters.len();
        let all: Vec<_> = lay.letters.iter().rev().cloned().enumerate().map(|(i, p)| {
            (p, known.then(|| chars[chars.len() - 1 - i]))
        }).collect();
        all
    };
    // Les chiffres s'alignent par la droite.
    let (a, b) = (rows(&old), rows(&new));
    let step = tp.size * tp.line_height.max(0.8);
    let mut put = |p: &crate::text::Piece, dx: f32, dy: f32, alpha: f32| {
        let Some(path) = (*p.path).clone().transform(Transform::from_translate(dx, dy)) else { return };
        let area = Box2::new(p.area.x0 + dx, p.area.y0 + dy, p.area.x1 + dx, p.area.y1 + dy);
        let from = out.len();
        vector(c, &Bit { path: Arc::new(path), even_odd: false, area, idx: [0; 4], frame: area }, false, out);
        out[from..].iter_mut().for_each(|i| i.alpha *= alpha);
    };
    for i in 0..a.len().max(b.len()) {
        match (a.get(i), b.get(i)) {
            (Some((p, x)), Some((q, y))) if x.is_some() && x == y => {
                let d = |a: f32, b: f32| (b - a) * e;
                put(p, d(p.area.x0, q.area.x0), d(p.area.y0, q.area.y0), 1.0);
            }
            (p, q) => {
                if let Some((p, _)) = p {
                    put(p, 0.0, -step * e, 1.0 - e * e);
                }
                if let Some((q, _)) = q {
                    put(q, 0.0, step * (1.0 - e), 1.0 - (1.0 - e) * (1.0 - e));
                }
            }
        }
    }
}

/// Bandeau défilant : le même texte répété, qui glisse vers la gauche.
fn ticker_bits(p: &TextProps, lay: &Layout, t: f64) -> Vec<Bit> {
    let (Some(w), Some(a)) = (lay.whole.first(), lay.area) else { return vec![] };
    let frame = ticker_area(p);
    let pitch = a.w() + p.size * 1.2;
    let off = (t * p.ticker as f64).rem_euclid(pitch as f64) as f32;
    let mut out = Vec::new();
    let mut x = frame.x0 - off;
    while x < frame.x1 {
        let shift = Transform::from_translate(x - a.x0, 0.0);
        if let Some(path) = (*w.path).clone().transform(shift) {
            let area = Box2::new(x, a.y0, x + a.w(), a.y1);
            out.push(Bit { path: Arc::new(path), even_odd: false, area, idx: [0; 4], frame });
        }
        x += pitch;
    }
    out
}

/// Ce qu'un fond, qui ne fait qu'apparaître et disparaître, laisse voir de lui.
pub fn fading(l: &Layer, t: f64) -> f32 {
    let (t, len) = (t as f32, l.len() as f32);
    let come = l.enter.as_ref().map_or(1.0, |m| m.progress(t - m.delay, 0, 1));
    let go = l.exit.as_ref().map_or(0.0, |m| m.progress(t - (len - m.dur), 0, 1));
    (come * (1.0 - go)).clamp(0.0, 1.0)
}

fn fx_at(c: &Ctx, idx: &[usize; 4], area: Box2, frame: Box2) -> Fx {
    let l = c.l;
    let t = c.t as f32;
    let len = l.len() as f32;
    let mut fx = Fx::default();
    let ext = |dir: Dir| Extent {
        w: area.w(),
        h: area.h(),
        step: c.step,
        frame_w: frame.w(),
        frame_h: frame.h(),
        screen: if matches!(dir, Dir::Up | Dir::Down) { c.view.h } else { c.view.w } * 1.15,
    };
    if let Some((tp, m)) = l.speech() {
        // Le moment fort de l'arrivée tombe quand le mot est dit.
        let p = m.progress(t - tp.said(idx[2]) + m.lands(1), 0, 1);
        fx = fx.and(preset_fx(&m, p, ext(m.dir), false));
    } else if let Some(m) = &l.enter {
        let s = unit_slot(m.unit);
        let p = m.progress(t - m.delay, idx[s], c.counts[s]);
        fx = fx.and(preset_fx(m, p, ext(m.dir), false));
    }
    if let Some(m) = &l.exit {
        let s = unit_slot(m.unit);
        let p = 1.0 - m.progress(t - (len - m.dur), idx[s], c.counts[s]);
        fx = fx.and(preset_fx(m, p, ext(m.dir), true));
    }
    if let Some(r) = l.repeat.as_ref().filter(|r| r.preset.by_letter()) {
        fx = fx.and(loop_fx(r, t, idx[3], c.counts[3], c.step));
    }
    fx
}

/// Ajoute un élément : matrices, visibilité et cadre de dévoilement.
#[allow(clippy::too_many_arguments)]
fn push(
    c: &Ctx,
    geom: Geom,
    paint: Paint,
    area: Box2,
    pivot: Box2,
    frame: Box2,
    fx: &Fx,
    depth: f32,
    out: &mut Vec<Item>,
) {
    if fx.alpha <= 0.001 {
        return;
    }
    let m = c.base.after(&fx_matrix(fx, pivot.center()));
    let clip = fx.clip.and_then(|clip| {
        let b = match clip {
            Clip::Frame => frame,
            Clip::Part { from, amount } => {
                let g = Box2::new(pivot.x0, frame.y0, pivot.x1, frame.y1).grow(2.0);
                match from {
                    Dir::Left => Box2 { x1: g.x0 + g.w() * amount, ..g },
                    Dir::Right => Box2 { x0: g.x1 - g.w() * amount, ..g },
                    Dir::Up => Box2 { y1: g.y0 + g.h() * amount, ..g },
                    Dir::Down => Box2 { y0: g.y1 - g.h() * amount, ..g },
                }
            }
        };
        Some(b)
    });
    let clip = match (clip, c.slice) {
        (Some(a), Some(b)) => Some(Box2::new(a.x0.max(b.x0), a.y0.max(b.y0), a.x1.min(b.x1), a.y1.min(b.y1))),
        (a, b) => a.or(b),
    };
    if clip.is_some_and(|b| b.x1 <= b.x0 || b.y1 <= b.y0) {
        return;
    }
    let clip = clip.map(|b| {
        let q = c.view.proj(&c.base, 0.0, c.pos);
        q.poly(&b.corners())
    });
    out.push(Item {
        geom,
        paint,
        proj: c.view.proj(&m, depth, c.pos),
        area,
        alpha: fx.alpha,
        blur: fx.blur * c.view.pen(),
        clip,
        flash: fx.flash,
    });
}

/// L'épaisseur d'un calque : sa silhouette, empilée vers l'arrière.
fn thickness(c: &Ctx, e: &Extrude, shape: &Geom, ink: Box2, pivot: Box2, fx: &Fx, out: &mut Vec<Item>) {
    let n = ((e.depth * c.view.k / 1.5).ceil() as usize).clamp(2, 40);
    for i in (1..=n).rev() {
        let far = i as f32 / n as f32;
        let paint = Paint::Solid(e.color.shade(1.0 - 0.45 * far));
        push(c, shape.clone(), paint, ink, pivot, pivot, fx, e.depth * far, out);
    }
}

/// Couleur ou dégradé du calque, étalé sur toute sa surface.
pub fn fill_paint(f: &Fill, t: f64, area: Box2, round: bool) -> Option<Paint> {
    let (c1, c2) = (f.c1.at(t), f.c2.at(t));
    let (cx, cy) = area.center();
    match f.mode {
        FillMode::None => None,
        FillMode::Solid => Some(Paint::Solid(c1)),
        FillMode::Linear => {
            let (s, c) = f.angle.to_radians().sin_cos();
            let r = (area.w() * c.abs() + area.h() * s.abs()) / 2.0;
            Some(Paint::Linear {
                a: (cx - c * r, cy - s * r),
                b: (cx + c * r, cy + s * r),
                stops: vec![(0.0, c1), (1.0, c2)],
            })
        }
        FillMode::Radial => {
            // Dans un cercle, la seconde couleur est atteinte pile au bord.
            let r = if round { area.w().max(area.h()) } else { area.w().hypot(area.h()) } / 2.0;
            Some(Paint::Radial { c: (cx, cy), r, stops: vec![(0.0, c1), (1.0, c2)] })
        }
    }
}

/// Dessine un tracé avec tout ce que porte le calque : épaisseur, remplissage, contour.
fn vector(c: &Ctx, b: &Bit, clip_frame: bool, out: &mut Vec<Item>) {
    let l = c.l;
    let mut fx = fx_at(c, &b.idx, b.area, b.frame);
    if clip_frame && fx.clip.is_none() {
        fx.clip = Some(Clip::Frame);
    }
    // Un détail d'affiche se dessine lui-même, morceau par morceau.
    if matches!(&l.kind, Kind::Shape(s) if s.shape.is_detail()) {
        fx.draw = 1.0;
    }
    let geom = Geom::Path(b.path.clone(), b.even_odd);
    let ink = Box2::of_path(&b.path);
    let drawing = fx.draw < 1.0;
    if let Some(e) = l.extrude.as_ref().filter(|e| e.depth > 0.0 && !drawing) {
        thickness(c, e, &geom, ink, b.area, &fx, out);
    }
    let mut put = |g: Geom, paint: Paint, area: Box2, fx: &Fx, depth: f32| {
        push(c, g, paint, area, b.area, b.frame, fx, depth, out)
    };
    let mut fill_fx = fx;
    if drawing {
        fill_fx.alpha *= ((fx.draw - 0.65) / 0.35).max(0.0);
    }
    let round = matches!(&l.kind, Kind::Shape(s) if matches!(s.shape, ShapeKind::Ellipse | ShapeKind::Ring));
    if let Some(p) = fill_paint(&l.fill, c.t, c.area, round) {
        put(geom, p, ink, &fill_fx, 0.0);
    }
    // L'effet de tracé dessine un contour même si le calque n'en a pas.
    let own = l.stroke.as_ref().filter(|s| s.width > 0.0).map(|s| (s.color, s.width));
    let auto = || (l.fill.c1.at(c.t), (c.area.h() * 0.012).clamp(1.5, 8.0));
    if let Some((color, width)) = own.or_else(|| drawing.then(auto)) {
        let src = if drawing { trim(&b.path, fx.draw).map(Arc::new) } else { Some(b.path.clone()) };
        if let Some(path) = src.and_then(|p| outline(&p, width, c.view.pen())) {
            let area = Box2::of_path(&path);
            put(Geom::Path(Arc::new(path), false), Paint::Solid(color), area, &fx, 0.0);
        }
    }
}

/// Le point, le trait, le bandeau, puis les textes : ils arrivent dans cet ordre et repartent à l'envers.
fn label_items(c: &Ctx, p: &LabelProps, out: &mut Vec<Item>) {
    let plan = p.plan();
    let (l, k) = (c.l, c.view.pen());
    let done = p.drawn(c.t, l.len(), l.enter.is_none(), l.exit.is_none());
    let fx = fx_at(c, &[0; 4], plan.area, plan.area);
    let from = if p.left { Dir::Right } else { Dir::Left };
    // Ce qui se dévoile depuis le coude est coupé net, à la hauteur de sa propre boîte.
    let mut put = |path: Option<Path>, paint: Option<Paint>, shown: Option<(Box2, f32)>, alpha: f32| {
        let (Some(path), Some(paint)) = (path, paint) else { return };
        let mut fx = Fx { alpha: fx.alpha * alpha, ..fx };
        let mut pivot = plan.area;
        if let Some((b, amount)) = shown.filter(|s| s.1 < 1.0) {
            (fx.clip, pivot) = (Some(Clip::Part { from, amount }), b);
        }
        let ink = Box2::of_path(&path);
        push(c, Geom::Path(Arc::new(path), false), paint, ink, pivot, pivot, &fx, 0.0, out);
    };
    let ink = |c: Color| Some(Paint::Solid(c));
    let pop = crate::Ease::Back.apply((done / 0.25).min(1.0));
    if done <= 0.0 {
        return;
    }
    put(plan.disc(pop), ink(p.line), None, 1.0);
    put(plan.ring(pop, k), ink(p.line), None, 1.0);
    let part = label::stage(done, 0.12, 0.6);
    if part > 0.0 {
        put(plan.stroke(part, k), ink(p.line), None, 1.0);
    }
    let open = label::stage(done, 0.45, 0.85);
    if let Some(b) = plan.band.filter(|_| open > 0.0) {
        put(polygon(&b.corners()), fill_paint(&l.fill, c.t, b, false), Some((b, open)), 1.0);
        let title = plan.title.as_ref().map(|t| (*t.path).clone());
        put(title, ink(p.ink), Some((b, label::stage(done, 0.5, 0.95))), 1.0);
    }
    let last = label::stage(done, 0.65, 1.0);
    if let Some(n) = plan.note.as_ref().filter(|_| last > 0.0) {
        // Un peu de marge : les jambages dépassent de la ligne.
        put(Some((*n.path).clone()), ink(p.line), Some((n.area.grow(p.size * 0.1), last)), 1.0);
    }
}

/// Boîtes et textes d'un bandeau de nom, chacun à son moment.
fn banner_items(c: &Ctx, b: &BannerProps, logo: Option<&Arc<Asset>>, out: &mut Vec<Item>) {
    let (l, plan) = (c.l, b.plan());
    let (coming, left) = b.phases(c.t, l.len(), l.enter.is_none(), l.exit.is_none());
    let done = coming.min(left);
    let base = fx_at(c, &[0; 4], plan.area, plan.area);
    let luma = |c: Color| 0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32;
    let far = |x: Color| (luma(x) - luma(l.fill.c1.at(c.t))).abs();
    let clear = if far(b.paper) >= far(b.ink) { b.paper } else { b.ink };
    for p in &plan.parts {
        if p.act == Act::Glitch {
            // Il arrive brouillé, et repart en s'effaçant.
            for s in p.glitched(coming) {
                let clip = s.room.map_or(base.clip, |_| Some(Clip::Frame));
                let fx = Fx { alpha: base.alpha * s.alpha * left, clip, ..base };
                let ink = Paint::Solid(s.ink.unwrap_or(b.paper));
                let area = Box2::of_path(&s.path);
                push(c, Geom::Path(Arc::new(s.path), false), ink, area, p.area, s.room.unwrap_or(p.room), &fx, 0.0, out);
            }
            continue;
        }
        let k = p.shown(done);
        if k <= 0.0 {
            continue;
        }
        let mut fx = base;
        let mut room = p.room;
        match p.act {
            Act::Wipe(from) if k < 1.0 => fx.clip = Some(Clip::Part { from, amount: k }),
            Act::Slide(from) if k < 1.0 => {
                let away = 1.0 - k;
                let (dx, dy) = match from {
                    Dir::Left => (-room.w() * away, 0.0),
                    Dir::Right => (room.w() * away, 0.0),
                    Dir::Up => (0.0, -room.h() * away),
                    Dir::Down => (0.0, room.h() * away),
                };
                (fx.dx, fx.dy, fx.clip) = (fx.dx + dx, fx.dy + dy, Some(Clip::Frame));
            }
            Act::Behind(x, y) => (fx.dx, fx.dy) = (fx.dx + x * (1.0 - k), fx.dy + y * (1.0 - k)),
            Act::Pop => {
                let z = crate::Ease::Back.apply(k);
                (fx.sx, fx.sy) = (fx.sx * z, fx.sy * z);
                room = p.area;
            }
            _ => {}
        }
        // Le bandeau bouge d'un bloc : ses morceaux tournent autour de leur propre centre, à leur place.
        let mut put = |g: Geom, paint: Paint, area: Box2| push(c, g, paint, area, p.area, room, &fx, 0.0, out);
        match p.tone {
            Tone::Logo => {
                let Some(a) = logo else {
                    let mut round = PathBuilder::new();
                    let (x, y) = p.area.center();
                    round.push_circle(x, y, p.area.w() / 2.0);
                    if let Some(path) = round.finish() {
                        put(Geom::Path(Arc::new(path), false), Paint::Solid(b.paper), p.area);
                    }
                    continue;
                };
                let (w, h) = (a.image.width() as f32, a.image.height() as f32);
                let look = PhotoLook::default();
                let (area, radius, part) = if a.has_holes() {
                    let k = (p.area.w() / w).min(p.area.h() / h);
                    let (x, y) = p.area.center();
                    (Box2::new(x - w * k / 2.0, y - h * k / 2.0, x + w * k / 2.0, y + h * k / 2.0), 0.0, [0.0, 0.0, 1.0, 1.0])
                } else {
                    // Une photo pleine devient un médaillon.
                    let (u, v) = ((1.0 - (h / w).min(1.0)) / 2.0, (1.0 - (w / h).min(1.0)) / 2.0);
                    (p.area, p.area.w() / 2.0, [u, v, 1.0 - u, 1.0 - v])
                };
                put(Geom::Image { asset: a.clone(), radius, look, part, hold: None, edge: None, relief: None, grade: None }, Paint::Solid(Color::WHITE), area);
            }
            tone => {
                let paint = match tone {
                    Tone::Accent => fill_paint(&l.fill, c.t, p.area, false),
                    Tone::Paper => Some(Paint::Solid(b.paper)),
                    Tone::Ink => Some(Paint::Solid(b.ink)),
                    _ => Some(Paint::Solid(clear)),
                };
                if let Some(paint) = paint {
                    put(Geom::Path(Arc::new(p.path.clone()), false), paint, Box2::of_path(&p.path));
                }
            }
        }
    }
}

/// Trait de crayon, aux bouts ronds.
fn pencil(p: &Path, width: f32, scale: f32) -> Option<Path> {
    let s = tiny_skia::Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    p.stroke(&s, scale.max(0.1))
}

fn outline(p: &Path, width: f32, scale: f32) -> Option<Path> {
    let s = tiny_skia::Stroke {
        width,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Miter,
        miter_limit: 4.0,
        ..Default::default()
    };
    p.stroke(&s, scale.max(0.1))
}

// ---------------------------------------------------------------- formes

/// Polygone aux coins arrondis. Un quart de cercle exact pour un angle droit.
pub(crate) fn rounded(pts: &[Pt], r: f32) -> Option<Path> {
    if r <= 0.05 {
        return polygon(pts);
    }
    let n = pts.len();
    let mut b = PathBuilder::new();
    for i in 0..n {
        let (p, q, s) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let to = |o: Pt| {
            let (dx, dy) = (o.0 - q.0, o.1 - q.1);
            let l = dx.hypot(dy).max(1e-3);
            (dx / l, dy / l, l)
        };
        let (a, c) = (to(p), to(s));
        let r = r.min(a.2 / 2.0).min(c.2 / 2.0);
        let start = (q.0 + a.0 * r, q.1 + a.1 * r);
        let end = (q.0 + c.0 * r, q.1 + c.1 * r);
        const K: f32 = 0.5523;
        if i == 0 {
            b.move_to(start.0, start.1);
        } else {
            b.line_to(start.0, start.1);
        }
        let near = |p: Pt| (p.0 + (q.0 - p.0) * K, p.1 + (q.1 - p.1) * K);
        let (u, v) = (near(start), near(end));
        b.cubic_to(u.0, u.1, v.0, v.1, end.0, end.1);
    }
    b.close();
    b.finish()
}

/// `part` : ce qui est déjà dessiné d'un détail d'affiche.
fn shape_path(s: &ShapeProps, t: f64, part: f32) -> Option<Arc<Path>> {
    use std::f32::consts::TAU;
    let z = s.size.at(t);
    let (w, h) = (z.x.abs().max(0.01) / 2.0, z.y.abs().max(0.01) / 2.0);
    let around = |n: u32, f: &dyn Fn(u32) -> f32| -> Vec<Pt> {
        (0..n)
            .map(|i| {
                let a = TAU * i as f32 / n as f32 - TAU / 4.0;
                (a.cos() * w * f(i), a.sin() * h * f(i))
            })
            .collect()
    };
    let path = match s.shape {
        ShapeKind::Rect => {
            let d = s.slant / 2.0;
            rounded(&[(-w + d, -h), (w + d, -h), (w - d, h), (-w - d, h)], s.radius)
        }
        ShapeKind::Ellipse => {
            PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(-w, -h, w, h)?)
        }
        ShapeKind::Triangle => rounded(&[(0.0, -h), (w, h), (-w, h)], s.radius),
        ShapeKind::Polygon => rounded(&around(s.sides.clamp(3, 24), &|_| 1.0), s.radius),
        ShapeKind::Star => {
            let inner = s.inner.clamp(0.05, 1.0);
            let f = |i: u32| if i % 2 == 0 { 1.0 } else { inner };
            rounded(&around(s.sides.clamp(3, 24) * 2, &f), s.radius)
        }
        ShapeKind::Ring => {
            let sweep = s.sweep.at(t).clamp(0.0, 1.0);
            if sweep <= 0.0 {
                return None;
            }
            let k = s.inner.clamp(0.0, 0.995);
            let n = 128;
            let at = |i: i32, f: f32| {
                let a = TAU * sweep * i as f32 / n as f32 - TAU / 4.0;
                (a.cos() * w * f, a.sin() * h * f)
            };
            if sweep >= 0.9999 {
                let mut b = PathBuilder::new();
                b.push_oval(tiny_skia::Rect::from_ltrb(-w, -h, w, h)?);
                if k > 0.0 {
                    b.push_oval(tiny_skia::Rect::from_ltrb(-w * k, -h * k, w * k, h * k)?);
                }
                b.finish()
            } else {
                let mut pts: Vec<Pt> = (0..=n).map(|i| at(i, 1.0)).collect();
                pts.extend((0..=n).rev().map(|i| at(i, k)));
                polygon(&pts)
            }
        }
        ShapeKind::Arrow => {
            let head = (h * 1.2).min(w);
            let b = h * 0.42;
            polygon(&[
                (-w, -b),
                (w - head, -b),
                (w - head, -h),
                (w, 0.0),
                (w - head, h),
                (w - head, b),
                (-w, b),
            ])
        }
        ShapeKind::Corner => {
            // Dans un carré d'un de côté, le trait part du coin haut gauche ; `t` est son épaisseur.
            let t = (s.inner * 0.34).clamp(0.02, 0.4);
            let (o, v) = (t * std::f32::consts::FRAC_1_SQRT_2, 0.12);
            let i = 1.0 - t;
            let p = [(o, 0.0), (i, i - o), (i, v), (1.0, v), (1.0, 1.0), (v, 1.0), (v, i), (i - o, i), (0.0, o)];
            polygon(&p.map(|(x, y)| ((x * 2.0 - 1.0) * w, (y * 2.0 - 1.0) * h)))
        }
        ShapeKind::Line => rounded(&[(-w, -h), (w, -h), (w, h), (-w, h)], s.radius.min(h)),
        ShapeKind::Cross => {
            // Un plus tourné de 45°, d'épaisseur réglable.
            let a = s.inner.clamp(0.05, 0.9) * 0.5;
            let r = std::f32::consts::FRAC_1_SQRT_2;
            let plus: [Pt; 12] = [
                (-a, -1.0),
                (a, -1.0),
                (a, -a),
                (1.0, -a),
                (1.0, a),
                (a, a),
                (a, 1.0),
                (-a, 1.0),
                (-a, a),
                (-1.0, a),
                (-1.0, -a),
                (-a, -a),
            ];
            let k = 1.0 / (r * (1.0 + a));
            polygon(&plus.map(|(x, y)| ((x - y) * r * k * w, (x + y) * r * k * h)))
        }
        ShapeKind::Paper => {
            let depth = z.x.abs().min(z.y.abs()) * 0.14 * s.inner.clamp(0.02, 1.0);
            paper::torn(Box2::centered(w * 2.0, h * 2.0), depth, s.sides)
        }
        ShapeKind::Tape => paper::tape(w * 2.0, h * 2.0),
        ShapeKind::Barcode | ShapeKind::Dotted | ShapeKind::Corners | ShapeKind::Handles | ShapeKind::Scribble => detail::path(s, w * 2.0, h * 2.0, part),
        ShapeKind::Bubble => bubble(w, h, s.slant),
    };
    path.map(Arc::new)
}

/// Une bulle : un ovale un peu carré, et sa queue en bas, qui pointe vers `to`.
fn bubble(w: f32, h: f32, to: f32) -> Option<Path> {
    // La queue tient dans la hauteur donnée.
    let (low, to) = (h * 0.62, to.clamp(-1.0, 1.0));
    let (cy, ry) = ((low - h) / 2.0, (low + h) / 2.0);
    let at = |a: f32| {
        let (s, c) = a.sin_cos();
        (w * c.signum() * c.abs().powf(0.78), cy + ry * s.signum() * s.abs().powf(0.78))
    };
    // La queue sort du bas, un peu du côté où elle pointe.
    let mid = std::f32::consts::FRAC_PI_2 - to * 0.5;
    let half = 0.2;
    let mut b = PathBuilder::new();
    let n = 64;
    let (from, turn) = (mid + half, std::f32::consts::TAU - 2.0 * half);
    let p = at(from);
    b.move_to(p.0, p.1);
    for i in 1..=n {
        let p = at(from + turn * i as f32 / n as f32);
        b.line_to(p.0, p.1);
    }
    let (p, q) = (at(mid + half), at(mid - half));
    let tip = (w * to * 0.72, h);
    b.quad_to((q.0 + tip.0) / 2.0 + w * 0.02, (q.1 + tip.1) / 2.0 - h * 0.08, tip.0, tip.1);
    b.quad_to((p.0 + tip.0) / 2.0 + w * 0.02, (p.1 + tip.1) / 2.0 - h * 0.08, p.0, p.1);
    b.close();
    b.finish()
}

// ---------------------------------------------------------------- globe

fn globe_items(c: &Ctx, g: &GlobeProps, out: &mut Vec<Item>) {
    let fx = fx_at(c, &[0; 4], c.area, c.area);
    let r = g.radius;
    let v = globe::View::new(g.longitude + (c.t as f32) * g.speed, g.latitude);
    let put = |path: Option<Path>, paint: Paint, out: &mut Vec<Item>| {
        if let Some(p) = path {
            let area = Box2::of_path(&p);
            let geom = Geom::Path(Arc::new(p), false);
            push(c, geom, paint, area, c.area, c.area, &fx, 0.0, out);
        }
    };
    if g.ocean.a > 0 {
        // Lumière en haut à gauche, bord assombri : le disque devient une boule.
        let stops = vec![
            (0.0, g.ocean.shade(1.25)),
            (0.55, g.ocean),
            (1.0, g.ocean.shade(0.35)),
        ];
        let paint = Paint::Radial { c: (-r * 0.3, -r * 0.35), r: r * 1.35, stops };
        put(PathBuilder::from_circle(0.0, 0.0, r), paint, out);
    }
    if g.grid.a > 0 {
        let line = globe::grid(v, r).and_then(|p| outline(&p, (r * 0.004).max(0.8), c.view.k));
        put(line, Paint::Solid(g.grid), out);
    }
    if let Some(paint) = fill_paint(&c.l.fill, c.t, c.area, true) {
        let land = match g.style {
            GlobeStyle::Dots => globe::land_dots(v, r, g.dot),
            GlobeStyle::Solid => globe::land_shapes(v, r),
        };
        put(land, paint, out);
    }
    if g.style == GlobeStyle::Solid && g.ocean.a > 0 {
        let dark = Color::BLACK;
        let stops = vec![(0.0, dark.alpha(0)), (0.6, dark.alpha(0)), (1.0, dark.alpha(150))];
        let paint = Paint::Radial { c: (-r * 0.3, -r * 0.35), r: r * 1.35, stops };
        put(PathBuilder::from_circle(0.0, 0.0, r), paint, out);
    }
    if g.grid.a > 0 {
        let rim = PathBuilder::from_circle(0.0, 0.0, r)
            .and_then(|p| outline(&p, (r * 0.01).max(1.0), c.view.k));
        put(rim, Paint::Solid(g.grid), out);
    }
}

// ---------------------------------------------------------------- décors

/// Hasard reproductible : le même projet donne toujours la même image.
pub(crate) fn rnd(seed: u32, i: u32, j: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B1) ^ i.wrapping_mul(0x85EB_CA77) ^ j.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
}

/// Colonnes et rangées de carreaux presque carrés, avec `n` carreaux sur le petit côté.
pub fn tiles(w: f32, h: f32, n: f32) -> (u32, u32) {
    let side = (w.min(h) / n.clamp(1.0, 40.0)).max(1.0);
    let count = |v: f32| ((v / side).round() as u32).max(1);
    (count(w), count(h))
}

/// Niveau, de 0 à 1, de la voix qu'un personnage suit.
fn voice(p: &Project, l: &Layer, id: Option<u64>, t: f64) -> f32 {
    let Some(s) = id.and_then(|id| p.sounds.iter().find(|s| s.id == id)) else { return 0.0 };
    let (Some(a), x) = (p.audios.get(&s.audio), l.start + t - s.start) else { return 0.0 };
    if s.muted || !(0.0..s.len).contains(&x) {
        return 0.0;
    }
    let (total, near) = (a.duration(), s.source(x, a.duration()));
    let top = a.peak(0.0, total).max(0.05);
    // La moyenne de trois instants voisins : la bouche bouge vite, mais ne tremble pas.
    let v = [-0.045, 0.0, 0.045].iter().map(|d| a.peak(near + d - 0.015, near + d + 0.015)).sum::<f32>() / 3.0 / top;
    // Sous ce niveau, c'est un souffle ou le bruit de la pièce.
    ((v - 0.09) / 0.7).clamp(0.0, 1.0)
}

/// Des taches de couleur, l'une sur l'autre.
fn dabs(c: &Ctx, all: Vec<crate::toon::Dab>, fx: &Fx, out: &mut Vec<Item>) {
    for d in all {
        let area = Box2::of_path(&d.path);
        push(c, Geom::Path(Arc::new(d.path), false), Paint::Solid(d.color), area, c.area, c.area, fx, 0.0, out);
    }
}

fn decor_items(c: &Ctx, d: &DecorProps, out: &mut Vec<Item>) {
    use std::f32::consts::TAU;
    let fx = {
        let mut f = fx_at(c, &[0; 4], c.area, c.area);
        // Un décor plus petit que l'image reste dans son cadre.
        if f.clip.is_none() && (d.size.x < c.view.w * 0.98 || d.size.y < c.view.h * 0.98) {
            f.clip = Some(Clip::Frame);
        }
        f
    };
    let (w, h) = (d.size.x, d.size.y);
    let (c1, c2) = (c.l.fill.c1.at(c.t), c.l.fill.c2.at(c.t));
    let two = c.l.fill.mode != FillMode::Solid;
    let t = c.t as f32 * d.speed;
    let u = w.min(h) / 1080.0;
    if let Some(all) = crate::toon::place::drawn(d.style, w, h, c1, t) {
        return dabs(c, all, &fx, out);
    }
    if d.style.is_matter() {
        let asset = if d.style == DecorStyle::Wall { texture::WALL.clone() } else { texture::PLASTER.clone() };
        // Une matière qui bouge change de morceau, comme une pellicule image par image.
        let seed = d.seed.wrapping_add((t * 6.0).floor() as u32 * 97);
        let deep = if d.style == DecorStyle::Wall { 0.12 } else { 0.62 };
        let look = PhotoLook { tone: PhotoTone::Duo, light: c1, dark: if two { c2 } else { c1.shade(deep) }, ..Default::default() };
        let part = texture::piece(w, h, 1.0 / (u * d.scale.max(0.05)), seed);
        let g = Geom::Image { asset, radius: 0.0, look, part, hold: None, edge: None, relief: None, grade: None };
        push(c, g, Paint::Solid(c1), c.area, c.area, c.area, &Fx { alpha: fx.alpha * c1.a as f32 / 255.0, ..fx }, 0.0, out);
        return;
    }
    let drawn = fx.draw;
    let mut put = |path: Option<Path>, paint: Paint, alpha: f32| {
        if let Some(p) = path {
            let area = Box2::of_path(&p);
            let mut f = fx;
            f.alpha *= alpha;
            push(c, Geom::Path(Arc::new(p), false), paint, area, c.area, c.area, &f, 0.0, out);
        }
    };
    let pick = |i: u32| if two && i % 2 == 1 { c2 } else { c1 };
    let spin = |x: f32, y: f32| {
        let (s, co) = d.angle.to_radians().sin_cos();
        (x * co - y * s, x * s + y * co)
    };
    let diag = w.hypot(h);
    let n = d.count.min(400);
    match d.style {
        DecorStyle::Particles => {
            for i in 0..n {
                let r = |j| rnd(d.seed, i, j);
                let size = (3.0 + 16.0 * r(0) * r(0)) * d.scale * u;
                let depth = 0.4 + r(1);
                let y = (r(3) - t * 0.05 * depth).rem_euclid(1.0) * 1.1 - 0.55;
                let x = r(2) - 0.5 + (t * 0.3 * depth + r(4) * TAU).sin() * 0.03;
                let tw = 0.55 + 0.45 * (t * (0.8 + r(5)) + r(6) * TAU).sin();
                let (x, y) = (x * w, y * h);
                let col = pick(i);
                let stops = vec![(0.0, col), (0.35, col), (1.0, col.alpha(0))];
                let paint = Paint::Radial { c: (x, y), r: size, stops };
                put(PathBuilder::from_circle(x, y, size), paint, tw);
            }
        }
        DecorStyle::Confetti => {
            for i in 0..n {
                let r = |j| rnd(d.seed, i, j);
                let depth = 0.6 + 0.8 * r(0);
                let y = (r(1) + t * 0.16 * depth).rem_euclid(1.0) * 1.12 - 0.56;
                let x = r(2) - 0.5 + (t * (0.8 + r(3)) + r(4) * TAU).sin() * 0.025;
                let (x, y) = (x * w, y * h);
                // Un papier qui tourne sur lui-même : vu de côté, il s'amincit.
                let flat = (t * (2.0 + 3.0 * r(5)) + r(6) * TAU).cos();
                let (a, b) = (15.0 * depth * d.scale * u, 8.5 * depth * d.scale * u * (flat.abs() * 0.92 + 0.08));
                let (s, c) = (r(7) * TAU + t * (r(8) - 0.5) * 2.0).sin_cos();
                let at = |p: f32, q: f32| (x + p * a * c - q * b * s, y + p * a * s + q * b * c);
                let col = pick(i).shade(if flat > 0.0 { 1.0 } else { 0.78 });
                let sheet = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
                put(polygon(&sheet), Paint::Solid(col), 1.0);
            }
        }
        DecorStyle::Streaks => {
            for i in 0..n {
                let r = |j| rnd(d.seed, i, j);
                let len = diag * (0.15 + 0.35 * r(0));
                let th = (1.5 + 9.0 * r(1) * r(1)) * d.scale * u;
                let x = (r(2) + t * (0.12 + 0.35 * r(3))).rem_euclid(1.0) * (diag + 2.0 * len)
                    - diag / 2.0
                    - len;
                let y = (r(4) - 0.5) * diag;
                let col = pick(i);
                let corners =
                    [(x, y - th), (x + len, y - th), (x + len, y + th), (x, y + th)].map(|p| spin(p.0, p.1));
                let stops = vec![(0.0, col.alpha(0)), (0.7, col), (1.0, col.alpha(0))];
                let paint = Paint::Linear { a: spin(x, y), b: spin(x + len, y), stops };
                put(polygon(&corners), paint, 0.35 + 0.65 * r(5));
            }
        }
        DecorStyle::Stripes => {
            let n = n.max(1);
            let pitch = diag * 1.2 / n as f32;
            let half = pitch * 0.25 * d.scale;
            for i in 0..n {
                let x = (i as f32 + t * 0.4).rem_euclid(n as f32) * pitch - diag * 0.6;
                let y = diag;
                let pts = [(x - half, -y), (x + half, -y), (x + half, y), (x - half, y)];
                put(polygon(&pts.map(|p| spin(p.0, p.1))), Paint::Solid(pick(i)), 1.0);
            }
        }
        DecorStyle::Grid => {
            let gap = (diag / n.max(2) as f32).max(8.0);
            let half = 0.8 * d.scale * u;
            let off = (t * 20.0 * u).rem_euclid(gap);
            let mut b = PathBuilder::new();
            let m = (diag / gap / 2.0).ceil() as i32 + 1;
            for i in -m..=m {
                let p = i as f32 * gap + off;
                let e = diag / 2.0 + gap;
                for pts in [
                    [(p - half, -e), (p + half, -e), (p + half, e), (p - half, e)],
                    [(-e, p - half), (e, p - half), (e, p + half), (-e, p + half)],
                ] {
                    for (k, q) in pts.map(|q| spin(q.0, q.1)).into_iter().enumerate() {
                        if k == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
                    }
                    b.close();
                }
            }
            put(b.finish(), Paint::Solid(c1), 1.0);
        }
        DecorStyle::Rays => {
            let n = n.max(1);
            let r = diag * 0.62;
            let half = TAU / n as f32 * 0.25 * d.scale;
            let mut b = PathBuilder::new();
            for i in 0..n {
                let a = TAU * i as f32 / n as f32 + t * 0.12 + d.angle.to_radians();
                b.move_to(0.0, 0.0);
                b.line_to((a - half).cos() * r, (a - half).sin() * r);
                b.line_to((a + half).cos() * r, (a + half).sin() * r);
                b.close();
            }
            let end = if two { c2 } else { c1.alpha(0) };
            let paint = Paint::Radial { c: (0.0, 0.0), r, stops: vec![(0.0, c1), (1.0, end)] };
            put(b.finish(), paint, 1.0);
        }
        DecorStyle::Tiles => {
            let (cols, rows) = tiles(w, h, n as f32);
            let (cw, ch) = (w / cols as f32, h / rows as f32);
            let corner = |i: u32| ((i % cols) as f32 * cw - w / 2.0, (i / cols) as f32 * ch - h / 2.0);
            let all = cols * rows;
            for i in 0..all {
                let r = |j| rnd(d.seed, i, j);
                let glow = 0.5 + 0.5 * (t * (0.5 + 0.9 * r(0)) + r(1) * TAU).sin();
                let (x, y) = corner(i);
                put(rect_path(x, y, cw, ch), Paint::Solid(pick((r(2) * 2.0) as u32)), glow * glow * (0.15 + 0.85 * r(3)));
            }
            // Quelques cadres vides s'allument sur un carreau, puis sur un autre.
            let half = cw.min(ch) * 0.022 * d.scale;
            for k in 0..all.div_ceil(14) {
                let turn = t * 0.42 + rnd(d.seed, k, 90);
                let (x, y) = corner((rnd(d.seed, k, 91 + turn as u32) * all as f32) as u32);
                let mut b = PathBuilder::new();
                for (e, back) in [(0.0, false), (half * 2.0, true)] {
                    let (x0, y0, x1, y1) = (x + e, y + e, x + cw - e, y + ch - e);
                    let mut c = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
                    if back {
                        c.reverse();
                    }
                    b.move_to(c[0].0, c[0].1);
                    c[1..].iter().for_each(|p| b.line_to(p.0, p.1));
                    b.close();
                }
                let seen = (turn.fract() * TAU / 2.0).sin();
                put(b.finish(), Paint::Solid(c1.alpha(c1.a.saturating_mul(2).max(120))), seen);
            }
        }
        DecorStyle::Hatch => {
            // Des traits de graveur, interrompus par plaques. Ils tremblent un peu, image par image.
            let beat = (t * 5.0).floor() as u32;
            let n = n.max(2);
            let pitch = diag / n as f32;
            let half = pitch * 0.11 * d.scale;
            let (s, co) = (d.angle - 53.0).to_radians().sin_cos();
            let step = pitch * 0.8;
            let (cell, tuft) = (w.min(h) * 0.4, pitch * 2.0);
            let steps = (diag / 2.0 / step).ceil() as i32;
            let mut b = PathBuilder::new();
            let shown = |x: f32, y: f32| {
                let rim = (w / 2.0 - x.abs()).min(h / 2.0 - y.abs()) / (w.min(h) * 0.12);
                if rim <= 0.0 {
                    return false;
                }
                let big = texture::noise(d.seed, x / cell + 50.0, y / cell + 50.0, 0);
                let fine = texture::noise(d.seed + 7 + beat, x / tuft + 500.0, y / (tuft * 4.0) + 500.0, 0);
                (big - 0.5) * 2.4 + (fine - 0.5) * 1.5 + rim.min(1.0) * 0.75 > 0.16
            };
            let all = n as i32;
            for i in 0..=all {
                if (i as f32) > drawn * (all + 1) as f32 || drawn <= 0.0 {
                    break;
                }
                let v = (i as f32 - all as f32 / 2.0) * pitch + (rnd(d.seed + beat, i as u32, 3) - 0.5) * pitch * 0.16;
                let at = |k: i32| (k as f32 * step * co - v * s, k as f32 * step * s + v * co);
                let mut from = None;
                for k in -steps..=steps + 1 {
                    let p = at(k);
                    let on = k <= steps && shown(p.0, p.1);
                    match (on, from) {
                        (true, None) => from = Some(p),
                        (false, Some(a)) => {
                            let z = at(k - 1);
                            if z != a {
                                let (ex, ey) = (-s * half, co * half);
                                b.move_to(a.0 - ex, a.1 - ey);
                                b.line_to(z.0 - ex, z.1 - ey);
                                b.line_to(z.0 + ex, z.1 + ey);
                                b.line_to(a.0 + ex, a.1 + ey);
                                b.close();
                            }
                            from = None;
                        }
                        _ => {}
                    }
                }
            }
            put(b.finish(), Paint::Solid(c1), 1.0);
        }
        DecorStyle::Dots => {
            let gap = (w.max(h) / n.max(1) as f32).max(4.0);
            let count = |v: f32| ((v / gap).floor() as i32).max(1);
            let (cols, rows) = (count(w), count(h));
            let mut b = PathBuilder::new();
            for i in 0..cols * rows {
                let (x, y) = ((i % cols) as f32 - (cols - 1) as f32 / 2.0, (i / cols) as f32 - (rows - 1) as f32 / 2.0);
                // Une vague passe en diagonale, et les points arrivent avec elle.
                let slope = (i % cols + i / cols) as f32;
                let come = (drawn * ((cols + rows) as f32 * 0.5 + 1.0) - slope * 0.5).clamp(0.0, 1.0);
                let wave = if d.speed == 0.0 { 1.0 } else { 0.72 + 0.28 * (t * 2.4 - slope * 0.7).sin() };
                let r = gap * 0.085 * d.scale * come * wave;
                if r > 0.01 {
                    b.push_circle(x * gap, y * gap, r);
                }
            }
            put(b.finish(), Paint::Solid(c1), 1.0);
        }
        DecorStyle::Diamonds => {
            let side = w.max(h) / n.max(1) as f32;
            let (cols, rows) = ((w / side).ceil() as i32 + 1, (h / side).ceil() as i32 + 1);
            for k in 0..(cols * rows * 2) {
                // Deux grilles décalées d'un demi-losange : elles pavent tout le cadre.
                let (i, j, odd) = (k / 2 % cols, k / 2 / cols, (k % 2) as f32 / 2.0);
                let (x, y) = (((i as f32 + odd) * side) - w / 2.0, ((j as f32 + odd) * side) - h / 2.0);
                let r = |j| rnd(d.seed, k as u32, j);
                let half = side / 2.0 * d.scale.min(1.0);
                let glow = 0.5 + 0.5 * (t * (0.4 + 0.7 * r(0)) + r(1) * TAU).sin();
                let come = ((drawn * 1.6 - r(2) * 0.6).clamp(0.0, 1.0)) * (0.12 + 0.88 * r(3) * (0.45 + 0.55 * glow));
                put(polygon(&[(x, y - half), (x + half, y), (x, y + half), (x - half, y)]), Paint::Solid(pick(k as u32)), come);
            }
        }
        DecorStyle::Wall | DecorStyle::Plaster | DecorStyle::Campus | DecorStyle::Classroom | DecorStyle::Church | DecorStyle::Village | DecorStyle::Street => {}
        DecorStyle::Blobs => {
            for i in 0..n {
                let r = |j| rnd(d.seed, i, j);
                let a = t * (0.15 + 0.2 * r(0)) + r(1) * TAU;
                let x = (r(2) - 0.5 + 0.22 * a.sin()) * w;
                let y = (r(3) - 0.5 + 0.22 * (a * 0.8 + 1.0).cos()) * h;
                let size = diag * (0.22 + 0.2 * r(4)) * d.scale;
                let col = pick(i);
                let mid = col.alpha((col.a as f32 * 0.45) as u8);
                let stops = vec![(0.0, col), (0.5, mid), (1.0, col.alpha(0))];
                let paint = Paint::Radial { c: (x, y), r: size, stops };
                put(PathBuilder::from_circle(x, y, size), paint, 1.0);
            }
        }
    }
}
