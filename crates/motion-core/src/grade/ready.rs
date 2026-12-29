//! Un étalonnage prêt à dessiner à un instant donné : ses tables de couleurs, et ses zones posées dans le plan du
//! calque.

use super::color::{Dish, table};
use super::{Cube, Finish, Grade, Shape, ShapeKind, Step, Table, Tone, Zone, color};
use crate::cut::Cut;
use crate::geom::Box2;
use crate::model::{Asset, vec2};
use crate::video::{Held, Homo};
use std::collections::BTreeMap;
use std::sync::Arc;
use tiny_skia::{Path, PathBuilder, Transform};

#[derive(Clone)]
pub struct Ready {
    pub(crate) stages: Vec<Stage>,
    pub(crate) zones: Vec<Stencil>,
    pub(crate) finish: Finish,
    /// Hauteur de l'image entière dans le plan du calque : les effets s'y mesurent.
    pub(crate) tall: f32,
    /// Change le grain à chaque image.
    pub(crate) seed: u32,
}

#[derive(Clone)]
pub(crate) struct Stage {
    pub table: Arc<Table>,
    pub zone: Option<usize>,
    /// Hors de la zone au lieu de dedans.
    pub flip: bool,
}

/// Une zone, dans le plan du calque.
#[derive(Clone, Default)]
pub(crate) struct Stencil {
    pub shapes: Vec<Drawn>,
    pub outside: bool,
    pub who: Option<Who>,
    pub behind: bool,
}

/// L'image dont l'opacité dit où est le sujet, et comment elle se place.
pub(crate) type Who = (Arc<Asset>, [f32; 4], Option<Homo>);

#[derive(Clone)]
pub(crate) struct Drawn {
    pub path: Arc<Path>,
    /// Un dégradé, de plein à vide entre ces deux points.
    pub ramp: Option<((f32, f32), (f32, f32))>,
    /// Largeur du bord flou, dans le plan du calque.
    pub soft: f32,
    pub minus: bool,
    pub alpha: f32,
}

/// Où se trouve l'image dans le plan du calque.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// Coin et taille de l'image entière.
    pub full: Box2,
}

impl Place {
    fn map(&self, x: f32, y: f32) -> (f32, f32) {
        (self.full.x0 + x * self.full.w(), self.full.y0 + y * self.full.h())
    }
}

/// Le tracé d'une forme, dans le plan du calque. `held` : l'objet qu'elle suit.
pub(crate) fn outline(s: &Shape, at: Place, held: Option<Held>) -> Option<Drawn> {
    let (w, h) = (at.full.w(), at.full.h());
    let (from, k, alpha) = held.map_or((vec2(0.0, 0.0), 1.0, 1.0), |h| (vec2(h.x, h.y), h.scale, h.seen));
    let (cx, cy) = at.map(from.x + s.at.x, from.y + s.at.y);
    let (a, b) = (s.size.x * w * k, s.size.y * h * k);
    let turn = Transform::from_rotate(s.angle).post_translate(cx, cy);
    let mut ramp = None;
    let path = match s.kind {
        ShapeKind::Oval => PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(-a, -b, a, b)?)?.transform(turn)?,
        ShapeKind::Box => PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(-a, -b, a, b)?).transform(turn)?,
        ShapeKind::Ramp => {
            let mut p = [tiny_skia::Point::from_xy(0.0, -b), tiny_skia::Point::from_xy(0.0, b)];
            turn.map_points(&mut p);
            ramp = Some(((p[0].x, p[0].y), (p[1].x, p[1].y)));
            // Bien au-delà de l'image : son bord ne se voit jamais.
            let f = at.full.grow(w + h);
            PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(f.x0, f.y0, f.x1, f.y1)?)
        }
        ShapeKind::Free => {
            if s.points.len() < 3 {
                return None;
            }
            let mut b = PathBuilder::new();
            let put = |p: &crate::Vec2| (p.x * w * k * s.size.x, p.y * h * k * s.size.y);
            // Lisse : la courbe passe au milieu de deux points voisins.
            let n = s.points.len();
            let mid = |i: usize| {
                let (p, q) = (put(&s.points[i % n]), put(&s.points[(i + 1) % n]));
                ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
            };
            let m = mid(0);
            b.move_to(m.0, m.1);
            for i in 1..=n {
                let (c, m) = (put(&s.points[i % n]), mid(i));
                b.quad_to(c.0, c.1, m.0, m.1);
            }
            b.close();
            b.finish()?.transform(turn)?
        }
    };
    let soft = if ramp.is_some() { 0.0 } else { s.soft * h * k };
    Some(Drawn { path: Arc::new(path), ramp, soft, minus: s.minus, alpha: alpha.clamp(0.0, 1.0) })
}

pub(crate) struct Prep<'a> {
    pub cubes: &'a BTreeMap<u64, Arc<Cube>>,
    pub place: Place,
    pub seed: u32,
    /// Où est l'objet que suit une forme.
    pub held: &'a dyn Fn(&Shape) -> Option<Held>,
    pub who: &'a dyn Fn(&Cut) -> Option<Who>,
    /// Montrer la zone de cette correction au lieu de l'appliquer.
    pub show: Option<usize>,
}

impl Grade {
    pub(crate) fn ready(&self, p: &Prep) -> Option<Ready> {
        if p.show.is_none() && self.is_idle() {
            return None;
        }
        let mut out = Ready { stages: Vec::new(), zones: Vec::new(), finish: self.finish, tall: p.place.full.h(), seed: p.seed };
        let mut plain: Vec<super::Recipe> = Vec::new();
        let zone = |z: &Zone, out: &mut Ready| {
            let draw = |s: &Shape| {
                let held = if s.marks.is_empty() { None } else { Some((p.held)(s)?) };
                outline(s, p.place, held)
            };
            let who = z.cut().and_then(|c| (p.who)(c));
            // Rien à montrer du sujet : la zone est vide, pas entière.
            let lost = z.cut().is_some() && who.is_none();
            let shapes = z.shapes.iter().filter_map(draw).collect();
            out.zones.push(Stencil { shapes, outside: z.outside && !lost, who, behind: z.behind });
            out.zones.len() - 1
        };
        let bake = |d: Dish| table(d, p.cubes);
        for (i, s) in self.steps.iter().enumerate() {
            if p.show == Some(i) {
                break;
            }
            if !self.on || !s.on || s.recipe.is_idle() {
                continue;
            }
            if s.zone.is_whole() {
                plain.push(s.recipe.clone());
                continue;
            }
            if !plain.is_empty() {
                out.stages.push(Stage { table: bake(Dish::Cooked(std::mem::take(&mut plain))), zone: None, flip: false });
            }
            let n = zone(&s.zone, &mut out);
            out.stages.push(Stage { table: bake(Dish::Cooked(vec![s.recipe.clone()])), zone: Some(n), flip: false });
        }
        if let Some(s) = p.show.and_then(|i| self.steps.get(i)) {
            out.stages.push(Stage { table: bake(Dish::Shown(plain, s.recipe.pick)), zone: None, flip: false });
            if !s.zone.is_whole() {
                let n = zone(&s.zone, &mut out);
                out.stages.push(Stage { table: bake(Dish::Dim), zone: Some(n), flip: true });
            }
            out.finish = Finish::default();
            return Some(out);
        }
        if !plain.is_empty() {
            out.stages.push(Stage { table: bake(Dish::Cooked(plain)), zone: None, flip: false });
        }
        let v = self.finish.vignette;
        if v != 0.0 {
            let mut s = Step::new("");
            s.recipe.tone = Tone { exposure: -2.2 * v, highs: -0.3 * v.max(0.0), ..Tone::default() };
            s.zone.shapes = vec![Shape { size: vec2(0.6, 0.6), soft: 0.55, ..Shape::new(ShapeKind::Oval) }];
            s.zone.outside = true;
            let n = zone(&s.zone, &mut out);
            out.stages.push(Stage { table: bake(Dish::Cooked(vec![s.recipe])), zone: Some(n), flip: false });
        }
        Some(out)
    }
}

/// Ce qui ne garde d'une image que ses lumières, pour le halo.
pub(crate) fn bright() -> Arc<Table> {
    static ONE: std::sync::LazyLock<Arc<Table>> = std::sync::LazyLock::new(|| {
        Arc::new(Table::new(|c| {
            let l = color::luma(c).max(1e-4);
            let t = ((l - 0.55) / 0.4).clamp(0.0, 1.0);
            let k = t * t * (3.0 - 2.0 * t);
            c.map(|v| v * k)
        }))
    });
    ONE.clone()
}
