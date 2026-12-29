//! Ce qu'on fait sur l'image pendant l'étalonnage : prendre une couleur, poser et tenir les formes d'une zone.

use super::super::stage::Cam;
use crate::app::App;
use crate::grade::gradable;
use crate::theme::*;
use eframe::egui::*;
use motion_core::follow::{self, resolve};
use motion_core::geom::{Box2, Proj};
use motion_core::grade::{Pick, Recipe, Shape as Form, ShapeKind, Step, color};
use motion_core::scene::{layer_proj, picture_box, shape_center};
use motion_core::{Color, Kind, Layer, vec2 as v2};

type P = (f32, f32);

/// Ce qu'on fera de la couleur touchée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Pick,
    Widen,
    /// Elle devrait être grise.
    Gray,
}

#[derive(Clone, Copy, Debug)]
pub enum Grab {
    /// Écart entre la souris et le milieu de la forme.
    Move(P),
    Wide,
    Tall,
    /// Distance au milieu, et taille, quand on l'a prise.
    Both(f32, P),
    Turn(f32, f32),
    Point(usize),
}

/// Le plan d'un calque et sa place à l'écran.
struct Plane {
    cam: Cam,
    proj: Proj,
    inv: Proj,
    full: Box2,
}

impl Plane {
    fn of(app: &App, l: &Layer, cam: Cam) -> Option<Plane> {
        let p = &app.doc.project;
        let full = picture_box(p, l, app.time - l.start)?;
        if matches!(l.kind, Kind::Adjust(_)) {
            let same = Proj([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
            return Some(Plane { cam, proj: same, inv: same, full });
        }
        let cam = cam.on(p, l, app.time)?;
        let l = &*resolve(p, l, app.time - l.start);
        let proj = layer_proj(p, l, app.time - l.start);
        Some(Plane { cam, inv: proj.inverse()?, proj, full })
    }

    /// Du plan du calque à l'écran.
    fn out(&self, p: P) -> Pos2 {
        self.cam.to_screen(self.proj.map(p.0, p.1))
    }

    /// De l'écran au plan du calque.
    fn back(&self, p: Pos2) -> P {
        let (x, y) = self.cam.from_screen(p);
        Proj::unmap(&self.inv, x, y)
    }

    fn unit(&self, p: Pos2) -> P {
        let (x, y) = self.back(p);
        ((x - self.full.x0) / self.full.w(), (y - self.full.y0) / self.full.h())
    }

    fn from_unit(&self, (u, v): P) -> P {
        (self.full.x0 + u * self.full.w(), self.full.y0 + v * self.full.h())
    }
}

fn turned((x, y): P, deg: f32) -> P {
    let (s, c) = deg.to_radians().sin_cos();
    (x * c - y * s, x * s + y * c)
}

/// Une forme à l'écran : son milieu, et de ses écarts à l'écran.
struct Laid<'a> {
    plane: &'a Plane,
    center: P,
    k: f32,
    angle: f32,
    half: P,
}

impl Laid<'_> {
    fn at(&self, dx: f32, dy: f32) -> Pos2 {
        let (x, y) = turned((dx, dy), self.angle);
        self.plane.out((self.center.0 + x, self.center.1 + y))
    }

    /// Écart au milieu, dans le sens de la forme.
    fn off(&self, m: Pos2) -> P {
        let (x, y) = self.plane.back(m);
        turned((x - self.center.0, y - self.center.1), -self.angle)
    }
}

fn lay<'a>(app: &App, l: &Layer, plane: &'a Plane, s: &Form) -> Laid<'a> {
    let (c, k) = shape_center(&app.doc.project, l, app.time - l.start, s);
    let (w, h) = (plane.full.w() * k, plane.full.h() * k);
    Laid { plane, center: plane.from_unit(c), k, angle: s.angle, half: (s.size.x * w, s.size.y * h) }
}

/// Contour d'une forme. Un dégradé montre où il commence et où il finit.
fn outline(s: &Form, q: &Laid) -> Vec<Vec<Pos2>> {
    let (a, b) = q.half;
    match s.kind {
        ShapeKind::Oval => vec![(0..=64).map(|i| i as f32 / 64.0 * std::f32::consts::TAU).map(|t| q.at(t.cos() * a, t.sin() * b)).collect()],
        ShapeKind::Box => vec![[(-a, -b), (a, -b), (a, b), (-a, b), (-a, -b)].map(|p| q.at(p.0, p.1)).to_vec()],
        ShapeKind::Ramp => {
            let far = q.plane.full.w() + q.plane.full.h();
            vec![vec![q.at(-far, -b), q.at(far, -b)], vec![q.at(-far, b), q.at(far, b)], vec![q.at(0.0, -b), q.at(0.0, b)]]
        }
        ShapeKind::Free => {
            let pts = &s.points;
            let n = pts.len();
            if n < 3 {
                return Vec::new();
            }
            let f = |i: usize| (pts[i % n].x * a, pts[i % n].y * b);
            let mid = |i: usize| ((f(i).0 + f(i + 1).0) / 2.0, (f(i).1 + f(i + 1).1) / 2.0);
            let mut out = Vec::new();
            for i in 0..n {
                let (p, c, r) = (mid(i), f(i + 1), mid(i + 1));
                for j in 0..8 {
                    let t = j as f32 / 8.0;
                    let g = |a: f32, b: f32, c: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
                    out.push(q.at(g(p.0, c.0, r.0), g(p.1, c.1, r.1)));
                }
            }
            out.push(out[0]);
            vec![out]
        }
    }
}

/// Couleur de l'image sous la souris, telle qu'elle arrive dans la correction en main.
fn under(app: &App, l: &Layer, plane: &Plane, m: Pos2) -> Option<Color> {
    let (u, v) = plane.unit(m);
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    let c = match &l.kind {
        Kind::Image(_) => {
            let (u, v) = follow::original(&app.doc.project, l, app.time - l.start, (u, v));
            app.doc.source_color(l, app.time, u, v)?
        }
        _ => {
            let img = app.engine.image()?;
            let [w, h] = img.resolution();
            let at = |v: f32, n: usize| ((v * n as f32) as usize).min(n - 1);
            let c = img.pixels()[at(v, h) * w + at(u, w)];
            Color { r: c.r(), g: c.g(), b: c.b(), a: 255 }
        }
    };
    let g = app.doc.grade_of(l.id);
    let first: Vec<Recipe> = g.steps.iter().take(app.color.step).filter(|s| s.on && s.zone.is_whole()).map(|s| s.recipe.clone()).collect();
    let [r, g, b] = color::cooked(&first, &app.doc.project.luts, [c.r, c.g, c.b].map(|v| v as f32 / 255.0)).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    Some(Color { r, g, b, a: 255 })
}

/// Tout ce qui se passe sur l'image dans l'espace d'étalonnage.
pub(in crate::ui) fn show(app: &mut App, ui: &Ui, resp: &Response, cam: Cam, p: &Painter) {
    let mouse = ui.ctx().pointer_latest_pos().filter(|m| resp.contains_pointer() || app.color.grab.is_some() && resp.rect.contains(*m));
    let Some(l) = app.doc.layer().filter(|l| gradable(l)).cloned() else { return choose(app, resp, cam) };
    let Some(plane) = Plane::of(app, &l, cam) else { return };
    if l.locked {
        return;
    }
    if let Some(d) = app.color.drop {
        return pick(app, ui, resp, p, &l, &plane, d, mouse);
    }
    if app.color.drawing.is_some() {
        return draw(app, ui, resp, p, &l, &plane, mouse);
    }
    let mut g = app.doc.grade_of(l.id);
    let at = app.color.step;
    let Some(step) = g.steps.get_mut(at).filter(|_| app.color.tab == super::Tab::Zone) else {
        app.color.grab = None;
        return choose(app, resp, cam);
    };
    let shapes = &mut step.zone.shapes;
    let thin = Stroke::new(1.0, Color32::from_white_alpha(130));
    for (i, s) in shapes.iter().enumerate() {
        let on = app.color.shape == Some(i);
        for line in outline(s, &lay(app, &l, &plane, s)) {
            p.add(Shape::line(line.clone(), Stroke::new(if on { 3.5 } else { 2.5 }, Color32::from_black_alpha(110))));
            p.add(Shape::line(line, if on { Stroke::new(1.8, LIME) } else { thin }));
        }
    }
    let held = app.color.shape.filter(|n| *n < shapes.len());
    let mut hot = None;
    if let Some(n) = held {
        let q = lay(app, &l, &plane, &shapes[n]);
        let mut grips = vec![(q.at(0.0, 0.0), Grab::Move((0.0, 0.0)))];
        let (a, b) = q.half;
        let up = (q.at(0.0, -b) - q.at(0.0, 0.0)).normalized();
        let turn = if up.is_finite() { q.at(0.0, -b) + up * 24.0 } else { q.at(0.0, -b) };
        match shapes[n].kind {
            ShapeKind::Ramp => grips.extend([(q.at(0.0, b), Grab::Tall), (turn, Grab::Turn(0.0, 0.0))]),
            ShapeKind::Free => {
                let list = &shapes[n].points;
                // Trop de points se gêneraient : un trait dessiné d'un geste n'en montre pas.
                if list.len() <= 24 {
                    grips.extend(list.iter().enumerate().map(|(i, v)| (q.at(v.x * a, v.y * b), Grab::Point(i))));
                }
                let (x, y) = list.iter().fold((0.0f32, 0.0f32), |m, v| (m.0.max((v.x * a).abs()), m.1.max((v.y * b).abs())));
                let d = (q.at(x, y) - q.at(0.0, 0.0)).normalized();
                grips.push((q.at(x, y) + d * 16.0, Grab::Both(0.0, (0.0, 0.0))));
            }
            _ => {
                let c = if shapes[n].kind == ShapeKind::Box { 1.0 } else { std::f32::consts::FRAC_1_SQRT_2 };
                grips.extend([(q.at(a, 0.0), Grab::Wide), (q.at(0.0, b), Grab::Tall), (q.at(a * c, b * c), Grab::Both(0.0, (0.0, 0.0))), (turn, Grab::Turn(0.0, 0.0))]);
            }
        }
        if grips.iter().any(|g| matches!(g.1, Grab::Turn(..))) {
            p.line_segment([q.at(0.0, -b), turn], Stroke::new(1.2, LIME));
        }
        let near = mouse.and_then(|m| grips.iter().map(|g| (g.0.distance(m), g.1)).filter(|g| g.0 < 11.0).min_by(|a, b| a.0.total_cmp(&b.0)));
        hot = near.map(|x| x.1);
        for (c, g) in &grips {
            let over = mouse.is_some_and(|m| m.distance(*c) < 11.0);
            let r = if matches!(g, Grab::Point(_)) { 4.0 } else { 5.5 };
            p.circle(*c, r, if over { LIME } else { BG }, Stroke::new(1.8, LIME));
        }
    }
    // Prendre une poignée, une forme, ou rien.
    if ui.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on()
        && let Some(m) = mouse
    {
        let inside = |s: &Form| {
            let q = lay(app, &l, &plane, s);
            let (x, y) = q.off(m);
            let (a, b) = (q.half.0.max(1e-3), q.half.1.max(1e-3));
            match s.kind {
                ShapeKind::Oval => (x / a).hypot(y / b) <= 1.0,
                ShapeKind::Box => x.abs() <= a && y.abs() <= b,
                ShapeKind::Ramp => y.abs() <= b,
                ShapeKind::Free => {
                    let (mut n, k) = (false, s.points.len());
                    for i in 0..k {
                        let (p, r) = (s.points[i], s.points[(i + 1) % k]);
                        let (u, v) = (x / a, y / b);
                        if (p.y > v) != (r.y > v) && u < (r.x - p.x) * (v - p.y) / (r.y - p.y) + p.x {
                            n = !n;
                        }
                    }
                    n
                }
            }
        };
        let over = held.filter(|n| inside(&shapes[*n])).or_else(|| shapes.iter().rposition(inside));
        app.color.grab = None;
        let which = if hot.is_some() { held } else { over };
        app.color.shape = which;
        if let Some(n) = which {
            let q = lay(app, &l, &plane, &shapes[n]);
            let (x, y) = q.off(m);
            let (cx, cy) = plane.from_unit(shape_center(&app.doc.project, &l, app.time - l.start, &shapes[n]).0);
            let (px, py) = plane.back(m);
            app.color.grab = Some(match hot {
                Some(Grab::Both(..)) => Grab::Both(x.hypot(y).max(1e-3), (shapes[n].size.x, shapes[n].size.y)),
                Some(Grab::Turn(..)) => Grab::Turn(shapes[n].angle, (py - cy).atan2(px - cx).to_degrees()),
                Some(g @ (Grab::Wide | Grab::Tall | Grab::Point(_))) => g,
                _ => Grab::Move((px - cx, py - cy)),
            });
        }
    }
    let down = ui.input(|i| i.pointer.primary_down());
    if let (Some(grab), Some(n), Some(m), true) = (app.color.grab, app.color.shape.filter(|n| *n < shapes.len()), ui.ctx().pointer_latest_pos(), down && resp.dragged()) {
        let q = lay(app, &l, &plane, &shapes[n]);
        let (x, y) = q.off(m);
        let (px, py) = plane.back(m);
        let (center, k) = (q.center, q.k);
        let (w, h) = (plane.full.w(), plane.full.h());
        let s = &mut shapes[n];
        let shift = ui.input(|i| i.modifiers.shift);
        match grab {
            Grab::Move((dx, dy)) => {
                s.at.x += (px - dx - center.0) / w;
                s.at.y += (py - dy - center.1) / h;
            }
            Grab::Wide => s.size.x = (x.abs() / (w * k)).clamp(0.004, 4.0),
            Grab::Tall => s.size.y = (y.abs() / (h * k)).clamp(0.004, 4.0),
            Grab::Both(from, size) => {
                let k = (x.hypot(y) / from).clamp(0.02, 50.0);
                s.size = v2((size.0 * k).clamp(0.004, 8.0), (size.1 * k).clamp(0.004, 8.0));
            }
            Grab::Turn(angle, from) => {
                let mut a = angle + (py - center.1).atan2(px - center.0).to_degrees() - from;
                if shift {
                    a = (a / 15.0).round() * 15.0;
                }
                s.angle = (a + 180.0).rem_euclid(360.0) - 180.0;
            }
            Grab::Point(i) => {
                let half = (s.size.x * w * k, s.size.y * h * k);
                if let Some(v) = s.points.get_mut(i) {
                    *v = v2(x / half.0, y / half.1);
                }
            }
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hot.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    if !down {
        app.color.grab = None;
    }
    if g != app.doc.grade_of(l.id) {
        app.doc.set_grade(l.id, g);
    }
}

/// Un clic choisit la vidéo ou la photo qu'on touche.
fn choose(app: &mut App, resp: &Response, cam: Cam) {
    if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.clicked())
        && let Some(id) = super::super::stage::gradable_at(app, cam, m)
    {
        app.doc.choose_only(id);
    }
}

#[allow(clippy::too_many_arguments)]
fn pick(app: &mut App, ui: &Ui, resp: &Response, p: &Painter, l: &Layer, plane: &Plane, d: Drop, mouse: Option<Pos2>) {
    let text = match d {
        Drop::Pick => "Clique sur la couleur à changer",
        Drop::Widen => "Clique sur une nuance oubliée",
        Drop::Gray => "Clique sur ce qui devrait être blanc ou gris",
    };
    super::super::stage::frame_hint(p, plane.cam.canvas, text);
    let Some((m, c)) = mouse.and_then(|m| Some((m, under(app, l, plane, m)?))) else { return };
    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    p.rect(Rect::from_min_size(m + vec2(16.0, -46.0), Vec2::splat(34.0)), 8, c32(c), Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
    if !resp.clicked() {
        return;
    }
    let mut g = app.doc.grade_of(l.id);
    if g.steps.is_empty() {
        g.steps.push(Step::new("Correction 1"));
    }
    let at = app.color.step.min(g.steps.len() - 1);
    let r = &mut g.steps[at].recipe;
    match (d, &mut r.pick) {
        (Drop::Gray, _) => (r.tone.warmth, r.tone.tint) = color::neutral(c),
        (Drop::Widen, Some(k)) => k.widen(c),
        (_, k) => *k = Some(Pick::around(c)),
    }
    // « Ajouter une nuance » sert souvent plusieurs fois de suite.
    if d != Drop::Widen {
        app.color.drop = None;
    }
    app.doc.set_grade(l.id, g);
}

/// Tracé libre : d'un trait, ou point par point.
fn draw(app: &mut App, ui: &Ui, resp: &Response, p: &Painter, l: &Layer, plane: &Plane, mouse: Option<Pos2>) {
    super::super::stage::frame_hint(p, plane.cam.canvas, "Entoure d'un trait, ou clique point par point et reviens au premier");
    let mut pts = app.color.drawing.take().unwrap_or_default();
    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    let place = |q: &motion_core::Vec2| plane.out(plane.from_unit((q.x, q.y)));
    let add = |pts: &mut Vec<motion_core::Vec2>, m: Pos2, far: f32| {
        if pts.last().is_none_or(|q| place(q).distance(m) > far) && pts.len() < 400 {
            let (u, v) = plane.unit(m);
            pts.push(v2(u.clamp(-1.0, 2.0), v.clamp(-1.0, 2.0)));
        }
    };
    let mut done = false;
    if resp.drag_started() {
        pts.clear();
        ui.input(|i| i.pointer.press_origin()).into_iter().for_each(|m| add(&mut pts, m, 0.0));
    }
    if resp.dragged() {
        resp.interact_pointer_pos().into_iter().for_each(|m| add(&mut pts, m, 7.0));
    } else if resp.drag_stopped() {
        done = true;
    } else if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
        done = pts.len() >= 3 && (place(&pts[0]).distance(m) < 12.0 || resp.double_clicked());
        if !done {
            add(&mut pts, m, 3.0);
        }
    }
    done |= ui.input(|i| i.key_pressed(Key::Enter));
    let mut line: Vec<Pos2> = pts.iter().map(place).collect();
    p.extend(line.iter().map(|q| Shape::circle_filled(*q, 3.0, LIME)));
    line.extend(mouse);
    p.add(Shape::line(line, Stroke::new(1.8, LIME)));
    if !done {
        app.color.drawing = Some(pts);
        return;
    }
    if pts.len() < 3 {
        // Un geste trop court n'entoure rien : on recommence.
        app.color.drawing = Some(Vec::new());
        return;
    }
    let mut g = app.doc.grade_of(l.id);
    if g.steps.is_empty() {
        g.steps.push(Step::new("Correction 1"));
    }
    let at = app.color.step.min(g.steps.len() - 1);
    app.color.shape = crate::grade::shape_new(&mut g.steps[at].zone, Form::free(&pts));
    app.doc.set_grade(l.id, g);
}
