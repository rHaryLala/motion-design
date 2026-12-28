//! L'étiquette : un titre sur un bandeau, une seconde ligne, et un trait qui va jusqu'à un point posé sur l'objet.
//! L'origine du calque est ce point.

use crate::Within;
use crate::Ease;
use crate::geom::{Box2, trim};
use crate::model::{Align, Color, TextProps, Vec2};
use crate::scene::Pt;
use crate::text::{LAYOUTS, Layout};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tiny_skia::{LineCap, LineJoin, Path, PathBuilder, Stroke, Transform};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelProps {
    pub title: String,
    #[serde(default)]
    pub note: String,
    pub font: String,
    pub weight: u16,
    /// Taille du titre. Le reste s'y accorde.
    pub size: f32,
    #[serde(default)]
    pub caps: bool,
    /// Couleur du titre, sur le bandeau.
    pub ink: Color,
    /// Couleur du trait, du point et de la seconde ligne.
    pub line: Color,
    /// Du point au coude du trait.
    pub arm: Vec2,
    /// Textes à gauche du coude, plutôt qu'à droite.
    #[serde(default)]
    pub left: bool,
    /// Place du coude dans le projet, quand le titre reste immobile pendant que le point suit l'objet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Vec2>,
    /// Temps que met l'étiquette à se dessiner, puis à se retirer. 0 = d'un coup.
    pub draw_in: f32,
    pub draw_out: f32,
    /// Temps écoulé depuis que l'objet suivi est visible : l'étiquette se dessine quand il arrive.
    #[serde(skip)]
    pub(crate) since: Option<f32>,
}

/// Une étiquette mise en place.
pub(crate) struct Plan {
    /// Rayon du disque et de l'anneau.
    pub dot: (f32, f32),
    pub width: f32,
    /// Trait, du bord de l'anneau au bout, coude compris.
    pub path: Option<Path>,
    pub band: Option<Box2>,
    pub title: Option<Line>,
    pub note: Option<Line>,
    pub area: Box2,
}

pub(crate) struct Line {
    pub path: Arc<Path>,
    pub area: Box2,
}

impl LabelProps {
    pub(crate) fn sanitize(&mut self) {
        let sane = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.within(lo, hi) } else { or };
        self.size = sane(self.size, 4.0, 2000.0, 60.0);
        self.arm = Vec2 { x: sane(self.arm.x, -2e4, 2e4, 200.0), y: sane(self.arm.y, -2e4, 2e4, -150.0) };
        (self.draw_in, self.draw_out) = (sane(self.draw_in, 0.0, 30.0, 0.9), sane(self.draw_out, 0.0, 30.0, 0.5));
        self.pin = self.pin.filter(|p| p.x.is_finite() && p.y.is_finite());
    }

    fn text(&self, s: &str, size: f32, weight: u16, tracking: f32) -> Option<(Arc<Layout>, Box2)> {
        let align = if self.left { Align::Right } else { Align::Left };
        let p = TextProps { align, tracking, caps: self.caps, line_height: 1.05, ..TextProps::new(s.trim(), &self.font, weight, size) };
        let lay = (!p.text.is_empty()).then(|| LAYOUTS.get(&p))?;
        let area = lay.area?;
        Some((lay, area))
    }

    pub(crate) fn plan(&self) -> Plan {
        let s = self.size;
        let (gap, width) = (s * 0.16, (s * 0.05).max(1.0));
        let dot = (s * 0.11, s * 0.24);
        let small = s * 0.62;
        let title = self.text(&self.title, s, self.weight, 0.0);
        let mut note = self.text(&self.note, small, self.weight.min(500), 30.0);
        let elbow = (self.arm.x, self.arm.y);
        let side = if self.left { -1.0 } else { 1.0 };
        let pad = s * 0.28;
        let band_w = title.as_ref().map_or(0.0, |t| t.1.w() + pad * 2.0);
        // La seconde ligne s'étire jusqu'au bout du bandeau, tant que ses lettres restent ensemble.
        if let Some((lay, a)) = &note {
            let gaps = self.note.trim().chars().count().saturating_sub(1).max(1) as f32;
            let more = (band_w - a.w()) / gaps / small * 1000.0;
            if (0.0..240.0).contains(&more) && lay.lines.len() == 1 {
                note = self.text(&self.note, small, self.weight.min(500), 30.0 + more);
            }
        }
        let long = band_w.max(note.as_ref().map_or(0.0, |n| n.1.w())).max(s * 1.5);
        // Pose un texte contre le coude, `near` plus loin, et entre deux hauteurs.
        let put = |(lay, a): &(Arc<Layout>, Box2), near: f32, top: f32| {
            let x = if self.left { elbow.0 - near - a.x1 } else { elbow.0 + near - a.x0 };
            let mut b = PathBuilder::new();
            lay.whole.iter().for_each(|p| b.push_path(&p.path));
            let path = b.finish()?.transform(Transform::from_translate(x, top - a.y0))?;
            Some(Line { path: Arc::new(path), area: Box2::new(a.x0 + x, top, a.x1 + x, top + a.h()) })
        };
        let rim = s * 0.1;
        let band = title.as_ref().map(|t| {
            let (h, base) = (t.1.h() + rim * 2.0, elbow.1 - gap - width / 2.0);
            let (a, b) = (elbow.0, elbow.0 + side * band_w);
            Box2::new(a.min(b), base - h, a.max(b), base)
        });
        let title = title.as_ref().and_then(|t| put(t, pad, band?.y0 + rim));
        let note = note.as_ref().and_then(|n| put(n, 0.0, elbow.1 + gap + width / 2.0));
        let far = elbow.0.hypot(elbow.1);
        let path = {
            let mut b = PathBuilder::new();
            // Coude dans l'anneau : il ne reste que le trait sous le titre.
            if far > dot.1 {
                b.move_to(elbow.0 / far * dot.1, elbow.1 / far * dot.1);
                b.line_to(elbow.0, elbow.1);
            } else {
                b.move_to(elbow.0, elbow.1);
            }
            b.line_to(elbow.0 + side * long, elbow.1);
            b.finish()
        };
        let mut area = Box2::centered(dot.1 * 2.0 + width, dot.1 * 2.0 + width);
        for b in [band, title.as_ref().map(|t| t.area), note.as_ref().map(|n| n.area), path.as_ref().map(Box2::of_path)] {
            area = b.map_or(area, |b| area.union(&b));
        }
        Plan { dot, width, path, band, title, note, area }
    }

    /// Avancement du dessin, de 0 à 1, `t` secondes après le début d'un calque qui dure `len`.
    pub(crate) fn drawn(&self, t: f64, len: f64, own_in: bool, own_out: bool) -> f32 {
        let part = |x: f64, d: f32, own: bool| if own && d > 0.0 { (x / d as f64).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let t = self.since.map_or(t, |s| t.min(s as f64));
        part(t, self.draw_in, own_in).min(part(len - t, self.draw_out, own_out))
    }

    /// Endroits qui répondent à la souris : le point, puis le bloc de texte.
    pub fn grips(&self) -> (f32, Box2) {
        let p = self.plan();
        let mut b = Box2::EMPTY;
        for a in [p.band, p.title.map(|t| t.area), p.note.map(|n| n.area)].into_iter().flatten() {
            b = b.union(&a);
        }
        if b.is_empty() {
            let end = self.arm.x + self.size * if self.left { -1.5 } else { 1.5 };
            b = Box2::new(self.arm.x.min(end), self.arm.y, self.arm.x.max(end), self.arm.y).grow(self.size * 0.3);
        }
        (p.dot.1, b)
    }

    /// Pose le bloc de texte autour de `c`. Le trait le rejoint par le bout le plus proche du point.
    pub fn place(&mut self, c: Vec2) {
        self.left = c.x < 0.0;
        let now = self.grips().1.center();
        self.arm = Vec2 { x: self.arm.x + c.x - now.0, y: self.arm.y + c.y - now.1 };
    }

    /// Une étiquette neuve, dont le point est à `at` dans une image de taille `size` : le texte va là où il y a
    /// de la place.
    pub fn fresh(at: Vec2, size: (f32, f32)) -> LabelProps {
        let u = size.0.min(size.1);
        let mut l = LabelProps {
            title: "Ton titre".into(),
            note: "Une précision".into(),
            font: "Bebas Neue".into(),
            weight: 400,
            size: u * 0.085,
            caps: true,
            ink: Color::hex(0x111111),
            line: Color::WHITE,
            arm: Vec2 { x: u * 0.2, y: -u * 0.18 },
            left: at.x > size.0 / 2.0,
            pin: None,
            draw_in: 0.9,
            draw_out: 0.5,
            since: None,
        };
        if l.left {
            l.arm.x = -l.arm.x;
        }
        if at.y < size.1 * 0.4 {
            l.arm.y = -l.arm.y;
        }
        // Le bloc entier reste dans l'image.
        let b = l.grips().1;
        let m = u * 0.04;
        let push = |v: f32, lo: f32, hi: f32, max: f32| if hi - lo > max - m * 2.0 { v } else { v + (m - lo).max(0.0) + (max - m - hi).min(0.0) };
        l.arm.x = push(l.arm.x, at.x + b.x0, at.x + b.x1, size.0);
        l.arm.y = push(l.arm.y, at.y + b.y0, at.y + b.y1, size.1);
        l
    }
}

impl Plan {
    /// Trait déjà tracé, en contour.
    pub fn stroke(&self, part: f32, scale: f32) -> Option<Path> {
        let p = if part < 1.0 { trim(self.path.as_ref()?, part)? } else { self.path.clone()? };
        thick(&p, self.width, scale)
    }

    pub fn ring(&self, size: f32, scale: f32) -> Option<Path> {
        thick(&circle((0.0, 0.0), self.dot.1 * size)?, self.width, scale)
    }

    pub fn disc(&self, size: f32) -> Option<Path> {
        circle((0.0, 0.0), self.dot.0 * size)
    }
}

/// Étape du dessin, qui va de 0 à 1 entre deux moments.
pub(crate) fn stage(p: f32, from: f32, to: f32) -> f32 {
    Ease::Smooth.apply(((p - from) / (to - from)).clamp(0.0, 1.0))
}

fn circle(c: Pt, r: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.push_circle(c.0, c.1, r.max(0.05));
    b.finish()
}

fn thick(p: &Path, width: f32, scale: f32) -> Option<Path> {
    let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    p.stroke(&s, scale.max(0.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::vec2;

    fn props() -> LabelProps {
        LabelProps {
            title: "ROLLS-ROYCE".into(),
            note: "CULLINAN BLACK".into(),
            size: 100.0,
            arm: vec2(300.0, -200.0),
            draw_in: 1.0,
            ..LabelProps::fresh(vec2(0.0, 0.0), (1920.0, 1080.0))
        }
    }

    #[test]
    fn the_texts_stand_on_the_far_side_of_the_elbow() {
        let mut l = props();
        let p = l.plan();
        let (band, title, note) = (p.band.unwrap(), p.title.unwrap().area, p.note.unwrap().area);
        assert!((band.x0 - 300.0).abs() < 1.0 && band.y1 < -200.0 && note.y0 > -200.0, "{band:?} {note:?}");
        assert!(title.x0 > band.x0 && title.x1 < band.x1 && title.y0 > band.y0 && title.y1 < band.y1);
        assert!(p.area.contains(0.0, 0.0) && p.area.contains(band.x1 - 1.0, band.y0 + 1.0));
        // La seconde ligne finit avec le bandeau.
        assert!((note.x1 - band.x1).abs() < 12.0, "{} {}", note.x1, band.x1);
        // Tiré de l'autre côté du point, le bloc va où on le met et le trait change de bout.
        l.place(vec2(-400.0, 150.0));
        let (p, block) = (l.plan(), l.grips().1);
        assert!(l.left && (p.band.unwrap().x1 - l.arm.x).abs() < 1.0 && l.arm.x < 0.0);
        assert!((block.center().0 + 400.0).abs() < 0.1 && (block.center().1 - 150.0).abs() < 0.1);
        for x in [-20.0, 20.0] {
            l.place(vec2(x, 150.0));
            assert!((l.grips().1.center().0 - x).abs() < 0.1);
        }
    }

    #[test]
    fn a_new_label_keeps_its_texts_in_the_picture() {
        for size in [(1920.0, 1080.0), (1080.0, 1920.0), (1080.0, 1080.0)] {
            for (x, y) in [(0.05, 0.05), (0.5, 0.5), (0.95, 0.5), (0.3, 0.97), (0.99, 0.01)] {
                let at = vec2(x * size.0, y * size.1);
                let b = LabelProps::fresh(at, size).grips().1;
                assert!(at.x + b.x0 >= 0.0 && at.x + b.x1 <= size.0 && at.y + b.y0 >= 0.0 && at.y + b.y1 <= size.1, "{at:?} {b:?}");
            }
        }
    }

    #[test]
    fn an_empty_or_long_title_still_makes_a_label() {
        let mut l = props();
        (l.title, l.note) = ("  ".into(), String::new());
        let p = l.plan();
        assert!(p.band.is_none() && p.title.is_none() && p.note.is_none() && p.path.is_some());
        assert!(p.area.w() > 300.0 && !l.grips().1.is_empty());
        l.title = "Une première ligne\net une seconde bien plus longue que la première".into();
        let p = l.plan();
        let (band, title) = (p.band.unwrap(), p.title.unwrap().area);
        assert!(title.h() > 180.0 && title.x1 < band.x1 && title.y0 > band.y0);
        // Un coude posé sur le point.
        l.arm = vec2(0.0, 0.0);
        assert!(l.plan().path.is_some());
        l.arm.x = f32::NAN;
        l.sanitize();
        assert!(l.arm.x.is_finite());
    }

    #[test]
    fn it_draws_itself_in_then_out() {
        let l = props();
        let at = |t| l.drawn(t, 4.0, true, true);
        assert_eq!([at(0.0), at(0.5), at(1.0), at(3.0), at(3.75), at(4.0)], [0.0, 0.5, 1.0, 1.0, 0.5, 0.0]);
        // Une autre entrée posée sur l'étiquette prend la place du dessin.
        assert_eq!(l.drawn(0.0, 4.0, false, true), 1.0);
        // L'objet n'est arrivé que depuis un instant.
        let l = LabelProps { since: Some(0.25), ..l };
        assert_eq!(l.drawn(2.0, 4.0, true, true), 0.25);
    }
}
