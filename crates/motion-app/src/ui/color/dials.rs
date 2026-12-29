//! Les réglages qu'on tient à la main : curseurs qui reviennent au repos, roues et courbes.

use super::super::inspector::num;
use crate::theme::*;
use eframe::egui::*;
use motion_core::grade::color::{self, around, curve};
use motion_core::grade::{Curves, Wheel};
use motion_core::vec2 as v2;
use std::ops::RangeInclusive;

/// Un curseur de -100 à 100, ou de 0 à 100. Un double-clic sur son nom le remet à zéro.
pub fn dial(ui: &mut Ui, name: &str, v: &mut f32, range: RangeInclusive<f32>, k: f32, unit: &str, tip: &str) -> bool {
    let (lo, hi) = (*range.start() / k, *range.end() / k);
    let at = ui.cursor().min;
    let mut changed = num(ui, name, v, range, k, unit);
    *v = v.clamp(lo, hi);
    let r = Rect::from_min_size(at, vec2(88.0, 24.0));
    let resp = ui.interact(r, ui.scope_id().with(("repos", name)), Sense::click());
    if resp.on_hover_text(format!("{tip}\nDouble-clic : remettre à zéro.")).double_clicked() && *v != 0.0 {
        *v = 0.0;
        changed = true;
    }
    changed
}

fn paint(c: [f32; 3]) -> Color32 {
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
    Color32::from_rgb(r, g, b)
}

/// Une roue de couleur et sa lumière. Le point s'éloigne du centre vers la couleur ajoutée.
pub fn wheel(ui: &mut Ui, name: &str, tip: &str, w: &mut Wheel, size: f32) {
    ui.vertical(|ui| {
        ui.set_width(size);
        ui.vertical_centered(|ui| ui.label(strong(name, 12.5)));
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
        let (c, big) = (r.center(), size / 2.0 - 3.0);
        let p = ui.painter();
        // L'anneau des teintes, puis un disque sombre.
        let mut ring = Mesh::default();
        let n = 72;
        for i in 0..=n {
            let a = i as f32 / n as f32;
            let d = Vec2::angled(-a * std::f32::consts::TAU);
            let col = paint(color::hue(a));
            ring.colored_vertex(c + d * big, col);
            ring.colored_vertex(c + d * (big - 7.0), col.gamma_multiply(0.55));
            if i < n {
                let k = i * 2;
                ring.add_triangle(k, k + 1, k + 2);
                ring.add_triangle(k + 1, k + 2, k + 3);
            }
        }
        p.add(Shape::mesh(ring));
        let inner = big - 9.0;
        p.circle_filled(c, inner, Color32::from_rgb(0x14, 0x14, 0x18));
        let thin = Stroke::new(1.0, LINE);
        p.line_segment([c - vec2(inner, 0.0), c + vec2(inner, 0.0)], thin);
        p.line_segment([c - vec2(0.0, inner), c + vec2(0.0, inner)], thin);
        // La main bouge plus que le point : on règle finement.
        if resp.dragged() {
            let fine = if ui.input(|i| i.modifiers.shift) { 0.12 } else { 0.4 };
            let d = resp.drag_delta() * fine / inner;
            let mut v = vec2(w.x + d.x, w.y - d.y);
            if v.length() > 1.0 {
                v = v.normalized();
            }
            (w.x, w.y) = (v.x, v.y);
        }
        if resp.double_clicked() {
            (w.x, w.y) = (0.0, 0.0);
        }
        let at = c + vec2(w.x, -w.y) * inner;
        let on = w.x != 0.0 || w.y != 0.0;
        if on {
            p.line_segment([c, at], Stroke::new(1.0, WEAK));
        }
        let tone = paint(color::hue(w.y.atan2(w.x) / std::f32::consts::TAU));
        p.circle(at, 5.5, if on { tone } else { CARD }, Stroke::new(1.8, if resp.hovered() || resp.dragged() { LIME } else { TEXT }));
        resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, name));
        resp.on_hover_text(format!("{tip}\nGlisse vers une couleur pour l'ajouter. Maj : plus fin. Double-clic : remettre au centre."));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut v = w.light * 100.0;
            ui.spacing_mut().slider_width = (size - 52.0).max(20.0);
            let s = ui.add(Slider::new(&mut v, -100.0..=100.0).show_value(false));
            s.widget_info(|| WidgetInfo::slider(true, v as f64, format!("Lumière : {name}")));
            if s.double_clicked() {
                v = 0.0;
            }
            s.on_hover_text("Lumière. Double-clic : remettre à zéro.");
            ui.add_sized([42.0, 22.0], DragValue::new(&mut v).speed(0.4).max_decimals(0));
            if v != w.light * 100.0 {
                w.light = (v / 100.0).clamp(-1.0, 1.0);
            }
        });
    });
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    #[default]
    Light,
    Red,
    Green,
    Blue,
    Hue,
    HueSat,
    HueLight,
}

impl Line {
    pub const ALL: [(Line, &str, &str); 7] = [
        (Line::Light, "Lumière", "En bas à gauche les ombres, en haut à droite les hautes lumières"),
        (Line::Red, "Rouge", "Monte : plus de rouge. Descend : plus de cyan"),
        (Line::Green, "Vert", "Monte : plus de vert. Descend : plus de magenta"),
        (Line::Blue, "Bleu", "Monte : plus de bleu. Descend : plus de jaune"),
        (Line::Hue, "Teinte → teinte", "Change une seule couleur en une autre"),
        (Line::HueSat, "Teinte → saturation", "Rend une seule couleur plus vive ou plus terne"),
        (Line::HueLight, "Teinte → lumière", "Rend une seule couleur plus claire ou plus sombre"),
    ];

    fn round(self) -> bool {
        matches!(self, Line::Hue | Line::HueSat | Line::HueLight)
    }

    pub fn of(self, c: &mut Curves) -> &mut Vec<motion_core::Vec2> {
        match self {
            Line::Light => &mut c.light,
            Line::Red => &mut c.red,
            Line::Green => &mut c.green,
            Line::Blue => &mut c.blue,
            Line::Hue => &mut c.hue,
            Line::HueSat => &mut c.hue_sat,
            Line::HueLight => &mut c.hue_light,
        }
    }

    /// Ce que vaut la courbe à cet endroit.
    fn at(self, points: &[motion_core::Vec2], x: f32) -> f32 {
        if self.round() { around(points, x) } else { curve(points, x) }
    }
}

/// Ajoute un point à une courbe, et donne son rang.
pub fn bend(line: Line, points: &mut Vec<motion_core::Vec2>, x: f32, y: f32) -> usize {
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    if points.is_empty() {
        // Le reste de la courbe ne doit pas bouger : elle a ses propres points au repos.
        *points = if line.round() { (0..6).map(|i| v2(i as f32 / 6.0, 0.5)).collect() } else { vec![v2(0.0, 0.0), v2(1.0, 1.0)] };
    }
    if let Some(i) = points.iter().position(|p| (p.x - x).abs() < 0.02) {
        points[i].y = y;
        return i;
    }
    let i = points.partition_point(|p| p.x < x);
    points.insert(i, v2(x, y));
    i
}

/// Une courbe au repos ne garde aucun point.
fn rest(line: Line, points: &mut Vec<motion_core::Vec2>) {
    let still = |p: &motion_core::Vec2| (p.y - if line.round() { 0.5 } else { p.x }).abs() < 1e-3;
    if points.iter().all(still) {
        points.clear();
    }
}

/// Le dessin d'une courbe, à plier avec la souris. `levels` : combien l'image a de pixels de chaque valeur.
pub fn bow(ui: &mut Ui, line: Line, points: &mut Vec<motion_core::Vec2>, size: Vec2, levels: Option<&[f32]>) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let box_ = r.shrink(8.0);
    let p = ui.painter_at(r);
    p.rect_filled(r, 8, Color32::from_rgb(0x14, 0x14, 0x18));
    let place = |x: f32, y: f32| pos2(box_.left() + x * box_.width(), box_.bottom() - y * box_.height());
    if line.round() {
        // Les couleurs concernées, en bandeau.
        let mut m = Mesh::default();
        for i in 0..=60 {
            let x = i as f32 / 60.0;
            let c = paint(color::hue(x));
            m.colored_vertex(place(x, 1.0), c.gamma_multiply(0.30));
            m.colored_vertex(place(x, 0.0), c.gamma_multiply(0.30));
            if i < 60 {
                let k = i * 2;
                m.add_triangle(k, k + 1, k + 2);
                m.add_triangle(k + 1, k + 2, k + 3);
            }
        }
        p.add(Shape::mesh(m));
    }
    if let Some(l) = levels.filter(|_| !line.round()) {
        for (i, v) in l.iter().enumerate() {
            let x = i as f32 / (l.len() - 1).max(1) as f32;
            p.line_segment([place(x, 0.0), place(x, v.clamp(0.0, 1.0) * 0.9)], Stroke::new(box_.width() / l.len() as f32 + 0.6, Color32::from_white_alpha(18)));
        }
    }
    for i in 0..=4 {
        let v = i as f32 / 4.0;
        p.line_segment([place(v, 0.0), place(v, 1.0)], Stroke::new(1.0, LINE));
        p.line_segment([place(0.0, v), place(1.0, v)], Stroke::new(1.0, LINE));
    }
    let base = if line.round() { [place(0.0, 0.5), place(1.0, 0.5)] } else { [place(0.0, 0.0), place(1.0, 1.0)] };
    p.line_segment(base, Stroke::new(1.0, Color32::from_gray(80)));

    let held = ui.scope_id().with(("point", line as u8));
    let mut grab: Option<usize> = ui.data(|d| d.get_temp(held));
    let to = |m: Pos2| ((m.x - box_.left()) / box_.width(), (box_.bottom() - m.y) / box_.height());
    let near = |points: &[motion_core::Vec2], m: Pos2| {
        let d = |q: &motion_core::Vec2| place(q.x, q.y).distance(m);
        points.iter().enumerate().map(|(i, q)| (i, d(q))).filter(|x| x.1 < 11.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    };
    let mouse = resp.interact_pointer_pos();
    if let Some(m) = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())) {
        grab = near(points, m).or_else(|| {
            let (x, _) = to(m);
            (points.len() < 16).then(|| {
                let y = line.at(points, x.clamp(0.0, 1.0));
                bend(line, points, x, y)
            })
        });
    }
    if let (Some(i), Some(m)) = (grab.filter(|i| *i < points.len()), mouse.filter(|_| resp.dragged_by(PointerButton::Primary))) {
        let (x, y) = to(m);
        let lo = if i == 0 { 0.0 } else { points[i - 1].x + 0.012 };
        let hi = points.get(i + 1).map_or(1.0, |q| q.x - 0.012);
        points[i] = v2(if lo < hi { x.clamp(lo, hi) } else { points[i].x }, y.clamp(0.0, 1.0));
    }
    let drop = if resp.secondary_clicked() || resp.double_clicked() { resp.interact_pointer_pos().and_then(|m| near(points, m)) } else { None };
    if let Some(i) = drop {
        points.remove(i);
        grab = None;
        if points.len() < 2 {
            points.clear();
        }
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        if grab.take().is_some() {
            rest(line, points);
        }
    }
    ui.data_mut(|d| match grab {
        Some(i) => _ = d.insert_temp(held, i),
        None => d.remove::<usize>(held),
    });

    let c = match line {
        Line::Red => Color32::from_rgb(0xFF, 0x6B, 0x5E),
        Line::Green => Color32::from_rgb(0x6F, 0xDD, 0x7B),
        Line::Blue => Color32::from_rgb(0x6A, 0xA6, 0xFF),
        _ => TEXT,
    };
    let n = 90;
    let pts = (0..=n).map(|i| i as f32 / n as f32).map(|x| place(x, line.at(points, x).clamp(0.0, 1.0))).collect();
    p.add(Shape::line(pts, Stroke::new(2.0, c)));
    let over = resp.hover_pos().and_then(|m| near(points, m));
    for (i, q) in points.iter().enumerate() {
        let hot = grab == Some(i) || grab.is_none() && over == Some(i);
        p.circle(place(q.x, q.y), if hot { 6.0 } else { 4.5 }, if hot { LIME } else { BG }, Stroke::new(1.8, if hot { LIME } else { c }));
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Courbe"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_point_bends_only_its_own_place() {
        for (line, _, _) in Line::ALL {
            let mut c = Vec::new();
            let i = bend(line, &mut c, 0.5, 0.8);
            assert!((c[i].x - 0.5).abs() < 0.02 && c[i].y == 0.8, "{line:?}");
            let end = line.at(&c, 0.02);
            assert!((end - if line.round() { 0.5 } else { 0.02 }).abs() < 0.03, "{line:?} {end}");
            assert!(c.windows(2).all(|w| w[0].x < w[1].x));
            c[i].y = if line.round() { 0.5 } else { c[i].x };
            rest(line, &mut c);
            assert!(c.is_empty());
        }
    }
}
