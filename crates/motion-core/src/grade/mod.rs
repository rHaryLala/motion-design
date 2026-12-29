//! Étalonnage : une suite de corrections sur une vidéo, une photo ou tout ce qui est en dessous, chacune sur toute
//! l'image ou sur une zone.

pub mod cameras;
pub mod color;
pub mod cube;
pub mod looks;
pub(crate) mod ready;
pub mod scope;

use crate::Within;
use crate::cut::{Cut, CutMode};
use crate::model::{Color, Vec2, vec2};
use crate::video::Mark;
use serde::{Deserialize, Serialize};

pub use color::Table;
pub use cube::Cube;

/// Au plus, pour rester lisible et rapide.
pub const MOST: usize = 12;
/// Formes d'une même zone.
pub const SHAPES: usize = 8;

fn yes() -> bool {
    true
}
fn is_yes(v: &bool) -> bool {
    *v
}
fn one() -> f32 {
    1.0
}
fn plain<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// L'étalonnage d'un calque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grade {
    #[serde(skip_serializing_if = "is_yes")]
    pub on: bool,
    /// Appliquées dans l'ordre.
    pub steps: Vec<Step>,
    #[serde(skip_serializing_if = "plain")]
    pub finish: Finish,
}

impl Default for Grade {
    fn default() -> Grade {
        Grade { on: true, steps: Vec::new(), finish: Finish::default() }
    }
}

/// Une correction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "plain")]
    pub recipe: Recipe,
    #[serde(default, skip_serializing_if = "plain")]
    pub zone: Zone,
}

impl Step {
    pub fn new(name: &str) -> Step {
        Step { name: name.into(), on: true, recipe: Recipe::default(), zone: Zone::default() }
    }
}

/// Ce que devient une couleur, où qu'elle soit dans l'image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    /// Part de la correction : 0 rien, 1 toute.
    pub force: f32,
    #[serde(skip_serializing_if = "plain")]
    pub tone: Tone,
    #[serde(skip_serializing_if = "plain")]
    pub wheels: Wheels,
    #[serde(skip_serializing_if = "plain")]
    pub curves: Curves,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<Lut>,
    /// Seulement ces couleurs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
}

impl Default for Recipe {
    fn default() -> Recipe {
        Recipe { force: 1.0, tone: Tone::default(), wheels: Wheels::default(), curves: Curves::default(), lut: None, pick: None }
    }
}

/// Les réglages de base. Tous à zéro au repos, de -1 à 1 sauf l'exposition, en diaphragmes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    pub exposure: f32,
    pub contrast: f32,
    pub highs: f32,
    pub lows: f32,
    pub whites: f32,
    pub blacks: f32,
    /// Vers l'orange, ou vers le bleu.
    pub warmth: f32,
    /// Vers le magenta, ou vers le vert.
    pub tint: f32,
    pub sat: f32,
    /// Ravive surtout les couleurs ternes.
    pub vibrance: f32,
}

/// Une roue : une couleur ajoutée (dans un disque de rayon 1) et une lumière.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub x: f32,
    pub y: f32,
    pub light: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheels {
    pub lows: Wheel,
    pub mids: Wheel,
    pub highs: Wheel,
    pub all: Wheel,
}

/// Courbes, chacune par ses points rangés de gauche à droite. Sans point, elle ne change rien.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub light: Vec<Vec2>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub red: Vec<Vec2>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub green: Vec<Vec2>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blue: Vec<Vec2>,
    /// Pour chaque teinte (0 à 1, du rouge au rouge) : la teinte, la saturation, la lumière. Une demie ne change rien.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hue: Vec<Vec2>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hue_sat: Vec<Vec2>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hue_light: Vec<Vec2>,
}

/// Un style venu d'un fichier « .cube », rangé dans le projet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lut {
    pub id: u64,
    #[serde(default = "one")]
    pub force: f32,
}

/// Une famille de couleurs. Tout va de 0 à 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub hue: f32,
    /// Écart de teinte accepté de chaque côté. Une demie : toutes.
    pub wide: f32,
    pub sat: [f32; 2],
    pub light: [f32; 2],
    /// Douceur du bord.
    pub soft: f32,
    /// Tout sauf elles.
    #[serde(skip_serializing_if = "plain")]
    pub flip: bool,
}

impl Default for Pick {
    fn default() -> Pick {
        Pick { hue: 0.0, wide: 0.06, sat: [0.12, 1.0], light: [0.05, 1.0], soft: 0.35, flip: false }
    }
}

impl Pick {
    pub fn skin() -> Pick {
        Pick { hue: 0.055, wide: 0.055, sat: [0.18, 0.78], light: [0.12, 0.95], soft: 0.4, flip: false }
    }
    pub fn sky() -> Pick {
        Pick { hue: 0.58, wide: 0.09, sat: [0.12, 1.0], light: [0.3, 1.0], soft: 0.4, flip: false }
    }
    pub fn leaves() -> Pick {
        Pick { hue: 0.26, wide: 0.11, sat: [0.15, 1.0], light: [0.04, 0.95], soft: 0.4, flip: false }
    }

    /// Autour d'une couleur montrée du doigt.
    pub fn around(c: Color) -> Pick {
        let rgb = [c.r, c.g, c.b].map(|v| v as f32 / 255.0);
        let (h, s, _) = color::hsv(rgb);
        let l = color::luma(rgb);
        // Une couleur presque grise n'a pas de teinte sûre.
        let wide = if s < 0.08 { 0.5 } else { 0.06 };
        let near = |v: f32, r: f32| [(v - r).within(0.0, 1.0), (v + r).within(0.0, 1.0)];
        Pick { hue: h, wide, sat: near(s, 0.28), light: near(l, 0.3), ..Pick::default() }
    }

    /// La sélection s'étend jusqu'à cette couleur.
    pub fn widen(&mut self, c: Color) {
        let o = Pick::around(c);
        if self.wide < 0.5 && o.wide < 0.5 {
            let mut d = (o.hue - self.hue).rem_euclid(1.0);
            if d > 0.5 {
                d -= 1.0;
            }
            let (lo, hi) = ((-self.wide).min(d - 0.03), self.wide.max(d + 0.03));
            self.hue = (self.hue + (lo + hi) / 2.0).rem_euclid(1.0);
            self.wide = ((hi - lo) / 2.0).min(0.5);
        }
        let join = |a: [f32; 2], b: [f32; 2]| [a[0].min(b[0] + 0.12).max(0.0), a[1].max(b[1] - 0.12).min(1.0)];
        (self.sat, self.light) = (join(self.sat, o.sat), join(self.light, o.light));
    }
}

/// Où agit une correction : partout si rien n'est réglé. Une couleur se choisit à part, dans la recette.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zone {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Shape>,
    /// Partout sauf dans les formes.
    #[serde(skip_serializing_if = "plain")]
    pub outside: bool,
    /// Le sujet, ou ce qui est peint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<Cut>,
    /// Son décor, plutôt que lui.
    #[serde(skip_serializing_if = "plain")]
    pub behind: bool,
}

impl Zone {
    pub fn is_whole(&self) -> bool {
        self.shapes.is_empty() && self.cut().is_none()
    }

    /// La découpe qui sert vraiment.
    pub fn cut(&self) -> Option<&Cut> {
        self.who.as_ref().filter(|c| !c.is_none())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Oval,
    Box,
    /// Pleine d'un côté, et qui s'efface de l'autre.
    Ramp,
    Free,
}

/// Une forme posée sur l'image. Les places vont de 0 à 1 dans chaque sens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: ShapeKind,
    /// Son centre ; s'il suit un objet, son écart avec lui.
    pub at: Vec2,
    /// Demi-largeur et demi-hauteur. Pour un dégradé, la seconde est la moitié de sa longueur.
    pub size: Vec2,
    #[serde(default, skip_serializing_if = "plain")]
    pub angle: f32,
    /// Largeur du bord flou, en part de la hauteur de l'image.
    #[serde(default)]
    pub soft: f32,
    /// Elle se retire des autres au lieu de s'y ajouter.
    #[serde(default, skip_serializing_if = "plain")]
    pub minus: bool,
    /// Tracé libre, en écarts au centre.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Vec2>,
    /// Points posés sur l'objet qu'elle suit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

impl Shape {
    pub fn new(kind: ShapeKind) -> Shape {
        let size = match kind {
            ShapeKind::Ramp => vec2(0.5, 0.2),
            ShapeKind::Box => vec2(0.25, 0.25),
            _ => vec2(0.18, 0.28),
        };
        let soft = if kind == ShapeKind::Ramp { 0.0 } else { 0.12 };
        Shape { kind, at: vec2(0.5, 0.5), size, angle: 0.0, soft, minus: false, points: Vec::new(), marks: Vec::new() }
    }

    /// Un tracé libre qui passe par ces points de l'image.
    pub fn free(points: &[Vec2]) -> Shape {
        let n = points.len().max(1) as f32;
        let c = points.iter().fold(vec2(0.0, 0.0), |a, p| vec2(a.x + p.x / n, a.y + p.y / n));
        let points = points.iter().map(|p| vec2(p.x - c.x, p.y - c.y)).collect();
        Shape { at: c, size: vec2(1.0, 1.0), soft: 0.05, points, ..Shape::new(ShapeKind::Free) }
    }
}

/// La finition, sur toute l'image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finish {
    /// De -1, adouci, à 1.
    pub sharp: f32,
    pub halo: f32,
    pub grain: f32,
    /// Bords assombris, ou éclaircis en dessous de zéro.
    pub vignette: f32,
}

fn fix(v: &mut f32, lo: f32, hi: f32) {
    *v = if v.is_finite() { v.within(lo, hi) } else { 0.0_f32.within(lo, hi) };
}

fn fix_line(points: &mut Vec<Vec2>) {
    points.retain(|p| p.x.is_finite() && p.y.is_finite());
    points.iter_mut().for_each(|p| *p = vec2(p.x.within(0.0, 1.0), p.y.within(0.0, 1.0)));
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    points.dedup_by(|a, b| a.x - b.x < 1e-4);
    points.truncate(32);
}

impl Grade {
    /// Vrai si l'image n'en sort pas changée.
    pub fn is_idle(&self) -> bool {
        !self.on || self.finish == Finish::default() && self.steps.iter().all(|s| !s.on || s.recipe.is_idle())
    }

    /// Vrai si rien n'y a été réglé : inutile de le garder.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.finish == Finish::default()
    }

    /// Remet dans leurs bornes les réglages venus d'un fichier.
    pub fn sanitize(&mut self) {
        self.steps.truncate(MOST);
        let f = &mut self.finish;
        fix(&mut f.sharp, -1.0, 1.0);
        fix(&mut f.vignette, -1.0, 1.0);
        fix(&mut f.halo, 0.0, 1.0);
        fix(&mut f.grain, 0.0, 1.0);
        for s in &mut self.steps {
            let r = &mut s.recipe;
            fix(&mut r.force, 0.0, 1.0);
            let t = &mut r.tone;
            fix(&mut t.exposure, -5.0, 5.0);
            for v in [&mut t.contrast, &mut t.highs, &mut t.lows, &mut t.whites, &mut t.blacks, &mut t.warmth, &mut t.tint, &mut t.sat, &mut t.vibrance] {
                fix(v, -1.0, 1.0);
            }
            let w = &mut r.wheels;
            for w in [&mut w.lows, &mut w.mids, &mut w.highs, &mut w.all] {
                [&mut w.x, &mut w.y, &mut w.light].into_iter().for_each(|v| fix(v, -1.0, 1.0));
            }
            let c = &mut r.curves;
            for c in [&mut c.light, &mut c.red, &mut c.green, &mut c.blue, &mut c.hue, &mut c.hue_sat, &mut c.hue_light] {
                fix_line(c);
            }
            if let Some(l) = &mut r.lut {
                fix(&mut l.force, 0.0, 1.0);
            }
            if let Some(p) = &mut r.pick {
                [&mut p.hue, &mut p.soft].into_iter().chain(&mut p.sat).chain(&mut p.light).for_each(|v| fix(v, 0.0, 1.0));
                fix(&mut p.wide, 0.005, 0.5);
            }
            let z = &mut s.zone;
            z.shapes.truncate(SHAPES);
            for s in &mut z.shapes {
                for v in [&mut s.at.x, &mut s.at.y] {
                    fix(v, -4.0, 5.0);
                }
                for v in [&mut s.size.x, &mut s.size.y] {
                    fix(v, 0.002, 10.0);
                }
                fix(&mut s.angle, -36000.0, 36000.0);
                fix(&mut s.soft, 0.0, 1.0);
                s.points.retain(|p| p.x.is_finite() && p.y.is_finite());
                s.points.truncate(400);
                s.marks.retain(|m| m.at.is_finite() && m.x.is_finite() && m.y.is_finite());
            }
        }
    }

    /// Les découpes dont ses zones ont besoin.
    pub fn cuts(&self) -> impl Iterator<Item = &Cut> {
        self.steps.iter().filter(|s| self.on && s.on).filter_map(|s| s.zone.cut())
    }

    /// Les points posés sur des objets que ses formes suivent.
    pub fn marks(&self) -> impl Iterator<Item = &Vec<Mark>> {
        self.steps.iter().filter(|s| self.on && s.on).flat_map(|s| &s.zone.shapes).map(|s| &s.marks).filter(|m| !m.is_empty())
    }

    /// Les fichiers « .cube » dont il se sert.
    pub fn luts(&self) -> impl Iterator<Item = u64> {
        self.steps.iter().filter_map(|s| Some(s.recipe.lut?.id))
    }
}

/// Zone d'un sujet reconnu tout seul.
pub fn subject() -> Cut {
    Cut { mode: CutMode::Auto, ..Cut::default() }
}

/// Zone peinte au pinceau, vide au départ.
pub fn painted() -> Cut {
    Cut { mode: CutMode::Paint, ..Cut::default() }
}
