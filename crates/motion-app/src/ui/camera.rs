//! Un clip de caméra : ses mouvements, sa mise au point, la vue de dessus, et ses images clés dans la timeline.

use motion_core::Within;
use super::inspector::{ease_grid, key_button, num, section};
use super::timeline::{Axis, nearest};
use crate::app::App;
use motion_core::scene::covers;
use crate::theme::*;
use eframe::egui::*;
use motion_core::camera::{AWAY, focal};
use motion_core::scene::{content_area, layer_proj};
use motion_core::{Camera, Kind, Layer, Move, Pose, Rig};

fn pic(m: Option<Move>) -> Icon {
    match m {
        Some(Move::Forward) => Icon::Forward,
        Some(Move::Back) => Icon::Back,
        Some(Move::Slide) => Icon::Slide,
        Some(Move::Rise) => Icon::Rise,
        Some(Move::Orbit) => Icon::Orbit,
        Some(Move::Dive) => Icon::Dive,
        Some(Move::Hand) => Icon::Hand,
        None => Icon::Free,
    }
}

pub const FREE: &str = "Place-la toi-même : à chaque instant où tu la déplaces, une image clé se pose";

/// Ce que fait un clip de caméra, en deux mots.
pub(super) fn name(r: &Rig) -> &'static str {
    match &r.camera {
        _ if r.travel > 0.0 => "Traversée",
        Some(c) => c.make.map_or("Libre", |m| m.kind.label()),
        None => "Zoom lent",
    }
}

/// Les huit mouvements. Un clic pose la caméra, ou change son mouvement.
pub fn moves(app: &mut App, ui: &mut Ui) {
    let now = app.doc.eye().map(|c| c.make.map(|m| m.kind));
    let list: Vec<(Option<Move>, &str, &str)> = Move::ALL.iter().map(|m| (Some(m.0), m.1, m.2)).chain([(None, "Libre", FREE)]).collect();
    let w = ((ui.available_width() - 18.0) / 4.0).floor();
    for row in list.chunks(4) {
        ui.horizontal(|ui| {
            for (m, label, about) in row {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                let on = now == Some(*m);
                ui.painter().rect_filled(r, 7, if resp.hovered() { HOVER } else { CARD });
                if on {
                    ui.painter().rect_stroke(r, 7, Stroke::new(1.5, LIME), StrokeKind::Inside);
                }
                let c = if on { LIME } else { TEXT };
                icon(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 8.0), Vec2::splat(20.0)), pic(*m), c);
                let f = FontId::proportional(11.0);
                let s = shorten(ui.painter(), label, &f, w - 4.0);
                ui.painter().text(r.center_bottom() - vec2(0.0, 10.0), Align2::CENTER_CENTER, s, f, if on { LIME } else { WEAK });
                resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("Caméra : {label}")));
                if resp.on_hover_text(*about).clicked() {
                    app.film(*m);
                }
            }
        });
    }
}

/// Réglages de la caméra choisie.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = app.time;
    let Some(before) = app.doc.camera().cloned() else { return };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        icon(ui.painter(), r, Icon::Film, CAMERA_LIGHT);
        ui.label(strong("Caméra", 15.0));
    });
    section(ui, "Mouvement", |ui| {
        moves(app, ui);
        let Some(mut c) = app.doc.camera().cloned() else { return };
        let old = c.clone();
        if let Some(m) = &mut c.make {
            num(ui, "Force", &mut m.force, 0.0..=100.0, 100.0, " %");
            m.force = m.force.clamp(0.0, 1.0);
            let ways = match m.kind {
                Move::Slide => ["Vers la droite", "Vers la gauche"],
                Move::Rise => ["Vers le haut", "Vers le bas"],
                Move::Orbit => ["De la gauche", "De la droite"],
                _ => ["D'en haut", "D'en bas"],
            };
            if m.kind.turns() {
                segmented(ui, &mut m.flip, &[(false, ways[0]), (true, ways[1])]);
            }
            if m.kind != Move::Hand {
                segmented(ui, &mut m.quick, &[(false, "Allure régulière"), (true, "Vive, puis lente")]);
            }
        }
        if c.make.is_none_or(|m| m.kind != Move::Hand) {
            num(ui, "Tremblement", &mut c.shake, 0.0..=100.0, 100.0, " %");
            c.shake = c.shake.clamp(0.0, 1.0);
        }
        let mut soft = c.blend.is_some();
        if switch(ui, "Raccord en douceur", &mut soft) {
            c.blend = soft.then_some([false; 2]);
        }
        if c != old {
            app.doc.eye_mut().into_iter().for_each(|old| *old = c.clone());
        }
    });
    // Le mouvement a pu changer d'un clic juste au-dessus.
    if app.doc.camera().is_some_and(|c| c.make.is_none()) {
        section(ui, "Position de la caméra", |ui| place(app, ui, t));
    }
    section(ui, "Mise au point", |ui| sharp(app, ui, t));
    section(ui, "Vue de dessus", |ui| {
        above(app, ui, t);
        ui.label(weak("Monte ou descends un calque pour l'éloigner ou le rapprocher.").size(12.0));
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 6.0) / 2.0;
            let b = |ui: &mut Ui, s: &str, tip: &str| ui.add(Button::new(s).min_size(vec2(w, 28.0))).on_hover_text(tip).clicked();
            if b(ui, "Étager les calques", "Du plus loin au plus près, dans l'ordre de la timeline") {
                app.doc.stage_layers();
            }
            if b(ui, "Tout à plat", "Tous les calques à la même distance") {
                app.doc.flatten_layers();
            }
        });
    });
    ui.add_space(4.0);
    if ui.add(Button::new("Retirer la caméra").min_size(vec2(ui.available_width(), 30.0))).clicked() {
        app.doc.delete(t);
    }
    // Un réglage se voit mieux en mouvement : on le montre quand le geste est fini.
    let same = |a: &Camera, b: &Camera| a.make == b.make && a.shake == b.shake;
    let key = Id::unique("caméra réglée");
    let fresh = app.doc.camera().is_some_and(|c| c.make.is_some() && before.make.is_some() && !same(c, &before));
    if fresh {
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    let down = ui.input(|i| i.pointer.any_down()) || ui.memory(|m| m.focused().is_some());
    if !down && ui.data_mut(|d| d.remove_temp::<bool>(key)).is_some() && app.play.is_none() {
        let (from, long) = app.doc.reel();
        app.preview(from, from + long.min(6.0));
    }
}

/// Pose de la caméra libre à l'instant affiché. Chaque changement pose une image clé.
fn place(app: &mut App, ui: &mut Ui, t: f64) {
    let (frame, from) = (app.frame_len(), app.doc.reel().0);
    let old = app.doc.pose(t);
    let here = app.doc.pose_key(t, frame);
    let n = app.doc.camera().map_or(0, |c| c.path.keys.len());
    ui.horizontal(|ui| {
        if key_button(ui, n > 0, here.is_some())
            && let Some(c) = app.doc.eye_mut()
        {
            match here {
                Some(i) => c.path.remove_key(i),
                None => c.path.put_key(t - from, old),
            }
        }
        let s = match (n, here) {
            (0, _) => "Déplace la caméra sur l'image, ou ici".into(),
            (_, Some(i)) => format!("Image clé {} sur {n}", i + 1),
            _ => format!("{n} image{} clé{}, dans la timeline", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }),
        };
        ui.label(weak(s).size(12.0));
    });
    let mut p = old;
    // Le haut est positif, comme on l'attend.
    let mut up = 0.0 - p.y;
    num(ui, "Droite", &mut p.x, -100.0..=100.0, 100.0, " %");
    num(ui, "Hauteur", &mut up, -100.0..=100.0, 100.0, " %");
    num(ui, "Avance", &mut p.z, -100.0..=95.0, 100.0, " %");
    num(ui, "Tourne", &mut p.pan, -75.0..=75.0, 1.0, "°");
    num(ui, "Lève", &mut p.tilt, -75.0..=75.0, 1.0, "°");
    num(ui, "Penche", &mut p.roll, -45.0..=45.0, 1.0, "°");
    num(ui, "Zoom", &mut p.zoom, 40.0..=300.0, 100.0, " %");
    p.y = 0.0 - up;
    if p != old {
        app.doc.put_pose(t, p);
    }
    if let Some(i) = app.doc.pose_key(t, frame) {
        let now = app.doc.camera().and_then(|c| c.path.keys.get(i)).map(|k| k.ease);
        if i + 1 < app.doc.camera().map_or(0, |c| c.path.keys.len()) {
            ui.label(weak("Allure jusqu'à la suivante").size(12.0));
            if let Some(e) = ease_grid(ui, now)
                && let Some(c) = app.doc.eye_mut()
            {
                c.path.keys[i].ease = e;
            }
        }
    }
    if ui.add(Button::new("Revenir face à l'image").min_size(vec2(ui.available_width(), 28.0))).clicked() {
        app.doc.put_pose(t, Pose::default());
    }
}

/// Ce qu'on peut rendre net : tout ce qui bouge avec la caméra, du plus proche au plus lointain.
fn subjects(app: &App) -> Vec<(u64, String)> {
    let (s, id) = (app.doc.scene(), app.doc.filming().map_or(0, |l| l.id));
    let all = app.doc.below(id).into_iter().rev().map(|i| &s.layers[i]);
    all.filter(|l| l.visible && !l.still).map(|l| (l.id, title(l))).collect()
}

fn title(l: &Layer) -> String {
    l.name.lines().next().unwrap_or_default().to_string()
}

fn sharp(app: &mut App, ui: &mut Ui, t: f64) {
    let all = subjects(app);
    let (from, long) = app.doc.reel();
    let Some(c) = app.doc.eye_mut() else { return };
    num(ui, "Flou autour", &mut c.blur, 0.0..=100.0, 100.0, " %");
    c.blur = c.blur.clamp(0.0, 1.0);
    let mut gone = None;
    let n = c.focus.len();
    for (i, f) in c.focus.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if i == 0 {
                ui.add_sized([62.0, 24.0], Label::new(weak("Net sur").size(12.5)));
            } else {
                let mut at = from + f.t;
                let d = DragValue::new(&mut at).speed(0.02).range(from + 0.05..=from + long).max_decimals(1).min_decimals(1).prefix("puis ").suffix(" s");
                if ui.add_sized([62.0, 24.0], d).on_hover_text("Instant où la mise au point passe à ce calque").changed() {
                    f.t = at - from;
                }
            }
            let now = all.iter().find(|x| x.0 == f.on).map_or("Calque retiré", |x| &x.1);
            let w = ui.available_width() - 32.0;
            let shown = shorten(ui.painter(), now, &FontId::proportional(13.0), w - 34.0);
            ComboBox::from_id_salt(("net", i)).width(w).selected_text(shown).show_ui(ui, |ui| {
                for (id, name) in &all {
                    ui.selectable_value(&mut f.on, *id, name);
                }
            });
            if icon_button(ui, Icon::Close, "Retirer").clicked() {
                gone = Some(i);
            }
        });
    }
    if n > 1 {
        c.focus.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
    if let Some(i) = gone {
        c.focus.remove(i);
    }
    let last = c.focus.last().map(|f| f.on);
    let s = if n == 0 { "Net sur…" } else { "Puis net sur…" };
    let tip = if n == 0 { "Choisis le calque net : les autres se troublent selon leur distance" } else { "À la tête de lecture, la netteté passe à un autre calque" };
    let r = ui.add_enabled(!all.is_empty(), Button::new(s).min_size(vec2(ui.available_width(), 28.0))).on_hover_text(tip);
    Popup::menu(&r).show(|ui| {
        for (id, name) in all.iter().filter(|x| Some(x.0) != last) {
            if ui.button(name).clicked() {
                app.doc.focus(*id, t);
                ui.close();
            }
        }
    });
}

/// Calque net à cet instant, ou celui vers lequel va la netteté.
fn in_focus(c: &Camera, lt: f64) -> Option<u64> {
    c.focus.iter().rfind(|f| f.t <= lt).or(c.focus.first()).map(|f| f.on)
}

/// Échelle d'une vue de dessus, gardée le temps d'un geste.
#[derive(Clone, Copy)]
struct Plan {
    zero: Pos2,
    k: f32,
}

impl Plan {
    fn at(self, x: f32, z: f32) -> Pos2 {
        self.zero + vec2(x, -z) * self.k
    }
}

/// Ce qu'elle filme, vu du dessus : la caméra en bas, les calques devant elle. On les éloigne et on les rapproche à la souris.
fn above(app: &mut App, ui: &mut Ui, t: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 8, ui.visuals().extreme_bg_color);
    let (w, h) = (app.doc.project.width as f32, app.doc.project.height as f32);
    let (unit, half) = (focal(w, h), w / 2.0 / focal(w, h));
    let s = app.doc.scene();
    let Some((c, id)) = app.doc.eye().zip(app.doc.filming().map(|l| l.id)) else { return };
    let (from, long) = app.doc.reel();
    let lt = (t - from).within(0.0, long);
    let path: Vec<Pose> = (0..=48).map(|i| c.steady(long * i as f64 / 48.0, long)).collect();
    let pose = c.steady(lt, long);

    // Chaque calque : son numéro, son nom, sa distance, et ce qu'il occupe en largeur.
    let mut bars: Vec<(u64, String, f32, Rangef, Color32)> = Vec::new();
    for l in app.doc.below(id).into_iter().map(|i| &s.layers[i]).filter(|l| l.visible && !l.still && l.follow.is_none()) {
        let (t, far) = (l.rest_time() - l.start, 1.0 + l.away);
        let b = content_area(l, t).mapped(&layer_proj(&app.doc.project, l, t));
        let x = |v: f32| ((v - w / 2.0) / unit).within(-half * 1.08, half * 1.08) * far;
        let full = covers(&app.doc.project, l, t);
        let name = if full && matches!(l.kind, Kind::Decor(_) | Kind::Shape(_)) { "Fond".into() } else { title(l) };
        bars.push((l.id, name, far, Rangef::new(x(b.x0), x(b.x1)), kind_color(&l.kind)));
    }
    let far = bars.iter().map(|b| b.2).fold(1.6, f32::max) + 0.25;
    let near = path.iter().map(|p| p.z).fold(0.0, f32::min) - 0.22;
    let k = ((r.height() - 10.0) / (far - near)).min(r.width() * 0.6 / (2.0 * half * far));
    let fresh = Plan { zero: pos2(r.center().x - r.width() * 0.08, r.bottom() - 5.0 + near * k), k };
    let key = Id::unique("vue de dessus");
    let held = ui.input(|i| i.pointer.any_down());
    let plan = if held { ui.data(|d| d.get_temp(key)).unwrap_or(fresh) } else { fresh };
    ui.data_mut(|d| d.insert_temp(key, plan));

    // Ce que voit la caméra.
    let eye = plan.at(pose.x, pose.z);
    let reach = (r.height() + r.width()) * 1.2;
    let ray = |a: f32| eye + vec2(a.to_radians().sin(), -a.to_radians().cos()) * reach;
    let open = (half / pose.zoom).atan().to_degrees();
    let (a, b) = (ray(pose.pan - open), ray(pose.pan + open));
    p.add(Shape::convex_polygon(vec![eye, a, b], LIME.gamma_multiply(0.07), Stroke::NONE));
    for q in [a, b] {
        p.line_segment([eye, q], Stroke::new(1.0, LIME.gamma_multiply(0.45)));
    }
    if path.iter().any(|q| (q.x - path[0].x).hypot(q.z - path[0].z) > 0.005) {
        let pts: Vec<Pos2> = path.iter().map(|q| plan.at(q.x, q.z)).collect();
        p.extend(Shape::dashed_line(&pts, Stroke::new(1.5, CAMERA_LIGHT), 4.0, 3.0));
    }
    // Le plan de l'image, et la distance où tout est net.
    let focus = in_focus(c, lt).filter(|_| c.blur > 0.0);
    let clear = focus.and_then(|id| bars.iter().find(|b| b.0 == id)).map_or(1.0, |b| b.2);
    let y = plan.at(0.0, clear).y;
    if c.blur > 0.0 {
        p.extend(Shape::dotted_line(&[pos2(r.left() + 8.0, y), pos2(r.right() - 8.0, y)], Color32::from_white_alpha(120), 6.0, 0.9));
    }

    // Les plus proches se dessinent par-dessus, et leurs noms ne se marchent pas dessus.
    bars.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut above = f32::MAX;
    let mut moved = None;
    let mut over: Option<&(u64, String, f32, Rangef, Color32)> = None;
    for one in bars.iter().rev() {
        let (id, name, far, x, col) = one;
        let (a, b) = (plan.at(x.min, *far), plan.at(x.max, *far));
        let bar = Rect::from_min_max(a, b.max(a + vec2(4.0, 0.0))).expand2(vec2(0.0, 3.0));
        let resp = ui.interact(bar.expand2(vec2(3.0, 4.0)).intersect(r), key.with(id), Sense::drag());
        let hot = resp.hovered() || resp.dragged();
        let net = focus == Some(*id);
        p.rect_filled(bar, 3, if net || hot { Color32::WHITE } else { *col });
        if hot {
            over = Some(one);
            p.rect_stroke(bar.expand(1.5), 4, Stroke::new(1.5, LIME), StrokeKind::Outside);
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, *far));
        }
        if resp.dragged() {
            let from: f32 = ui.data(|d| d.get_temp(resp.id)).unwrap_or(*far);
            let away = from - 1.0 - resp.total_drag_delta().unwrap_or_default().y / plan.k;
            // Le plan de l'image attire un peu.
            let away = if away.abs() < 3.0 / plan.k { 0.0 } else { (away * 100.0).round() / 100.0 };
            moved = Some((*id, away.within(*AWAY.start(), *AWAY.end())));
        }
        resp.widget_info(|| WidgetInfo::slider(true, (*far - 1.0) as f64 * 100.0, format!("Profondeur de {name}")));
    }
    // Une ligne par distance : les calques qui vont ensemble se nomment ensemble.
    for same in bars.chunk_by(|a, b| (a.2 - b.2).abs() < 0.03) {
        let right = same.iter().map(|b| plan.at(b.3.max, b.2).x).fold(r.left(), f32::max);
        let y = plan.at(0.0, same[0].2).y.min(above - 12.0);
        if y < r.top() + 6.0 {
            break;
        }
        above = y;
        let net = same.iter().find(|b| focus == Some(b.0));
        let s = match (net, over) {
            _ if same.iter().any(|b| over.is_some_and(|o| o.0 == b.0)) => format!("{}  {:.0} %", over.unwrap().1, (same[0].2 - 1.0) * 100.0),
            (Some(b), _) => format!("{} (net)", b.1),
            _ => same.iter().map(|b| b.1.as_str()).collect::<Vec<_>>().join(", "),
        };
        let lit = net.is_some() || same.iter().any(|b| over.is_some_and(|o| o.0 == b.0));
        let f = FontId::proportional(11.0);
        let s = shorten(&p, &s, &f, r.right() - 6.0 - right - 7.0);
        p.text(pos2(right + 7.0, y), Align2::LEFT_CENTER, s, f, if lit { Color32::WHITE } else { WEAK });
    }

    // La caméra, qu'on déplace aussi.
    let zone = Rect::from_center_size(eye, Vec2::splat(24.0));
    let resp = ui.interact(zone, key.with("caméra"), Sense::drag());
    let (sn, cs) = pose.pan.to_radians().sin_cos();
    let turn = |x: f32, y: f32| eye + vec2(x * cs - y * sn, x * sn + y * cs);
    let c = if resp.hovered() || resp.dragged() { Color32::WHITE } else { LIME };
    p.add(Shape::convex_polygon([(-7.0, -2.0), (7.0, -2.0), (7.0, 7.0), (-7.0, 7.0)].map(|q| turn(q.0, q.1)).to_vec(), c, Stroke::NONE));
    p.add(Shape::convex_polygon([(0.0, -1.0), (5.0, -8.0), (-5.0, -8.0)].map(|q| turn(q.0, q.1)).to_vec(), c, Stroke::NONE));
    if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(resp.id, pose));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    if resp.dragged() {
        let from: Pose = ui.data(|d| d.get_temp(resp.id)).unwrap_or(pose);
        let d = resp.total_drag_delta().unwrap_or_default() / plan.k;
        app.steer(Pose { x: from.x + d.x, z: from.z - d.y, ..from });
    }
    resp.on_hover_text("La caméra : glisse-la pour la déplacer");
    if let Some((id, away)) = moved
        && let Some(l) = app.doc.scene_mut().layer_mut(id)
    {
        l.away = away;
    }
}

/// Profondeur d'un calque, dans ses réglages.
pub fn depth(ui: &mut Ui, l: &mut Layer) {
    switch(ui, "Fixe devant la caméra", &mut l.still);
    if !l.still {
        num(ui, "Distance", &mut l.away, AWAY.start() * 100.0..=AWAY.end() * 100.0, 100.0, " %");
        l.away = l.away.within(*AWAY.start(), *AWAY.end());
        ui.label(weak("0 % : à la distance de l'image. Plus : au loin. Moins : tout près.").size(12.0));
    }
}

/// Menu du clic droit sur la caméra.
pub fn menu(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(170.0);
    let ctx = ui.ctx().clone();
    let id = app.doc.sel.unwrap_or_default();
    let (free, eye) = app.doc.camera().map_or((false, false), |c| (c.make.is_none(), true));
    let (t, locked) = (app.time, app.doc.layer().is_some_and(|l| l.locked));
    let mut item = |s: &str, f: &mut dyn FnMut(&mut App)| {
        if ui.button(s).clicked() {
            f(app);
            ui.close();
        }
    };
    if eye && !free {
        item("Rendre libre", &mut |a| a.film(None));
    }
    if eye {
        item("Étager les calques", &mut |a| a.doc.stage_layers());
    }
    item(&crate::keys::say("Dupliquer (Ctrl+D)"), &mut |a| a.doc.duplicate());
    item("Copier", &mut |a| a.copy(&ctx));
    item("Coller", &mut |a| a.paste());
    item(&crate::keys::say("Couper à la tête de lecture (Ctrl+K)"), &mut |a| a.split());
    item(if locked { "Déverrouiller" } else { "Verrouiller" }, &mut |a| a.doc.layer_mut().into_iter().for_each(|l| l.locked = !locked));
    item("Supprimer", &mut |a| {
        a.doc.choose_only(id);
        a.doc.delete(t);
    });
}

/// Sur le clip d'une caméra, dans la timeline : ses images clés, et les passages de sa mise au point. `ax` : la règle
/// de toute la vidéo.
pub(super) fn keys(app: &mut App, ui: &mut Ui, id: u64, bar: Rect, zone: Rect, ax: Axis) {
    let Some(l) = app.doc.scene().layer(id) else { return };
    let Kind::Camera(Rig { camera: Some(c), travel, .. }) = &l.kind else { return };
    if *travel > 0.0 {
        return;
    }
    let (c, from, long) = (c.clone(), l.start, l.len());
    let on = app.doc.sel == Some(id);
    let q = ui.painter_at(zone.intersect(ui.clip_rect()));
    let x = |t: f64| ax.x(from + t);

    // Ce qui se glisse se cale sur les temps de la musique, sinon sur une grille.
    let free = ui.input(|i| i.modifiers.shift);
    let (marks, beats, head) = (app.timeline.marks.clone(), app.timeline.beats.clone(), app.time);
    let snap = |t: f64| {
        let t = from + t;
        let mark = || nearest(marks.iter().map(|m| m.0).chain([head]), t, (6.0 / ax.px) as f64);
        let step = if free { 100.0 } else { 20.0 };
        beats.near(t, ax.px).or_else(mark).filter(|_| !free).unwrap_or((t * step).round() / step) - from
    };
    let hold = |ui: &mut Ui, resp: &Response, t: f64| -> Option<f64> {
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, t));
        }
        let was = ui.data(|d| d.get_temp(resp.id)).unwrap_or(t);
        resp.dragged().then(|| snap(was + (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64))
    };

    // Passages de la mise au point : de petits ronds, en haut de la barre.
    let mut act: Option<Box<dyn FnOnce(&mut App)>> = None;
    for (i, f) in c.focus.iter().enumerate().skip(1) {
        let at = pos2(x(f.t), bar.top() + 4.0);
        if !zone.contains(at) {
            continue;
        }
        let k = ui.interact(Rect::from_center_size(at, vec2(12.0, 10.0)), ui.scope_id().with(("net", id, i)), Sense::click_and_drag());
        q.circle(at, if k.hovered() || k.dragged() { 4.5 } else { 3.5 }, LIME, Stroke::new(1.0, DARK));
        if let Some(t) = hold(ui, &k, f.t) {
            let lo = c.focus[i - 1].t + 0.1;
            let hi = c.focus.get(i + 1).map_or(long - 0.05, |n| n.t - 0.1);
            act = Some(Box::new(move |a| {
                if let Some(f) = a.doc.eye_mut().and_then(|c| c.focus.get_mut(i)) {
                    f.t = t.max(lo).min(hi.max(lo));
                }
            }));
        }
        let name = app.doc.scene().layer(f.on).map_or(String::new(), title);
        k.on_hover_text(format!("La netteté passe à « {name} »"));
    }
    // Images clés du mouvement.
    for (i, key) in c.keys(long).iter().enumerate() {
        let at = pos2(x(key.t), bar.bottom() - 6.0);
        if !zone.expand(6.0).contains(at) {
            continue;
        }
        let d = Rect::from_center_size(at, Vec2::splat(13.0));
        let k = ui.interact(d, ui.scope_id().with(("pose", id, i)), Sense::click_and_drag());
        let here = on && (app.time - from - key.t).abs() < app.frame_len() * 0.6;
        let d = if k.hovered() || k.dragged() { d.expand(1.5) } else { d };
        let q = ui.painter_at(zone.expand2(vec2(6.0, 0.0)).intersect(ui.clip_rect()));
        icon(&q, d, Icon::DiamondFull, if here { LIME } else { Color32::WHITE });
        icon(&q, d, Icon::Diamond, DARK);
        if k.clicked() {
            let t = from + key.t;
            act = Some(Box::new(move |a| a.seek(t)));
        }
        if let Some(t) = hold(ui, &k, key.t) {
            act = Some(Box::new(move |a| a.doc.slide_pose(i, t)));
        }
        k.on_hover_text("Image clé de la caméra : clic pour y aller, glisser pour la décaler");
    }
    if let Some(f) = act {
        app.doc.choose_only(id);
        f(app);
    }
}
