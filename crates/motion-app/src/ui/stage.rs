//! L'image au centre : sélection, déplacement, poignées, dépôt d'éléments et d'effets.

use crate::own::is_model;
use motion_core::Within;
use super::{folk, group, captions, dropped, hovering};
use crate::app::{App, NO_CUT, Then, file_pos, is_project, is_sound, is_video, joint_name};
use crate::camera::Tool;
use crate::doc::{Drag, Element};
use crate::keys::say;
use crate::theme::*;
use crate::tie;
use eframe::egui::*;
use motion_core::camera::focal;
use motion_core::captions::{Look, SIZES};
use motion_core::follow::{self, resolve};
use motion_core::geom::{Box2, Proj};
use motion_core::scene::{content_area, covers, layer_proj};
use motion_core::video::For;
use motion_core::templates;
use motion_core::{CutMode, FillMode, Hook, Kind, Layer, Pose, Project, Source, vec2 as v2};
use std::sync::Arc;

type P = (f32, f32);

pub struct State {
    zoom: f32,
    pan: Vec2,
    /// Les autres calques choisis, et leur place quand on a pris le premier : ils bougent avec lui.
    flock: Vec<(u64, motion_core::Vec2)>,
    grab: Option<Grab>,
    tex: Option<TextureHandle>,
    shown: Option<Arc<ColorImage>>,
    view: Option<Cam>,
    /// Largeur de l'image affichée, en pixels d'écran.
    pub pixels: u32,
    /// Calque dont on choisit la couleur de fond en cliquant dessus.
    pub pick: Option<u64>,
    /// Calque dont on choisit l'objet à suivre en cliquant dessus.
    pub aim: Option<u64>,
    /// Calque dont on montre le sujet à garder au milieu. Vrai : le même sujet, à un autre instant.
    pub star: Option<(u64, bool)>,
    /// Ce que fait la souris quand on tient la caméra.
    pub tool: Tool,
    /// Montrer les poignées des personnages.
    pub rig: bool,
}

impl Default for State {
    fn default() -> Self {
        State { zoom: 1.0, pan: Vec2::ZERO, grab: None, flock: Vec::new(), tex: None, shown: None, view: None, pixels: 540, pick: None, aim: None, star: None, tool: Tool::default(), rig: true }
    }
}

impl State {
    pub fn to_project(&self, p: Pos2) -> Option<motion_core::Vec2> {
        let c = self.view.as_ref().filter(|c| c.canvas.contains(p))?;
        let (x, y) = c.from_screen(p);
        Some(v2(x, y))
    }

    /// Calque à cacher : on vise l'objet qu'il recouvrirait.
    pub fn aside(&self) -> Option<u64> {
        match self.grab {
            Some(Grab::Dot { id }) => Some(id),
            _ => self.aim,
        }
    }
}

/// Passage entre les pixels du projet et ceux de l'écran.
#[derive(Clone, Copy)]
pub(super) struct Cam {
    pub(super) canvas: Rect,
    k: f32,
    /// Grossissement dû à l'avancée lente de la caméra.
    drift: f32,
    /// Du plan d'un calque à l'image, et retour, quand la caméra se déplace.
    plane: Option<(Proj, Proj)>,
    /// Grossissement qui en résulte au milieu du calque.
    mag: f32,
    w: f32,
    h: f32,
}

impl Cam {
    pub(super) fn to_screen(self, (x, y): P) -> Pos2 {
        let (x, y) = self.plane.map_or((x, y), |p| p.0.map(x, y));
        let f = |v: f32, s: f32| ((v - s / 2.0) * self.drift + s / 2.0) * self.k;
        self.canvas.min + vec2(f(x, self.w), f(y, self.h))
    }

    #[allow(clippy::wrong_self_convention)]
    pub(super) fn from_screen(self, p: Pos2) -> P {
        let d = (p - self.canvas.min) / self.k;
        let f = |v: f32, s: f32| (v - s / 2.0) / self.drift + s / 2.0;
        let (x, y) = (f(d.x, self.w), f(d.y, self.h));
        let Some((_, back)) = self.plane else { return (x, y) };
        let q = Proj::unmap(&back, x, y);
        // Presque à l'horizon du plan, un pixel vaut des kilomètres.
        let far = 20.0 * (self.w + self.h);
        (q.0.within(-far, far), q.1.within(-far, far))
    }

    /// Vrai si ce plan est celui de l'image, telle qu'on l'a composée.
    fn is_flat(self) -> bool {
        let same = |(x, y): P, (u, v): P| (x - u).abs() < 2.0 && (y - v).abs() < 2.0;
        let all = [(0.0, 0.0), (self.w, 0.0), (self.w, self.h), (0.0, self.h)];
        self.plane.is_none_or(|p| all.into_iter().all(|q| same(p.0.map(q.0, q.1), q)))
    }

    /// Contour d'un calque à l'écran, sans ce qui passe derrière la caméra.
    fn outline(self, pts: [P; 4]) -> Vec<Pos2> {
        let flat = Cam { plane: None, ..self };
        self.plane.map_or(pts.to_vec(), |p| p.0.poly(&pts)).into_iter().map(|q| flat.to_screen(q)).collect()
    }

    /// Vrai si tous ces points sont devant la caméra.
    fn faces(self, pts: [P; 4]) -> bool {
        self.plane.is_none_or(|p| pts.iter().all(|q| p.0.faces(q.0, q.1)))
    }

    /// La même, pour un calque que filme une caméra. Rien s'il est derrière elle.
    pub(super) fn on(self, p: &Project, l: &Layer, t: f64) -> Option<Cam> {
        let z = p.lens(&p.scenes[0], l, t)?;
        if z.eye.is_none() {
            return Some(Cam { drift: self.drift * z.zoom, ..self });
        }
        let p = z.plane((self.w / 2.0, self.h / 2.0));
        Some(Cam { plane: Some((p, p.inverse()?)), mag: z.zoom, ..self })
    }

    /// Longueur, dans le projet, de `n` points de l'écran.
    fn px(self, n: f32) -> f32 {
        n / (self.k * self.drift * self.mag)
    }
}

/// Un calque sous la souris, l'endroit de son plan qu'elle vise et le grossissement de ce plan.
struct Under<'a> {
    l: &'a Layer,
    lt: f64,
    cam: Cam,
    at: P,
    zoom: f32,
}

/// Calques visibles à cet instant sous un point de l'écran, du plus proche au plus lointain.
fn beneath(p: &Project, time: f64, cam: Cam, at: Pos2) -> impl Iterator<Item = Under<'_>> {
    let s = &p.scenes[0];
    // Dans l'ordre du dessin.
    let all: Vec<&Layer> = s.order(time).into_iter().map(|i| &s.layers[i]).collect();
    all.into_iter().rev().filter_map(move |l| {
        let z = p.lens(s, l, time).filter(|_| l.active_at(time) && !l.is_tool())?;
        Some(Under { l, lt: time, cam, at: z.under(cam.from_screen(at), p.center()), zoom: z.zoom })
    })
}

enum Grab {
    Move { pos: motion_core::Vec2, from: P, area: Box2 },
    /// Coin tiré, le coin opposé reste en place.
    Scale { pos: motion_core::Vec2, scale: motion_core::Vec2, corner: P, fixed: P },
    /// Bord tiré d'une forme ou d'une photo.
    Side { pos: motion_core::Vec2, size: motion_core::Vec2, vertical: bool, edge: P, fixed: P },
    Turn { rot: f32, from: f32, center: P },
    /// Point d'une étiquette, ou objet suivi par un autre calque.
    Dot { id: u64 },
    /// Textes d'une étiquette, tenus par leur milieu.
    Texts { center: P, from: P, area: Box2 },
    /// Coin des textes d'une étiquette, dont le bout du trait reste en place.
    Letters { size: f32, corner: P, fixed: P },
    /// Sous-titre glissé, ou tiré par un coin.
    Words { look: Look, area: Box2, from: P },
    Size { look: Look, center: P, corner: P },
    Pan(Vec2),
    /// La caméra, et où elle était.
    Camera(Pose),
    /// Une partie du corps d'un personnage, prise à cet endroit de son plan.
    Limb(folk::Hold, P),
}

/// Contour d'un calque dans le repère du projet, dans le sens des aiguilles d'une montre.
struct Quad {
    proj: Proj,
    area: Box2,
    pts: [P; 4],
}

fn quad(p: &Project, l: &Layer, t: f64) -> Quad {
    let l = &*resolve(p, l, t);
    let proj = layer_proj(p, l, t);
    // D'une étiquette, on tient les textes ; son point est à part.
    let area = if let Kind::Label(k) = &l.kind { k.grips().1 } else { content_area(l, t) };
    let c = [(area.x0, area.y0), (area.x1, area.y0), (area.x1, area.y1), (area.x0, area.y1)];
    Quad { pts: c.map(|(x, y)| proj.map(x, y)), proj, area }
}

impl Quad {
    fn contains(&self, p: P, margin: f32) -> bool {
        let Some(inv) = self.proj.inverse() else { return false };
        let (x, y) = Proj::unmap(&inv, p.0, p.1);
        let m = margin / self.proj.scale_near(0.0, 0.0).max(1e-3);
        self.area.grow(m).contains(x, y)
    }

    fn bounds(&self) -> Box2 {
        self.area.mapped(&self.proj)
    }

    fn area_center(&self) -> P {
        let c = self.area.center();
        self.proj.map(c.0, c.1)
    }
}

/// Vrai si ce point du projet touche le calque : pour une étiquette, ses textes, son trait ou son point.
fn touches(p: &Project, l: &Layer, t: f64, at: P, margin: f32) -> bool {
    let q = quad(p, l, t);
    if q.contains(at, margin) {
        return true;
    }
    let r = resolve(p, l, t);
    let Kind::Label(k) = &r.kind else { return false };
    let (a, b) = (q.proj.map(0.0, 0.0), q.proj.map(k.arm.x, k.arm.y));
    let near = |c: P| (at.0 - c.0).hypot(at.1 - c.1);
    let u = along(sub(at, a), sub(b, a)).clamp(0.0, 1.0);
    let foot = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
    near(a) < k.grips().0 * q.proj.scale_near(0.0, 0.0) + margin || near(foot) < margin + k.size * 0.05
}

/// Opacité à l'écran : un calque dont l'objet se cache ne se voit pas.
fn seen(p: &Project, l: &Layer, t: f64) -> bool {
    resolve(p, l, t).opacity.at(t) >= 0.02
}

/// Geste qui déplace un calque, commencé en `from`.
fn hold(p: &Project, l: &Layer, t: f64, from: P, margin: f32) -> Grab {
    let q = quad(p, l, t);
    match l.kind {
        Kind::Label(_) if q.contains(from, margin) => Grab::Texts { center: q.area_center(), from, area: q.bounds() },
        Kind::Label(_) => Grab::Dot { id: l.id },
        _ => Grab::Move { pos: l.pos.at(t), from, area: q.bounds() },
    }
}

/// Photo ou vidéo sous ce point de l'écran, hors celles qui remplissent toute l'image :
/// un fichier lâché là prend sa place.
pub fn photo_at(app: &App, at: Pos2) -> Option<u64> {
    let cam = app.stage.view.filter(|c| c.canvas.contains(at))?;
    let p = &app.doc.project;
    let mut all = beneath(p, app.time, cam, at).filter(|u| !u.l.locked);
    let u = all.find(|Under { l, lt, at, .. }| {
        let t = lt - l.start;
        matches!(l.kind, Kind::Image(_) | Kind::Banner(_)) && l.opacity.at(t) >= 0.02 && !covers(p, l, t) && quad(p, l, t).contains(*at, 0.0)
    })?;
    Some(u.l.id)
}

/// Calque qu'accompagnerait un bruitage lâché là, verrouillé ou non. Un décor qui remplit l'image n'arrive pas.
fn heard(p: &Project, time: f64, cam: Cam, at: Pos2) -> Option<u64> {
    let mut all = beneath(p, time, cam, at).filter(|u| seen(p, u.l, u.lt - u.l.start));
    let photo = |l: &Layer| matches!(l.kind, Kind::Image(_));
    all.find(|Under { l, lt, cam, at, zoom }| {
        let t = lt - l.start;
        touches(p, l, t, *at, cam.px(6.0) / zoom) && (photo(l) || !covers(p, l, t))
    })
    .map(|u| u.l.id)
}

/// Le même, depuis un point de l'écran.
pub fn layer_at(app: &App, at: Pos2) -> Option<u64> {
    let cam = app.stage.view.filter(|c| c.canvas.contains(at))?;
    heard(&app.doc.project, app.time, cam, at)
}

/// Calque visé par la souris : le plus proche de nous, les fonds en dernier recours.
fn hit(p: &Project, time: f64, cam: Cam, at: Pos2, px: f32) -> Option<u64> {
    hit_among(p, time, cam, at, px, |_| true)
}

/// Calque visé par un dépôt : un effet réservé aux vidéos trouve celle qui est sous le titre.
fn aimed(p: &Project, time: f64, cam: Cam, at: Pos2, item: Drag) -> Option<u64> {
    let suited = match item {
        Drag::Effect(e) => hit_among(p, time, cam, at, 6.0, |l| e.suits(&l.kind)),
        d if d.is_play() => hit_among(p, time, cam, at, 6.0, |l| matches!(l.kind, Kind::Toon(_))),
        _ => None,
    };
    suited.or_else(|| hit(p, time, cam, at, 6.0))
}

/// Vidéo ou photo à étalonner sous ce point.
pub(super) fn gradable_at(app: &App, cam: Cam, at: Pos2) -> Option<u64> {
    hit_among(&app.doc.project, app.time, cam, at, 0.0, |l| matches!(l.kind, Kind::Image(_)))
}

fn hit_among(p: &Project, time: f64, cam: Cam, at: Pos2, px: f32, ok: impl Fn(&Layer) -> bool) -> Option<u64> {
    let mut back = None;
    for Under { l, lt, cam, at, zoom } in beneath(p, time, cam, at).filter(|u| !u.l.locked && ok(u.l)) {
        if seen(p, l, lt - l.start) && touches(p, l, lt - l.start, at, cam.px(px) / zoom) {
            if !covers(p, l, lt - l.start) {
                return Some(l.id);
            }
            back = back.or(Some(l.id));
        }
    }
    back
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let all = ui.available_rect_before_wrap();
    let bar = Rect::from_min_max(pos2(all.left(), all.bottom() - 44.0), all.max);
    let area = Rect::from_min_max(all.min, pos2(all.right(), bar.top()));
    canvas(app, ui, area);
    ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))), |ui| transport(app, ui));
}

fn canvas(app: &mut App, ui: &mut Ui, area: Rect) {
    let resp = ui.interact(area, Id::unique("scene"), Sense::click_and_drag());
    let p = ui.painter_at(area);
    let (w, h) = (app.doc.project.width as f32, app.doc.project.height as f32);
    let inner = area.shrink(26.0);

    // Zoom à la molette, autour de la souris.
    if let Some(m) = resp.hover_pos() {
        let z = ui.input(|i| i.zoom_delta());
        if z != 1.0 {
            let old = app.stage.zoom;
            app.stage.zoom = (old * z).clamp(0.3, 8.0);
            let c = inner.center() + app.stage.pan;
            app.stage.pan += (m - c) * (1.0 - app.stage.zoom / old);
        } else {
            let s = ui.input(|i| i.smooth_scroll_delta());
            if app.doc.camera().is_some() && app.play.is_none() {
                if s.y != 0.0 {
                    push(app, s.y / 900.0);
                }
            } else if app.stage.zoom > 1.0 {
                app.stage.pan += s;
            }
        }
    }
    let k = (inner.width() / w).min(inner.height() / h).max(0.01) * app.stage.zoom;
    let size = vec2(w * k, h * k);
    let limit = (size / 2.0 + inner.size() / 2.0 - Vec2::splat(60.0)).max(Vec2::ZERO);
    app.stage.pan = app.stage.pan.min(limit).max(-limit);
    let canvas = Rect::from_center_size(inner.center() + app.stage.pan, size);
    app.stage.pixels = (size.x * app.ppp).round() as u32;

    // Image.
    if let Some(img) = app.engine.image() {
        let new = app.stage.shown.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &img));
        if new {
            match &mut app.stage.tex {
                Some(t) => t.set(img.clone(), TextureOptions::LINEAR),
                None => app.stage.tex = Some(ui.ctx().load_texture("apercu", img.clone(), TextureOptions::LINEAR)),
            }
            app.stage.shown = Some(img);
        }
    }
    p.rect_filled(canvas.expand(1.0), 0, Color32::BLACK);
    if app.doc.project.scenes[0].background.mode == FillMode::None {
        checker(&p, canvas, 12.0);
    }
    if let Some(t) = &app.stage.tex {
        p.image(t.id(), canvas, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }

    let cam = Cam { canvas, k, drift: 1.0, plane: None, mag: 1.0, w, h };
    app.stage.view = Some(cam);

    waiting(app, cam, &p);
    if picking(app, ui, &resp, cam, &p) || aiming(app, ui, &resp, cam, &p) || starring(app, ui, &resp, cam, &p) {
        app.stage.grab = None;
        return;
    }
    if drops(app, ui, area, cam, &p) || app.play.is_some() {
        app.stage.grab = None;
        if resp.clicked() && app.play.is_some() {
            app.seek(app.time);
        }
        return;
    }
    if app.color.open {
        return super::color::mask::show(app, ui, &resp, cam, &p);
    }
    if app.doc.camera().is_some() {
        return drive(app, ui, &resp, cam, &p);
    }
    gestures(app, ui, &resp, cam, &p);
}

/// La caméra est choisie : la souris la conduit. Un clic sur un calque le choisit.
fn drive(app: &mut App, ui: &mut Ui, resp: &Response, cam: Cam, p: &Painter) {
    let lt = app.time;
    p.rect_stroke(cam.canvas, 0, Stroke::new(1.5, CAMERA_LIGHT), StrokeKind::Outside);
    if resp.drag_started() {
        app.stage.grab = match () {
            _ if resp.drag_started_by(PointerButton::Middle) => Some(Grab::Pan(app.stage.pan)),
            _ if resp.drag_started_by(PointerButton::Primary) => Some(Grab::Camera(app.doc.pose(lt))),
            _ => None,
        };
    }
    let mut said = None;
    let d = resp.total_drag_delta().unwrap_or_default();
    match app.stage.grab {
        Some(Grab::Pan(from)) if resp.dragged() => app.stage.pan = from + d,
        Some(Grab::Camera(from)) if resp.dragged() && d != Vec2::ZERO => {
            let straight = ui.input(|i| i.modifiers.shift);
            let d = match straight {
                true if d.x.abs() > d.y.abs() => vec2(d.x, 0.0),
                true => vec2(0.0, d.y),
                false => d,
            };
            let to = steer(from, app.stage.tool, d, cam);
            said = Some(match app.stage.tool {
                Tool::Slide => "Glisse".into(),
                Tool::Turn => format!("{:.0}° / {:.0}°", to.pan, to.tilt),
                Tool::Push => format!("{:+.0} %", to.z * 100.0),
            });
            app.steer(to);
        }
        _ => {}
    }
    if resp.drag_stopped() {
        app.stage.grab = None;
    }

    let mouse = ui.ctx().pointer_latest_pos().filter(|m| resp.rect.contains(*m));
    if let (Some(s), Some(m)) = (said, mouse) {
        tag_in(p, m + vec2(0.0, -30.0), cam, &s);
    }
    let under = mouse.and_then(|m| hit(&app.doc.project, app.time, cam, m, 3.0));
    if app.stage.grab.is_none() && mouse.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
        // Le décor n'est pas ce qu'on vise : seul un calque posé devant s'éclaire.
        if let Some((l, own)) = under.and_then(|id| app.doc.scene().layer(id)).and_then(|l| Some((l, cam.on(&app.doc.project, l, lt)?)))
            && !covers(&app.doc.project, l, lt - l.start)
        {
            let c = own.outline(quad(&app.doc.project, l, lt - l.start).pts);
            p.add(Shape::closed_line(c, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7))));
        }
    } else if app.stage.grab.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if resp.clicked()
        && let Some(id) = under
    {
        app.doc.choose(Some(id));
    }
    resp.context_menu(|ui| super::camera::menu(app, ui));
}

/// Nouvelle place de la caméra quand la souris a glissé de `d` points d'écran depuis `from`.
fn steer(from: Pose, tool: Tool, d: Vec2, cam: Cam) -> Pose {
    match tool {
        // L'image suit la souris : la caméra part de l'autre côté.
        Tool::Slide => {
            let k = from.reach() / (cam.k * focal(cam.w, cam.h) * from.zoom);
            from.slid(-d.x * k, -d.y * k)
        }
        Tool::Turn => from.turned(-d.x / cam.canvas.width() * 90.0, d.y / cam.canvas.width() * 90.0),
        Tool::Push => from.pushed(-d.y / cam.canvas.height() * 1.4),
    }
}

/// Avance un peu : un cran de molette.
fn push(app: &mut App, by: f32) {
    let p = app.doc.pose(app.time).pushed(by);
    app.steer(p);
}

/// Dit sur l'image quels fonds sont en train de partir.
fn waiting(app: &App, cam: Cam, p: &Painter) {
    let (d, lt) = (&app.doc.project, app.time);
    let scene = &d.scenes[0];
    for l in scene.layers.iter().filter(|l| l.active_at(lt)) {
        let Kind::Image(i) = &l.kind else { continue };
        if i.cut.mode != CutMode::Auto {
            continue;
        }
        let left = match &i.video {
            None => d.assets.get(&i.asset).filter(|a| !a.mask_done()).map(|_| "Détourage…".into()),
            Some(_) => {
                let f = d.videos.get(&i.asset).and_then(|v| v.people_progress(For::Preview));
                f.map(|f| format!("Détourage… {:.0} %", f * 100.0))
            }
        };
        if let Some(s) = left {
            let Some(own) = cam.on(&app.doc.project, l, lt) else { continue };
            let b = quad(d, l, lt - l.start).bounds();
            let at = own.to_screen(((b.x0 + b.x1) / 2.0, b.y1)) - vec2(0.0, 20.0);
            tag_in(p, at, cam, &s);
        }
    }
    // Ce qu'on stabilise, ce qu'on cherche à garder au milieu, et ce qui s'efface.
    for l in scene.layers.iter().filter(|l| l.active_at(lt)) {
        let Kind::Image(i) = &l.kind else { continue };
        let film = i.video.as_ref().and_then(|_| d.videos.get(&i.asset));
        let photo = d.assets.get(&i.asset).filter(|_| i.video.is_none());
        let mut said = Vec::new();
        if let Some(v) = film.filter(|_| i.steady.is_some()) {
            said.extend(v.sway_progress(For::Preview).map(|f| format!("Stabilisation… {:.0} %", f * 100.0)));
        }
        if let Some(c) = &i.center {
            let late = d.center_progress(l).or(photo.filter(|a| c.marks.is_empty() && !a.has_holes() && !a.mask_done()).map(|_| 0.0));
            match late {
                Some(f) if film.is_some() => said.push(format!("Recherche du sujet… {:.0} %", f * 100.0)),
                Some(_) => said.push("Recherche du sujet…".into()),
                None => {}
            }
        }
        if let Some(w) = i.wipe.as_ref().filter(|w| !w.is_idle()) {
            match film {
                Some(v) => said.extend(v.wipe_progress(For::Preview).map(|f| format!("Effacement… {:.0} %", f * 100.0))),
                None => said.extend(photo.filter(|a| !a.wipe_done(w)).map(|_| "Effacement…".into())),
            }
        }
        if let (false, Some(own)) = (said.is_empty(), cam.on(&app.doc.project, l, lt)) {
            let b = quad(d, l, lt - l.start).bounds();
            // Sous l'image, mais jamais hors de l'écran.
            let y = own.to_screen((0.0, b.y1)).y.min(cam.canvas.bottom()) - 44.0;
            let x = own.to_screen(((b.x0 + b.x1) / 2.0, b.y1)).x;
            tag_in(p, pos2(x, y), cam, &said.join("   •   "));
        }
    }
    // Les objets que des calques sont en train de suivre.
    for l in scene.layers.iter().filter(|l| l.active_at(lt)) {
        let Some(on) = l.follow.as_ref().and_then(|f| follow::carrier(scene, f, lt)) else { continue };
        let Some(v) = app.doc.video_of(on) else { continue };
        let Some(at) = tie::dot(d, l, lt - l.start).zip(cam.on(&app.doc.project, l, lt)).map(|(at, c)| c.to_screen(at)) else { continue };
        let own = app.doc.sel == Some(l.id) && app.play.is_none() && app.stage.grab.is_none();
        let s = match v.paths_progress(For::Preview) {
            Some(f) => format!("Suivi… {:.0} %", f * 100.0),
            None if own && !seen(d, l, lt - l.start) => "Objet caché ici : glisse le point pour le replacer".into(),
            None => continue,
        };
        tag_in(p, at + vec2(0.0, 28.0), cam, &s);
    }
}

/// Loupe à côté de la souris : ce qu'il y a sous elle, en plus gros.
fn loupe(app: &App, p: &Painter, cam: Cam, at: Pos2) {
    let Some(t) = &app.stage.tex else { return };
    const SIDE: f32 = 108.0;
    let half = SIDE / 2.0 / 4.0;
    let area = p.clip_rect().shrink(6.0);
    let mut c = at + vec2(84.0, -84.0);
    if c.x + SIDE / 2.0 > area.right() {
        c.x = at.x - 84.0;
    }
    if c.y - SIDE / 2.0 < area.top() {
        c.y = at.y + 84.0;
    }
    let r = Rect::from_center_size(c, Vec2::splat(SIDE));
    let uv = |q: Pos2| ((q - cam.canvas.min) / cam.canvas.size()).to_pos2();
    let part = Rect::from_min_max(uv(at - Vec2::splat(half)), uv(at + Vec2::splat(half)));
    p.rect_filled(r, 0, Color32::BLACK);
    p.image(t.id(), r, part, Color32::WHITE);
    p.rect_stroke(r, 0, Stroke::new(2.0, LIME), StrokeKind::Outside);
    for d in [vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(-1.0, 0.0), vec2(0.0, -1.0)] {
        p.line_segment([c + d * 5.0, c + d * 16.0], Stroke::new(1.5, LIME));
    }
}

/// Choix de l'objet à suivre : un clic dessus y pose le point. Vrai tant qu'on choisit.
fn aiming(app: &mut App, ui: &Ui, resp: &Response, cam: Cam, p: &Painter) -> bool {
    let Some(id) = app.stage.aim else { return false };
    let lt = app.time;
    if app.doc.sel != Some(id) || app.play.is_some() || app.doc.layer().is_none_or(|l| !l.active_at(lt)) {
        app.stage.aim = None;
        return false;
    }
    frame_hint(p, cam.canvas, "Clique sur l'objet à suivre");
    let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| resp.rect.contains(*m)) else { return true };
    let at = cam.from_screen(m);
    if app.doc.ground(id, at, lt).is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        loupe(app, p, cam, m);
    }
    if resp.clicked() || resp.drag_started() {
        app.stage.aim = None;
        let at = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(m) } else { m };
        app.tie(id, cam.from_screen(at));
    }
    true
}

/// Choix du sujet à garder au milieu : l'image se montre en entier, un clic dessus suffit. Vrai tant qu'on choisit.
fn starring(app: &mut App, ui: &Ui, resp: &Response, cam: Cam, p: &Painter) -> bool {
    let Some((id, fix)) = app.stage.star else { return false };
    let lt = app.time;
    if app.doc.sel != Some(id) || app.play.is_some() || app.doc.layer().is_none_or(|l| !l.active_at(lt)) {
        app.stage.star = None;
        return false;
    }
    frame_hint(p, cam.canvas, if fix { "Clique sur ton sujet, là où il est maintenant" } else { "Clique sur ce qui doit rester au milieu" });
    let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| resp.rect.contains(*m)) else { return true };
    // Rien ne penche ni ne s'éloigne pendant ce choix.
    let own = Cam { drift: 1.0, plane: None, mag: 1.0, ..cam };
    let hit = |m: Pos2| app.doc.subject_at(id, own.from_screen(m), lt);
    if hit(m).is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        loupe(app, p, cam, m);
    }
    if resp.clicked() || resp.drag_started() {
        let at = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).unwrap_or(m) } else { m };
        // Un clic à côté de l'image ne choisit rien.
        if let Some(mark) = hit(at) {
            app.stage.star = None;
            app.star(id, mark, fix);
        }
    }
    true
}

/// Pipette : la couleur sous la souris devient celle du fond à retirer. Vrai tant qu'on choisit.
fn picking(app: &mut App, ui: &Ui, resp: &Response, cam: Cam, p: &Painter) -> bool {
    let Some(id) = app.stage.pick else { return false };
    let lt = app.time;
    let key = |l: &&Layer| matches!(&l.kind, Kind::Image(i) if i.cut.mode == CutMode::Key);
    let Some(l) = app.doc.scene().layer(id).filter(key).filter(|l| app.doc.sel == Some(id) && l.active_at(lt)) else {
        app.stage.pick = None;
        return false;
    };
    let Some(cam) = cam.on(&app.doc.project, l, lt) else { return true };
    let q = quad(&app.doc.project, l, lt - l.start);
    p.add(Shape::closed_line(cam.outline(q.pts), Stroke::new(1.5, LIME)));
    let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| resp.rect.contains(*m)) else { return true };
    let at = cam.from_screen(m);
    let color = q.proj.inverse().filter(|_| q.contains(at, 0.0)).and_then(|inv| {
        let (x, y) = Proj::unmap(&inv, at.0, at.1);
        let size = app.doc.media_of(l)?.size();
        let (u, v) = motion_core::scene::picture_at(l, lt - l.start, size, (x, y))?;
        let (u, v) = follow::original(&app.doc.project, l, lt - l.start, (u, v));
        app.doc.source_color(l, lt, u, v)
    });
    if let Some(c) = color {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let r = Rect::from_min_size(m + vec2(16.0, -46.0), Vec2::splat(34.0));
        p.rect(r, 8, c32(c), Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
    }
    if resp.clicked() || resp.drag_started() {
        // Un clic à côté referme la pipette sans rien changer.
        app.stage.pick = None;
        if let (Some(c), Some(Kind::Image(i))) = (color, app.doc.layer_mut().map(|l| &mut l.kind)) {
            i.cut.key = c;
        }
    }
    true
}

/// Dépôt depuis la bibliothèque. Renvoie vrai tant qu'un objet survole l'image.
fn drops(app: &mut App, ui: &Ui, area: Rect, cam: Cam, p: &Painter) -> bool {
    let ok = |_: &Drag| true;
    let Some((item, at)) = hovering(ui, area) else {
        return files(app, ui, cam, p);
    };
    let lt = app.time;
    let at_p = cam.from_screen(at);
    if item.is_sound() {
        let target = layer_at(app, at);
        let on = target.map(Hook::Enter);
        match target.and_then(|id| app.doc.project.layer(id)) {
            Some(l) => aim(app, cam, p, l, &capital(&app.hook_name(on.unwrap()))),
            None => frame_hint(p, cam.canvas, "À la tête de lecture"),
        }
        if dropped(ui, area, ok).is_some() {
            app.sound_item(item, Then::Put(on, app.time));
        }
        return true;
    }
    let target = aimed(&app.doc.project, app.time, cam, at, item);
    if item.targets_layer() {
        match target.and_then(|id| app.doc.project.layer(id)) {
            Some(l) => aim(app, cam, p, l, &l.name),
            None => frame_hint(p, cam.canvas, "Vise un calque"),
        }
    } else if matches!(item, Drag::Camera(_)) {
        frame_hint(p, cam.canvas, &item.label());
    } else if let Drag::Pass(_) = item {
        let to = app.doc.near_cut(app.time).map_or(NO_CUT.into(), |t| capital(&joint_name(t)));
        frame_hint(p, cam.canvas, &to);
    } else if let Drag::Template(i) = item {
        frame_hint(p, cam.canvas, if templates::ALL[i].group == templates::ON_FILM && app.doc.project.on_film(lt) { "Poser sur la vidéo" } else { "Poser à la tête de lecture" });
    } else if let Drag::Model(_) = item {
        frame_hint(p, cam.canvas, "Poser à la tête de lecture");
    } else {
        p.rect_stroke(cam.canvas, 0, Stroke::new(2.5, LIME), StrokeKind::Outside);
    }
    if item == Drag::Element(Element::Label) && app.doc.ground(0, at_p, lt).is_some() {
        loupe(app, p, cam, at);
        tag_in(p, at + vec2(0.0, 60.0), cam, "L'étiquette suivra cet objet");
    }
    if let Some((item, _)) = dropped(ui, area, ok) {
        match item {
            Drag::Element(e) => {
                let pos = cam.canvas.contains(at).then_some(v2(at_p.0.round(), at_p.1.round()));
                app.insert(e, pos);
            }
            Drag::Folk(id) => app.add_person(id, cam.canvas.contains(at).then_some(v2(at_p.0.round(), at_p.1.round()))),
            Drag::Template(_) | Drag::Model(_) | Drag::Camera(_) | Drag::Pass(_) => app.use_item(item),
            _ => match target {
                Some(id) => app.drop_on(id, item),
                None => app.fail("Dépose l'effet sur un calque : un texte, une forme, une photo…"),
            },
        }
    }
    true
}

/// Montre le calque visé, avec une étiquette.
fn aim(app: &App, cam: Cam, p: &Painter, l: &Layer, s: &str) {
    let d = &app.doc.project;
    let lt = app.time;
    let Some(cam) = cam.on(d, l, lt) else { return };
    let pts = cam.outline(quad(&app.doc.project, l, lt - l.start).pts);
    let Some(top) = pts.iter().copied().min_by(|a, b| a.y.total_cmp(&b.y)) else { return };
    p.add(Shape::convex_polygon(pts, LIME.gamma_multiply(0.18), Stroke::new(2.5, LIME)));
    tag(p, top - vec2(0.0, 16.0), s);
}

/// Fichier tenu au-dessus de la fenêtre : dit où il ira.
fn files(app: &App, ui: &Ui, cam: Cam, p: &Painter) -> bool {
    let list = ui.input(|i| i.raw.hovered_files.clone());
    let Some(f) = list.first() else { return false };
    let path = f.path.clone().unwrap_or_default();
    // Windows ne dit rien de la souris pendant ce geste : on regarde de nous-mêmes.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    let over = file_pos(ui.ctx()).filter(|_| !is_project(&path) && !is_model(&path)).and_then(|at| app.timeline.spot(at));
    if app.over_mine(ui.ctx()) || over.is_some() {
        return true;
    }
    if let Some(l) = file_pos(ui.ctx()).filter(|_| is_sound(&path)).and_then(|at| layer_at(app, at)) {
        if let Some(l) = app.doc.project.layer(l) {
            aim(app, cam, p, l, &format!("Attacher ce bruitage à « {} »", l.name));
        }
        return true;
    }
    let pours = app.doc.travels() && !is_sound(&path) && !is_project(&path) && !is_model(&path);
    let alone = list.len() == 1 && !path.is_dir() && (is_video(&path) || pours);
    let over = file_pos(ui.ctx()).filter(|_| alone).and_then(|at| photo_at(app, at));
    match over.and_then(|id| app.doc.project.layer(id)) {
        Some(l) => aim(app, cam, p, l, &format!("Remplacer « {} »", l.name)),
        None => {
            let what = match () {
                _ if pours && (list.len() > 1 || path.is_dir()) => "Lâche tout ici : les cartes se placent seules",
                _ if pours => "Lâche ici pour l'ajouter à la traversée",
                _ if is_video(&path) => "Lâche la vidéo ici",
                _ if is_sound(&path) => "Lâche le son ici",
                _ if is_model(&path) => "Lâche ici : il ira dans « Mes modèles »",
                _ if is_project(&path) => "Lâche ici pour ouvrir ce projet",
                _ => "Lâche l'image ici",
            };
            frame_hint(p, cam.canvas, what);
        }
    }
    true
}

pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

pub(super) fn tag(p: &Painter, at: Pos2, s: &str) {
    bubble(p, at, s, Rect::EVERYTHING);
}

/// La même, gardée dans l'image.
fn tag_in(p: &Painter, at: Pos2, cam: Cam, s: &str) {
    bubble(p, at, s, cam.canvas);
}

fn bubble(p: &Painter, at: Pos2, s: &str, room: Rect) {
    let s: String = s.chars().take(56).collect();
    let g = p.layout_no_wrap(s, FontId::new(12.0, bold()), DARK);
    let r = Rect::from_center_size(at, g.size() + vec2(14.0, 6.0));
    let half = (r.size() / 2.0).min(room.size() / 2.0);
    let r = Rect::from_center_size(at.min(room.max - half).max(room.min + half), r.size());
    p.rect_filled(r, 5, LIME);
    p.galley(r.min + vec2(7.0, 3.0), g, DARK);
}

pub(super) fn frame_hint(p: &Painter, r: Rect, s: &str) {
    p.rect_stroke(r, 0, Stroke::new(2.0, LIME), StrokeKind::Outside);
    tag(p, r.center_top() + vec2(0.0, 24.0), s);
}

fn mid(a: P, b: P) -> P {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

/// Part de `v` le long de `axis`, 1 = même longueur.
fn along(v: P, axis: P) -> f32 {
    (v.0 * axis.0 + v.1 * axis.1) / (axis.0 * axis.0 + axis.1 * axis.1).max(1e-6)
}

fn gestures(app: &mut App, ui: &mut Ui, resp: &Response, cam: Cam, p: &Painter) {
    let lt = app.time;
    // Tant qu'un geste n'a pas commencé, c'est l'endroit où l'on a appuyé qui compte :
    // une souris rapide a déjà quitté la poignée quand le geste est reconnu.
    let down = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_down()));
    let mouse = down.filter(|_| app.stage.grab.is_none()).or(ui.ctx().pointer_latest_pos());
    let mouse = mouse.filter(|m| resp.rect.contains(*m));
    let shift = ui.input(|i| i.modifiers.shift);

    // Contour et poignées du calque choisi.
    let whole = cam;
    let sel = app.doc.layer().filter(|l| l.active_at(lt) && !l.is_tool()).and_then(|l| Some((l.clone(), cam.on(&app.doc.project, l, lt)?)));
    // La souris tient un calque dans son plan à lui, même quand la caméra le grossit.
    let cam = sel.as_ref().map_or(whole, |s| s.1);
    let sel = sel.map(|s| s.0);
    for id in app.doc.flock().into_iter().filter(|id| Some(*id) != app.doc.sel) {
        let p_ = &app.doc.project;
        let Some(l) = p_.layer(id).filter(|l| !l.is_tool()) else { continue };
        let at = lt;
        if l.active_at(at) && let Some(own) = whole.on(p_, l, at) {
            p.add(Shape::closed_line(own.outline(quad(p_, l, at - l.start).pts), Stroke::new(1.5, LIME.gamma_multiply(0.75))));
        }
    }
    let mut over: Option<Grab> = None;
    let mut cursor = CursorIcon::Default;
    if let Some(l) = &sel {
        let t = lt - l.start;
        let q = quad(&app.doc.project, l, t);
        let c = q.pts.map(|x| cam.to_screen(x));
        let shown = seen(&app.doc.project, l, t);
        let tag = matches!(l.kind, Kind::Label(_));
        if shown {
            p.add(Shape::closed_line(cam.outline(q.pts), Stroke::new(1.5, LIME)));
        }
        if !l.locked && cam.faces(q.pts) {
            let near = |a: Pos2, r: f32| mouse.is_some_and(|m| m.distance(a) < r);
            // Un calque accroché compte sa position depuis l'objet : à l'écran, on part de l'endroit où il est.
            let (pos, scale) = (resolve(&app.doc.project, l, t).pos.at(t), l.scale.at(t));
            let dot = |at: Pos2, hot: bool| {
                p.circle(at, if hot { 7.0 } else { 5.5 }, Color32::WHITE, Stroke::new(2.0, LIME.lerp_to_gamma(DARK, 0.35)));
            };
            // Poignée de rotation, au-dessus du bord supérieur.
            if !tag {
                let top = c[0] + (c[1] - c[0]) / 2.0;
                let up = (c[0] - c[3]).normalized();
                let turn = top + if up.is_finite() { up } else { vec2(0.0, -1.0) } * 26.0;
                p.line_segment([top, turn], Stroke::new(1.5, LIME));
                let hot = near(turn, 11.0);
                dot(turn, hot);
                let center = q.proj.map(0.0, 0.0);
                if let Some(m) = mouse.filter(|_| hot) {
                    let v = sub(cam.from_screen(m), center);
                    over = Some(Grab::Turn { rot: l.rot.at(t), from: v.1.atan2(v.0).to_degrees(), center });
                    cursor = CursorIcon::Alias;
                }
            }
            // Bords : uniquement là où largeur et hauteur ont un sens.
            let size = match &l.kind {
                Kind::Shape(s) => Some(s.size.at(t)),
                Kind::Image(i) => Some(i.size.at(t)),
                _ => None,
            };
            if let Some(size) = size {
                for i in 0..4 {
                    let edge = mid(q.pts[i], q.pts[(i + 1) % 4]);
                    let at = cam.to_screen(edge);
                    let long = c[i].distance(c[(i + 1) % 4]);
                    if long < 34.0 {
                        continue;
                    }
                    let hot = near(at, 9.0);
                    p.circle(at, if hot { 5.5 } else { 4.0 }, LIME, Stroke::new(1.0, DARK));
                    if hot {
                        let fixed = mid(q.pts[(i + 2) % 4], q.pts[(i + 3) % 4]);
                        over = Some(Grab::Side { pos, size, vertical: i % 2 == 0, edge, fixed });
                        cursor = if i % 2 == 0 { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal };
                    }
                }
            }
            for i in (0..4).filter(|_| shown || !tag) {
                let hot = near(c[i], 11.0);
                dot(c[i], hot);
                if hot {
                    let (corner, fixed) = (q.pts[i], q.pts[(i + 2) % 4]);
                    over = Some(match &l.kind {
                        Kind::Label(k) => Grab::Letters { size: k.size, corner, fixed },
                        _ => Grab::Scale { pos, scale, corner, fixed },
                    });
                    cursor = if i % 2 == 0 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw };
                }
            }
            if over.is_none()
                && let Some(m) = mouse
                && !covers(&app.doc.project, l, t)
                && q.contains(cam.from_screen(m), cam.px(2.0))
            {
                over = Some(hold(&app.doc.project, l, t, cam.from_screen(m), 0.0));
                cursor = CursorIcon::Move;
            }
            // Le squelette d'un personnage.
            if let Some(all) = folk::grips(l, t).filter(|_| app.stage.rig && shown) {
                let held = match &app.stage.grab {
                    Some(Grab::Limb(h, _)) => Some(h.part),
                    _ => None,
                };
                let spots = all.map(|(part, at)| (part, cam.to_screen(q.proj.map(at[0], at[1]))));
                let close = spots.iter().filter(|s| near(s.1, 11.0)).min_by(|a, b| {
                    let far = |s: &Pos2| mouse.map_or(0.0, |m| m.distance(*s));
                    far(&a.1).total_cmp(&far(&b.1))
                });
                let close = held.or(close.map(|s| s.0));
                for (part, at) in spots {
                    use motion_core::toon::Part;
                    let hot = close == Some(part);
                    let r = if matches!(part, Part::Elbow(_) | Part::Chest) { 4.5 } else { 6.0 } + if hot { 1.5 } else { 0.0 };
                    let c = if hot { LIME } else { CAMERA_LIGHT };
                    if part == Part::Whole {
                        p.rect(Rect::from_center_size(at, vec2(r * 3.2, r * 1.6)), 3, c, Stroke::new(1.5, DARK), StrokeKind::Outside);
                    } else {
                        p.circle(at, r, c, Stroke::new(1.5, DARK));
                    }
                    if hot && held.is_none() && let Some(props) = crate::folk::toon(l) {
                        tag_in(p, at + vec2(0.0, -24.0), cam, folk::tip(part));
                        if let Some((inv, m)) = q.proj.inverse().zip(mouse) {
                            let m = cam.from_screen(m);
                            over = Some(Grab::Limb(folk::Hold { part, from: props.stance(t as f32) }, Proj::unmap(&inv, m.0, m.1)));
                            cursor = CursorIcon::Grab;
                        }
                    }
                }
            }
            // Le point, sur l'objet : par-dessus tout le reste.
            if let Some(at) = tie::dot(&app.doc.project, l, t).map(|d| cam.to_screen(d)) {
                let held = matches!(app.stage.grab, Some(Grab::Dot { .. }));
                let hot = near(at, 13.0) || held;
                if !tag && !held {
                    p.line_segment([at, cam.to_screen(q.area_center())], Stroke::new(1.0, LIME.gamma_multiply(0.6)));
                }
                if held {
                    p.circle_stroke(at, 3.0, Stroke::new(1.5, LIME));
                } else {
                    p.circle_stroke(at, 10.0, Stroke::new(if hot { 3.5 } else { 2.5 }, LIME));
                    p.circle_filled(at, 3.0, LIME);
                }
                if hot {
                    over = Some(Grab::Dot { id: l.id });
                    cursor = CursorIcon::Grab;
                }
            }
        }
    }

    // Le sous-titre passe par-dessus tous les calques, et la caméra de la scène ne le touche pas.
    let still = Cam { drift: 1.0, ..whole };
    let words = motion_core::captions::area(&app.doc.project, app.time);
    let words = words.filter(|_| app.doc.project.captions.as_ref().is_some_and(|t| !t.locked));
    if let (Some((s, b)), Some(look)) = (&words, words.as_ref().and_then(|w| app.doc.project.look_of(w.0.id))) {
        let r = Rect::from_min_max(still.to_screen((b.x0, b.y0)), still.to_screen((b.x1, b.y1))).expand(5.0);
        let inside = mouse.is_some_and(|m| r.contains(m));
        let free = over.is_none() && app.stage.grab.is_none();
        if app.doc.sel == Some(s.id) {
            p.rect_stroke(r, 2, Stroke::new(1.5, LIME), StrokeKind::Middle);
            for (i, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().enumerate() {
                let hot = free && mouse.is_some_and(|m| m.distance(c) < 11.0);
                p.circle(c, if hot { 7.0 } else { 5.5 }, Color32::WHITE, Stroke::new(2.0, LIME.lerp_to_gamma(DARK, 0.35)));
                if hot {
                    over = Some(Grab::Size { look: look.clone(), center: b.center(), corner: still.from_screen(c) });
                    cursor = if i % 2 == 0 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw };
                }
            }
        } else if inside && free {
            p.rect_stroke(r, 2, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7)), StrokeKind::Middle);
        }
        if over.is_none()
            && let Some(m) = mouse.filter(|_| inside)
        {
            over = Some(Grab::Words { look: look.clone(), area: *b, from: still.from_screen(m) });
            cursor = CursorIcon::Move;
        }
    }
    let on_words = matches!(over, Some(Grab::Words { .. } | Grab::Size { .. }));
    let words = words.filter(|_| on_words).map(|w| w.0);

    // Survol d'un autre calque.
    let under = mouse.and_then(|m| hit(&app.doc.project, app.time, whole, m, 3.0));
    let under = if on_words { words.as_ref().map(|s| s.id) } else { under };
    if over.is_none()
        && app.stage.grab.is_none()
        && let Some(l) = under.and_then(|id| app.doc.project.layer(id))
        && app.doc.sel != under
        && let Some(own) = whole.on(&app.doc.project, l, lt)
    {
        let c = own.outline(quad(&app.doc.project, l, lt - l.start).pts);
        p.add(Shape::closed_line(c, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7))));
        cursor = CursorIcon::PointingHand;
    }
    if mouse.is_some() && cursor != CursorIcon::Default && app.stage.grab.is_none() {
        ui.ctx().set_cursor_icon(cursor);
    }

    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).or(mouse);
        app.stage.grab = if resp.drag_started_by(PointerButton::Middle) {
            Some(Grab::Pan(app.stage.pan))
        } else if !resp.drag_started_by(PointerButton::Primary) {
            None
        } else if over.is_some() {
            words.iter().for_each(|s| app.doc.pick(s));
            over
        } else if let Some(m) = press {
            // Un seul geste suffit pour choisir un calque et le déplacer, ou pour en emmener plusieurs.
            match hit(&app.doc.project, app.time, whole, m, 3.0) {
                Some(id) if app.doc.crowd() && app.doc.has(id) => app.doc.lead(id),
                other => app.doc.choose_seen(other),
            }
            let (whole, lt) = (whole, app.time);
            app.doc.layer().and_then(|l| {
                let own = whole.on(&app.doc.project, l, lt)?;
                Some(hold(&app.doc.project, l, lt - l.start, own.from_screen(m), own.px(3.0)))
            })
        } else {
            None
        };
    }
    if resp.drag_started() {
        app.stage.flock = app.doc.followers_of_hand(app.time);
    }
    if resp.dragged()
        && let Some(m) = mouse.or(ui.ctx().pointer_latest_pos())
        && !place_words(app, still, still.from_screen(m), shift, p)
    {
        // Le calque a pu être choisi par ce geste.
        let (whole, lt) = (whole, app.time);
        let own = app.doc.layer().and_then(|l| whole.on(&app.doc.project, l, lt)).unwrap_or(whole);
        drag(app, resp, own, own.from_screen(m), lt, shift, p);
    }
    if resp.drag_stopped() {
        app.stage.grab = None;
    }
    let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    if resp.clicked() && adding {
        under.iter().for_each(|id| app.doc.toggle(*id));
    } else if resp.clicked() || resp.secondary_clicked() && !under.is_some_and(|id| app.doc.has(id)) {
        app.doc.choose_seen(under);
        words.iter().for_each(|s| app.doc.pick(s));
    }
    if let Some(s) = words.filter(|_| resp.double_clicked()) {
        app.edit_caption(&s, None);
    }
    if let Some(id) = app.doc.layer().filter(|l| resp.double_clicked() && l.block().is_some()).map(|l| l.id) {
        let row = |l: &Layer, m| l.list_row(whole.on(&app.doc.project, l, app.time)?.from_screen(m), app.time - l.start);
        app.focus_row = mouse.and_then(|m| row(app.doc.layer()?, m));
        return app.open_block(id);
    }
    if resp.double_clicked() && app.doc.layer().is_some_and(|l| matches!(l.kind, Kind::Text(_) | Kind::Label(_) | Kind::Banner(_))) {
        app.focus_text = true;
    }
    if app.doc.caption().is_some() {
        resp.context_menu(|ui| captions::menu(app, ui));
    } else if app.doc.sel.is_some() {
        resp.context_menu(|ui| layer_menu(app, ui));
    }
}

/// Déplace ou agrandit le sous-titre tenu. Faux si c'est autre chose qu'on tient.
fn place_words(app: &mut App, cam: Cam, at: P, free: bool, p: &Painter) -> bool {
    let project = &app.doc.project;
    let look = match &app.stage.grab {
        Some(Grab::Words { look, area, from }) => {
            let mut d = sub(at, *from);
            let off = area.center().0 + d.0 - cam.w / 2.0;
            if !free && off.abs() < cam.px(7.0) {
                d.0 -= off;
                p.line_segment([cam.to_screen((cam.w / 2.0, 0.0)), cam.to_screen((cam.w / 2.0, cam.h))], Stroke::new(1.5, PINK));
            }
            let mut new = look.clone();
            new.shift(project, *area, d.0, d.1);
            // Sa hauteur prévue l'attire aussi.
            let usual = Look::new(look.style, project.width, project.height).y;
            if !free && (new.y - usual).abs() < 0.012 {
                new.y = usual;
            }
            new
        }
        Some(Grab::Size { look, center, corner }) => {
            let far = |q: P| sub(q, *center).0.hypot(sub(q, *center).1);
            let size = (look.size * far(at) / far(*corner).max(1.0)).within(*SIZES.start(), *SIZES.end());
            tag(p, cam.to_screen(at) + vec2(0.0, -26.0), &format!("{:.1} %", size * 100.0).replace('.', ","));
            Look { size, ..look.clone() }
        }
        _ => return false,
    };
    app.doc.set_look(look);
    true
}

/// Lignes d'aimantation : bords et centre de l'image, centres des autres calques.
fn snap(app: &App, lt: f64, area: Box2, d: P, cam: Cam) -> (P, Vec<(bool, f32)>) {
    let tol = cam.px(7.0);
    let (w, h) = (app.doc.project.width as f32, app.doc.project.height as f32);
    let (mut xs, mut ys) = (vec![0.0, w / 2.0, w], vec![0.0, h / 2.0, h]);
    // En profondeur, un bord ou un voisin n'est pas à la même distance : seul le milieu a un sens.
    if !cam.is_flat() || app.doc.travels() && app.doc.layer().is_some_and(|l| app.doc.scene().depth_of(l).is_some()) {
        (xs, ys) = (vec![w / 2.0], vec![h / 2.0]);
    }
    let deep = xs.len() == 1;
    let flat = |l: &&Layer| !deep && !l.is_whole() && !(app.doc.travels() && app.doc.scene().depth_of(l).is_some());
    for l in app.doc.scene().layers.iter().filter(|l| l.active_at(lt) && Some(l.id) != app.doc.sel).filter(flat) {
        let q = quad(&app.doc.project, l, lt - l.start);
        if !covers(&app.doc.project, l, lt - l.start) {
            let c = q.bounds().center();
            xs.push(c.0);
            ys.push(c.1);
        }
    }
    let best = |own: [f32; 3], to: &[f32]| {
        let mut b: Option<(f32, f32)> = None;
        for o in own {
            for t in to {
                let e = t - o;
                if e.abs() < tol && b.is_none_or(|(x, _)| e.abs() < x.abs()) {
                    b = Some((e, *t));
                }
            }
        }
        b
    };
    let (cx, cy) = area.center();
    let bx = best([cx + d.0, area.x0 + d.0, area.x1 + d.0], &xs);
    let by = best([cy + d.1, area.y0 + d.1, area.y1 + d.1], &ys);
    let mut lines = Vec::new();
    let mut out = d;
    if let Some((e, x)) = bx {
        out.0 += e;
        lines.push((true, x));
    }
    if let Some((e, y)) = by {
        out.1 += e;
        lines.push((false, y));
    }
    (out, lines)
}

fn drag(app: &mut App, resp: &Response, cam: Cam, at: P, lt: f64, free: bool, p: &Painter) {
    let rec = app.rec;
    let Some(g) = &app.stage.grab else { return };
    if let Grab::Pan(from) = g {
        let from = *from;
        app.stage.pan = from + resp.total_drag_delta().unwrap_or_default();
        return;
    }
    if let Grab::Limb(h, from) = g {
        let (h, from) = (*h, *from);
        let Some(l) = app.doc.layer().filter(|l| !l.locked) else { return };
        let t = lt - l.start;
        let Some(inv) = layer_proj(&app.doc.project, l, t).inverse() else { return };
        let now = Proj::unmap(&inv, at.0, at.1);
        if let Some(props) = app.doc.layer_mut().and_then(crate::folk::toon_mut) {
            let to = props.pull(&h.from, h.part, [now.0 - from.0, now.1 - from.1]);
            *props.seize(t as f32) = to;
        }
        return;
    }
    let mut lines = Vec::new();
    // Tout est calculé depuis l'état de départ : aucune erreur ne s'accumule pendant le geste.
    enum Set {
        Pos(motion_core::Vec2),
        Scale(motion_core::Vec2, motion_core::Vec2),
        Size(motion_core::Vec2, motion_core::Vec2),
        Rot(f32),
        Dot,
        Texts(P),
        Letters(f32),
    }
    let round = |v: f32| (v * 10.0).round() / 10.0;
    let set = match g {
        Grab::Move { pos, from, area } => {
            let mut d = sub(at, *from);
            if !free {
                (d, lines) = snap(app, lt, *area, d, cam);
            }
            let to = v2(round(pos.x + d.0), round(pos.y + d.1));
            for (id, p) in &app.stage.flock {
                let (to, lt) = (v2(p.x + to.x - pos.x, p.y + to.y - pos.y), app.time);
                app.doc.place(*id, to, lt, rec);
            }
            Set::Pos(to)
        }
        Grab::Scale { pos, scale, corner, fixed } => {
            let r = along(sub(at, *fixed), sub(*corner, *fixed)).max(0.02);
            let place = |v: f32, o: f32| o + (v - o) * r;
            Set::Scale(v2(place(pos.x, fixed.0), place(pos.y, fixed.1)), v2(scale.x * r, scale.y * r))
        }
        Grab::Side { pos, size, vertical, edge, fixed } => {
            let axis = sub(*edge, *fixed);
            let r = along(sub(at, *fixed), axis).max(0.01);
            let z = if *vertical { v2(size.x, size.y * r) } else { v2(size.x * r, size.y) };
            let shift = (r - 1.0) / 2.0;
            Set::Size(v2(pos.x + axis.0 * shift, pos.y + axis.1 * shift), v2(round(z.x), round(z.y)))
        }
        Grab::Turn { rot, from, center } => {
            let v = sub(at, *center);
            let mut a = rot + v.1.atan2(v.0).to_degrees() - from;
            a = (a + 180.0).rem_euclid(360.0) - 180.0;
            let step = (a / 15.0).round() * 15.0;
            let right = (a / 90.0).round() * 90.0;
            if free {
                a = step;
            } else if (a - right).abs() < 2.5 {
                a = right;
            }
            Set::Rot(round(a))
        }
        Grab::Dot { .. } => Set::Dot,
        Grab::Texts { center, from, area } => {
            let mut d = sub(at, *from);
            if !free {
                (d, lines) = snap(app, lt, *area, d, cam);
            }
            Set::Texts((center.0 + d.0, center.1 + d.1))
        }
        Grab::Letters { size, corner, fixed } => {
            Set::Letters(round(size * along(sub(at, *fixed), sub(*corner, *fixed)).max(0.05)).max(8.0))
        }
        Grab::Pan(_) | Grab::Camera(_) | Grab::Limb(..) | Grab::Words { .. } | Grab::Size { .. } => return,
    };
    for (vertical, v) in lines {
        let (a, b) = if vertical { ((v, 0.0), (v, cam.h)) } else { ((0.0, v), (cam.w, v)) };
        p.line_segment([cam.to_screen(a), cam.to_screen(b)], Stroke::new(1.5, PINK));
    }
    let Some(id) = app.doc.layer().filter(|l| !l.locked).map(|l| l.id) else { return };
    match set {
        Set::Dot => {
            app.doc.aim(id, at, lt);
            if let Some(m) = resp.interact_pointer_pos() {
                loupe(app, p, cam, m);
            }
            return;
        }
        Set::Texts(c) => return app.doc.slide(id, c, lt),
        Set::Letters(size) => {
            // Le bout du trait et les textes grandissent ensemble : le milieu glisse avec eux.
            if let Some(Kind::Label(k)) = app.doc.layer_mut().map(|l| &mut l.kind) {
                k.size = size;
            }
            return;
        }
        _ => {}
    }
    // Position comptée depuis l'objet, pour un calque accroché.
    let base = app.doc.layer().and_then(|l| follow::anchor(&app.doc.project, l, lt - l.start)).map_or(v2(0.0, 0.0), |a| a.at);
    let own = |p: motion_core::Vec2| v2(p.x - base.x, p.y - base.y);
    let l = app.doc.layer_mut().unwrap();
    let t = lt - l.start;
    match set {
        Set::Pos(v) => l.pos.set(t, v, rec),
        Set::Scale(pos, s) => {
            l.pos.set(t, own(pos), rec);
            l.scale.set(t, s, rec);
        }
        Set::Size(pos, z) => {
            l.pos.set(t, own(pos), rec);
            match &mut l.kind {
                Kind::Shape(s) => s.size.set(t, z, rec),
                Kind::Image(i) => i.size.set(t, z, rec),
                _ => {}
            }
        }
        Set::Rot(a) => {
            l.rot.set(t, a, rec);
            let at = resp.hover_pos().unwrap_or(resp.rect.center());
            tag(p, at + vec2(0.0, -26.0), &format!("{a:.0}°"));
        }
        _ => {}
    }
}

/// Menu du clic droit sur un calque, commun à l'image et à la timeline.
pub fn layer_menu(app: &mut App, ui: &mut Ui) {
    if app.doc.crowd() {
        return group::menu(app, ui);
    }
    if app.doc.layer().is_some_and(|l| matches!(l.kind, Kind::Camera(_))) {
        return super::camera::menu(app, ui);
    }
    let link = group::link_act(app);
    ui.set_min_width(170.0);
    let Some(id) = app.doc.sel else { return };
    let t = app.time;
    let ctx = ui.ctx().clone();
    let take = app.doc.layer().and_then(|l| l.take()).cloned();
    let (shown, locked) = app.doc.layer().map_or((true, false), |l| (l.visible, l.locked));
    let asset = app.doc.layer().and_then(|l| if let Kind::Image(i) = &l.kind { Some(i.asset) } else { None });
    let better = super::care::offer(app, asset.unwrap_or(0));
    let speaks = app.doc.video().is_some_and(|v| v.has_sound());
    let (block, merge) = (app.doc.layer().is_some_and(|l| l.block().is_some()), app.doc.can_merge());
    let list = app.doc.layer().is_some_and(|l| l.list().is_some());
    let top = !app.doc.inside();
    let mut item = |s: &str, f: &mut dyn FnMut(&mut App)| {
        if ui.button(s).clicked() {
            f(app);
            ui.close();
        }
    };
    if block {
        item(if list { "Modifier les lignes" } else { "Ouvrir le bloc" }, &mut |a| a.open_block(id));
        item(&say(if list { "Séparer en calques (Ctrl+Maj+G)" } else { "Défusionner (Ctrl+Maj+G)" }), &mut |a| a.unmerge());
    }
    if merge {
        item(&say("Fusionner en un bloc (Ctrl+G)"), &mut |a| a.merge());
    }
    item(&say("Dupliquer (Ctrl+D)"), &mut |a| a.doc.duplicate());
    item("Copier", &mut |a| a.copy(&ctx));
    item("Coller", &mut |a| a.paste());
    item(&say("Couper à la tête de lecture (Ctrl+K)"), &mut |a| a.split());
    if let Some((name, f)) = link {
        item(&name, &mut |a| f(a));
    }
    if let Some(k) = take {
        if let Some(of) = asset {
            item("Sous-titres automatiques", &mut |a| a.caption_voice(Source::Video(of)));
            item("Couper par le texte", &mut |a| a.open_words(Source::Video(of)));
        }
        item(if k.muted { "Remettre le son" } else { "Couper le son" }, &mut |a| {
            if let Some(k) = a.doc.layer_mut().and_then(|l| l.take_mut()) {
                k.muted = !k.muted;
            }
        });
        if speaks {
            let voice = asset.unwrap_or(0);
            item(better, &mut |a| super::care::toggle(a, voice));
            item("Séparer le son", &mut |a| a.take_sound(id, true, None));
            item("Garder seulement le son", &mut |a| a.take_sound(id, false, None));
        }
    }
    item(&say("Renommer (Entrée)"), &mut |a| a.timeline.rename(&a.doc));
    item(if shown { "Masquer" } else { "Afficher" }, &mut |a| a.doc.layer_mut().into_iter().for_each(|l| l.visible = !shown));
    item(if locked { "Déverrouiller" } else { "Verrouiller" }, &mut |a| a.doc.layer_mut().into_iter().for_each(|l| l.locked = !locked));
    if top {
        item("Garder comme modèle…", &mut |a| a.keep_model(None));
    }
    item("Mettre au premier plan", &mut |a| a.doc.stack(true, true));
    item("Mettre à l'arrière-plan", &mut |a| a.doc.stack(false, true));
    item("Supprimer", &mut |a| a.doc.delete(t));
}

pub(super) fn clock(t: f64) -> String {
    format!("{}:{:04.1}", (t / 60.0) as u32, t % 60.0)
}

/// Ce que fait la souris quand on tient la caméra : à la place du bouton qui enregistre un mouvement.
fn tools(app: &mut App, ui: &mut Ui) {
    let wide = ui.available_width() > 285.0;
    ui.spacing_mut().item_spacing.x = 3.0;
    for (tool, name) in Tool::ALL.into_iter().rev() {
        let w = if wide { 88.0 } else { 34.0 };
        let (r, b) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
        let on = app.stage.tool == tool;
        ui.painter().rect_filled(r, 6, if on { CAMERA_LIGHT } else if b.hovered() { HOVER } else { CARD });
        let c = if on { Color32::from_rgb(0x06, 0x1C, 0x24) } else { TEXT };
        let pic = match tool {
            Tool::Slide => Icon::Move,
            Tool::Turn => Icon::Orbit,
            Tool::Push => Icon::Forward,
        };
        icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(17.0, 0.0), Vec2::splat(17.0)), pic, c);
        if wide {
            ui.painter().text(r.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, name, FontId::new(12.5, bold()), c);
        }
        b.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
        let tip = match tool {
            Tool::Slide => "Glisse la souris sur l'image : la caméra se déplace de côté",
            Tool::Turn => "Glisse la souris sur l'image : la caméra tourne autour",
            Tool::Push => "Glisse la souris vers le haut : la caméra avance. La molette aussi.",
        };
        if b.on_hover_text(format!("{tip}\nLa touche C change d'outil.")).clicked() {
            app.stage.tool = tool;
        }
    }
}

fn transport(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        let d = app.doc.project.duration();
        if icon_button(ui, Icon::Start, "Au début (Origine)").clicked() {
            app.seek(0.0);
        }
        let playing = app.play.is_some();
        let (r, resp) = ui.allocate_exact_size(vec2(34.0, 32.0), Sense::click());
        ui.painter().circle_filled(r.center(), 16.0, if resp.hovered() { Color32::WHITE } else { TEXT });
        let i = if playing { Icon::Pause } else { Icon::Play };
        icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(18.0)), i, BG);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Lecture"));
        if resp.on_hover_text("Lecture (Espace)").clicked() {
            app.toggle_play();
        }
        if icon_button(ui, Icon::End, "À la fin (Fin)").clicked() {
            app.seek(d);
        }
        if icon_toggle(ui, Icon::Repeat, "Lire en boucle", app.looping).clicked() {
            app.looping = !app.looping;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(clock(app.time)).monospace().size(13.0));
        ui.label(weak(format!("/ {}", clock(d))).monospace().size(13.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let z = (app.stage.zoom * 100.0).round();
            if ui.button(format!("{z:.0} %")).on_hover_text("Ajuster à la fenêtre").clicked() {
                (app.stage.zoom, app.stage.pan) = (1.0, Vec2::ZERO);
            }
            if app.color.open {
                return;
            }
            if app.doc.camera().is_some() {
                return tools(app, ui);
            }
            // Petite fenêtre : le libellé se raccourcit pour laisser lire le temps.
            let wide = ui.available_width() > 215.0;
            let (text, col) = match (app.rec, wide) {
                (true, true) => ("Mouvement enregistré", REC),
                (false, true) => ("Enregistrer un mouvement", WEAK),
                (rec, false) => ("Mouvement", if rec { REC } else { WEAK }),
            };
            let b = ui.add(Button::new(RichText::new(format!("     {text}")).color(if app.rec { Color32::WHITE } else { TEXT })));
            ui.painter().circle_filled(b.rect.left_center() + vec2(16.0, 0.0), 5.0, col);
            let tip = "Actif : déplace la tête de lecture, puis le calque. Chaque changement crée une image clé.";
            if b.on_hover_text(tip).clicked() {
                app.rec = !app.rec;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Doc, Effect, Element, Media};
    use motion_core::{Aspect, DecorStyle, Project, RampKind, ShapeKind};

    #[test]
    fn screen_and_project_positions_are_inverse_of_each_other() {
        let canvas = Rect::from_min_size(pos2(120.0, 40.0), vec2(270.0, 480.0));
        let flat = Cam { canvas, k: 0.25, drift: 1.04, plane: None, mag: 1.0, w: 1080.0, h: 1920.0 };
        let mut d = Doc::new(Project::fresh(Aspect::Tall), None);
        d.insert(Element::Title, None, 0.0);
        d.film(None).unwrap();
        d.put_pose(0.0, Pose { x: 0.1, z: 0.2, ..Pose::around(30.0, 10.0) });
        let z = d.project.lens(d.scene(), &d.scene().layers[0], 0.0).unwrap();
        let plane = z.plane((540.0, 960.0));
        for c in [flat, Cam { plane: Some((plane, plane.inverse().unwrap())), ..flat }] {
            let p = c.from_screen(c.to_screen((321.0, 1234.0)));
            assert!((p.0 - 321.0).abs() < 0.1 && (p.1 - 1234.0).abs() < 0.1, "{p:?}");
            assert_eq!(c.is_flat(), c.plane.is_none());
        }
        assert!(Cam { plane: Some((Proj([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]), plane)), ..flat }.is_flat());
    }

    #[test]
    fn what_the_hand_holds_follows_it() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(960.0, 540.0));
        let cam = Cam { canvas, k: 0.5, drift: 1.0, plane: None, mag: 1.0, w: 1920.0, h: 1080.0 };
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let id = d.insert(Element::Title, None, 0.0);
        d.film(None).unwrap();
        d.scene_mut().layer_mut(id).unwrap().away = 0.0;
        let seen = |d: &Doc| {
            let l = d.scene().layer(id).unwrap();
            d.project.lens(d.scene(), l, 0.0).unwrap().over((960.0, 540.0), (960.0, 540.0))
        };
        d.put_pose(0.0, steer(Pose::default(), Tool::Slide, vec2(100.0, -40.0), cam));
        let (x, y) = seen(&d);
        assert!((x - 1160.0).abs() < 1.0 && (y - 460.0).abs() < 1.0, "{x} {y}");
        // Tourner garde au milieu ce qu'on regarde.
        d.put_pose(0.0, steer(Pose::default(), Tool::Turn, vec2(200.0, 60.0), cam));
        let (x, y) = seen(&d);
        assert!((x - 960.0).abs() < 1.0 && (y - 540.0).abs() < 1.0, "{x} {y}");
        assert!(d.pose(0.0).pan > 10.0);
        assert!(steer(Pose::default(), Tool::Push, vec2(0.0, -100.0), cam).z > 0.1);
    }

    /// L'image vue à sa vraie taille : un point de l'écran est un point du projet.
    fn plain(d: &Doc) -> Cam {
        let (w, h) = (d.project.width as f32, d.project.height as f32);
        Cam { canvas: Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h)), k: 1.0, drift: 1.0, plane: None, mag: 1.0, w, h }
    }

    #[test]
    fn each_layer_is_picked_on_its_own_stretch_of_the_film() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let under = d.insert(Element::Shape(ShapeKind::Rect), Some(v2(960.0, 540.0)), 0.0);
        let logo = d.insert(Element::Shape(ShapeKind::Ellipse), Some(v2(960.0, 540.0)), 0.0);
        d.absorb();
        d.move_clip(logo, 1.0, Some(1));
        let at = |d: &Doc, t: f64| hit(&d.project, t, plain(d), pos2(960.0, 540.0), 0.0);
        assert_eq!([0.5, 1.5, 5.5, 6.5].map(|t| at(&d, t)), [Some(under), Some(logo), Some(logo), None]);
        d.move_clip(logo, 1.0, None);
        assert_eq!([0.5, 1.5, 5.5].map(|t| at(&d, t)), [Some(under), Some(under), Some(logo)]);
        // Une caméra ne s'attrape pas sur l'image.
        d.film(None).unwrap();
        assert_eq!(at(&d, 1.5), Some(under));
    }

    #[test]
    fn the_front_layer_is_picked_and_backgrounds_come_last() {
        let mut d = Doc::new(Project::fresh(Aspect::Tall), None);
        let a = d.insert(Element::Shape(ShapeKind::Rect), Some(v2(540.0, 960.0)), 0.0);
        let b = d.insert(Element::Shape(ShapeKind::Ellipse), Some(v2(600.0, 960.0)), 0.0);
        let bg = d.insert(Element::Decor(DecorStyle::Rays), None, 0.0);
        // Même ramené devant, un décor plein écran laisse la priorité à ce qui est dessous.
        (d.sel = Some(bg), d.stack(true, true));
        let at = |x: f32, y: f32| hit(&d.project, 0.5, plain(&d), pos2(x, y), 0.0);
        assert_eq!(at(600.0, 960.0), Some(b));
        assert_eq!(at(320.0, 960.0), Some(a));
        assert_eq!(at(50.0, 50.0), Some(bg));
    }

    #[test]
    fn a_card_is_picked_where_the_camera_shows_it() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let photo = || Media::Image(std::sync::Arc::new(motion_core::Asset::plain(motion_core::tiny_skia::Pixmap::new(300, 200).unwrap())));
        let near = d.import(photo(), None, None, 0.0);
        let far = d.import(photo(), None, None, 0.0);
        let cam = d.film_at(0.0, None).unwrap();
        d.choose(Some(cam));
        *d.travel_mut().unwrap() = 4.0;
        for (id, x, depth) in [(near, 1160.0, 0.1), (far, 960.0, 0.6)] {
            let l = d.scene_mut().layer_mut(id).unwrap();
            (l.pos, l.depth) = (v2(x, 540.0).into(), Some(depth));
            let Kind::Image(i) = &mut l.kind else { unreachable!() };
            i.size = v2(300.0, 200.0).into();
        }
        let at = |d: &Doc, t: f64, x: f32| hit(&d.project, t, plain(d), pos2(x, 540.0), 0.0);
        // La plus proche passe devant, même si l'autre est au-dessus dans la liste.
        let t = d.filming().unwrap().filming().unwrap().reached(0.1);
        assert_eq!((at(&d, t, 1160.0), at(&d, t, 1020.0)), (Some(near), Some(near)));
        // Elle grossit en s'écartant du milieu : elle répond là où on la voit, plus là où elle était.
        let l = d.scene().layer(near).unwrap();
        let t = d.filming().unwrap().filming().unwrap().reached(0.2);
        let z = d.project.lens(d.scene(), l, t).unwrap().zoom;
        let edge = 960.0 + (1160.0 + 150.0 - 960.0) * z;
        assert!(z > 1.3 && at(&d, t, edge - 5.0) == Some(near) && at(&d, t, edge + 5.0).is_none());
        // Une fois derrière la caméra, elle ne gêne plus.
        let t = d.filming().unwrap().filming().unwrap().passed(0.1).unwrap() + 0.1;
        assert_eq!((at(&d, t, 1160.0), at(&d, t, 960.0)), (None, Some(far)));
    }

    #[test]
    fn an_effect_finds_the_layer_it_suits_under_the_others() {
        let mut d = Doc::new(Project::fresh(Aspect::Tall), None);
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/images-b.mp4");
        let v = std::sync::Arc::new(motion_core::Video::open(std::path::Path::new(file)).unwrap());
        let film = d.import(Media::Video(v), None, None, 0.0);
        let title = d.insert(Element::Title, Some(v2(540.0, 960.0)), 0.0);
        let at = |d: &Doc, e| aimed(&d.project, 0.5, plain(d), pos2(540.0, 960.0), Drag::Effect(e));
        for e in [Effect::Ramp(RampKind::Action), Effect::Slow, Effect::Mono] {
            assert_eq!(at(&d, e), Some(film));
        }
        assert_eq!(at(&d, Effect::Shadow), Some(title));
        // Sans vidéo à cet endroit, le titre répond, et le refus dit pourquoi.
        d.scene_mut().layers.retain(|l| l.id == title);
        assert_eq!(at(&d, Effect::Slow), Some(title));
    }

    #[test]
    fn locked_or_hidden_layers_let_clicks_through() {
        let mut d = Doc::new(Project::fresh(Aspect::Tall), None);
        d.insert(Element::Shape(ShapeKind::Rect), Some(v2(540.0, 960.0)), 0.0);
        d.layer_mut().unwrap().locked = true;
        assert_eq!(hit(&d.project, 0.5, plain(&d), pos2(540.0, 960.0), 0.0), None);
        let l = d.layer_mut().unwrap();
        (l.locked, l.visible) = (false, false);
        assert_eq!(hit(&d.project, 0.5, plain(&d), pos2(540.0, 960.0), 0.0), None);
    }
}
