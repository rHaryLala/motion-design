//! Les sons : leurs pistes en bas de la timeline, et leurs réglages à droite.

use motion_core::kit::FAMILIES;
use motion_core::Within;
use super::inspector::{At, ease_grid, num, section, slide64, volume};
use super::{captions, care, dropped, group, hovering, stage};
use super::timeline::{Axis, nearest, stick, thinned};
use motion_core::captions::Edge;
use crate::app::{App, Then};
use crate::doc::Drag;
use crate::keys::say;
use crate::theme::*;
use eframe::egui::{self, *};
use motion_core::cue::{self, arrives};
use motion_core::talk::UNDER;
use motion_core::{Anim, Audio, Beat, Hook, Sfx, Sound, Source};
use motion_core::audio::MIN_SOUND;
use std::sync::Arc;

/// Tempo en train d'être tapé.
#[derive(Default)]
pub struct Tap {
    sound: u64,
    /// Instants des coups, dans le fichier.
    at: Vec<f64>,
}

const ROW: f32 = 34.0;
const EMPTY: f32 = 34.0;

/// Hauteur réservée en bas de la timeline.
pub fn height(app: &App, room: f32) -> f32 {
    match app.doc.sound_lanes().len() + app.doc.cue_lanes().len() {
        0 => EMPTY,
        n => (n as f32 * ROW + 6.0).min((room * 0.55).max(ROW + 6.0)),
    }
}

pub(super) fn lane(app: &mut App, ui: &mut Ui, area: Rect, track: Rect, ax: Axis) {
    ui.painter().rect_filled(area, 0, Color32::from_rgb(0x16, 0x16, 0x19));
    ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, LINE));
    let held = hovering(ui, area).filter(|(d, _)| d.is_sound());
    if app.doc.project.sounds.is_empty() {
        let r = area.shrink2(vec2(10.0, 5.0));
        let resp = ui.interact(r, Id::unique("ajouter un son"), Sense::click());
        let c = if resp.hovered() { TEXT } else { WEAK };
        if resp.hovered() {
            ui.painter().rect_filled(r, 6, CARD);
        }
        icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(12.0, 0.0), Vec2::splat(17.0)), Icon::Note, SOUND);
        let s = say("Ajouter une musique ou un son : clique, ou glisse un fichier de l'Explorateur ou de l'onglet Sons");
        ui.painter().text(r.left_center() + vec2(28.0, 0.0), Align2::LEFT_CENTER, s, FontId::proportional(12.5), c);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Ajouter une musique ou un son"));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.ask_sound(None);
        }
    } else {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(0.0, 3.0))));
        ScrollArea::vertical().id_salt("sons").auto_shrink([false, false]).show(&mut ui, |ui| {
            let lanes = app.doc.cue_lanes();
            let plain = app.doc.sound_lanes();
            for (i, l) in lanes.iter().enumerate() {
                cues(app, ui, l, track, ax, i);
            }
            for (i, ids) in plain.iter().enumerate() {
                row(app, ui, ids, track, ax, i == 0 && lanes.is_empty());
            }
        });
    }
    if let Some((item, at)) = held {
        land(app, ui, area, track, ax, item, at);
    }
}

/// Instants de la vidéo qui attirent un bruitage : tête de lecture, arrivées des calques, temps.
fn pull(app: &App, ax: Axis, t: f64) -> Option<f64> {
    let p = &app.doc.project;
    let mut marks = vec![0.0, app.time];
    marks.extend(p.scenes[0].layers.iter().map(arrives));
    nearest(marks.into_iter(), t, (7.0 / ax.px) as f64).or_else(|| app.timeline.beats.near(t, ax.px))
}

/// Un son de l'onglet tenu au-dessus de la piste : posé librement, avec l'aimant.
fn land(app: &mut App, ui: &Ui, area: Rect, track: Rect, ax: Axis, item: Drag, at: Pos2) {
    let t = if at.x > track.left() { ax.t(at.x).within(0.0, app.doc.project.duration()) } else { app.time };
    let t = pull(app, ax, t).filter(|_| !ui.input(|i| i.modifiers.shift)).unwrap_or(t);
    let x = ax.x(t);
    ui.painter().vline(x, area.y_range(), Stroke::new(1.5, LIME));
    let x = x.within(track.left() + 30.0, track.right() - 30.0);
    stage::tag(ui.painter(), pos2(x, area.top() + 10.0), &format!("{t:.2} s"));
    if dropped(ui, area, |_| true).is_some() {
        app.sound_item(item, Then::Put(None, t));
    }
}

/// Une ligne partagée par tous les bruitages qui ne se chevauchent pas.
fn cues(app: &mut App, ui: &mut Ui, ids: &[u64], track: Rect, ax: Axis, n: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let mut list: Vec<Sound> = app.doc.project.sounds.iter().filter(|s| ids.contains(&s.id)).cloned().collect();
    list.iter().for_each(|s| net(app, ui, s, r, ax));
    if !ui.is_rect_visible(r) {
        return;
    }
    blank(app, ui, r, track, ax, ("bruitages vides", n as u64));
    let head = Rect::from_min_max(r.min, pos2(track.left() - 4.0, r.bottom()));
    list.sort_by(|a, b| a.start.total_cmp(&b.start));
    let silent = list.iter().all(|s| s.muted);
    let (ic, c) = if silent { (Icon::SpeakerOff, LIME) } else { (Icon::Speaker, Color32::from_gray(96)) };
    let button = |x: f32, i: Icon, tip: &str, c: Color32| {
        let q = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(22.0));
        let b = ui.interact(q, ui.scope_id().with((tip, n)), Sense::click());
        icon(ui.painter(), q.shrink(3.0), i, if b.hovered() { Color32::WHITE } else { c });
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        b.on_hover_text(tip).clicked()
    };
    let mute = button(head.left() + 20.0, ic, "Couper ou remettre ces bruitages", c);
    let more = n == 0 && button(head.right() - 14.0, Icon::Plus, "Ajouter une musique ou un son", WEAK);
    icon(ui.painter(), Rect::from_center_size(pos2(head.left() + 47.0, r.center().y), Vec2::splat(16.0)), Icon::Note, SOUND);
    let name = if n == 0 { "Bruitages".to_string() } else { format!("Bruitages {}", n + 1) };
    let c = if silent { Color32::from_gray(100) } else { TEXT };
    ui.painter().text(pos2(head.left() + 62.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), c);
    let next: Vec<f64> = list.iter().skip(1).map(|s| s.start).chain([f64::MAX]).collect();
    for (s, next) in list.iter().zip(next) {
        cue_clip(app, ui, s, r, track, ax, next);
    }
    if mute {
        app.doc.project.sounds.iter_mut().filter(|s| ids.contains(&s.id)).for_each(|s| s.muted = !silent);
    }
    if more {
        app.ask_sound(None);
    }
}

/// Le fond d'une ligne : on y tire un cadre, un clic n'y choisit plus rien.
fn blank(app: &mut App, ui: &Ui, r: Rect, track: Rect, ax: Axis, key: (&str, u64)) {
    let zone = Rect::from_min_max(pos2(track.left(), r.top()), pos2(track.right() + 8.0, r.bottom()));
    let resp = ui.interact(zone, ui.scope_id().with(key), Sense::click_and_drag());
    group::empty(app, ui, &resp, ax);
}

/// Là où est un son, pour le cadre tiré à la souris.
fn net(app: &mut App, ui: &Ui, s: &Sound, r: Rect, ax: Axis) {
    let end = app.doc.sound_end(s);
    app.timeline.net(s.id, ax.x(s.start)..=ax.x(end), r.y_range().shrink(3.0), ui.clip_rect());
}

/// Un bruitage sur sa ligne : on glisse son moment fort, on tire ses bords.
fn cue_clip(app: &mut App, ui: &mut Ui, s: &Sound, r: Rect, track: Rect, ax: Axis, next: f64) {
    let (id, on) = (s.id, app.doc.has(s.id));
    let Some(audio) = app.doc.project.audios.get(&s.audio).cloned() else { return };
    let (Some(c), Some(hit)) = (s.cue, s.struck()) else { return };
    let (total, video) = (audio.duration(), app.doc.project.duration());
    let x_of = |t: f64| ax.x(t);
    let end = app.doc.sound_end(s);
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    // Un clic très court reste assez large pour être pris.
    let left = x_of(s.start);
    let bar = Rect::from_min_max(pos2(left, r.top() + 3.0), pos2(x_of(end).max(left + 9.0), r.bottom() - 3.0));
    let seen = bar.intersect(zone);
    if !seen.is_positive() {
        return;
    }
    let p = ui.painter_at(zone.intersect(ui.clip_rect()));
    if app.timeline.blade {
        app.timeline.bars.push((seen.intersect(ui.clip_rect()), id, 0));
    }
    let quiet = s.muted || app.doc.project.unheard(s);
    let base = if quiet { Color32::from_gray(90) } else { SOUND };
    p.rect_filled(bar, 6, base.gamma_multiply(if on { 0.42 } else { 0.28 }));
    p.add(wave(s, &heard(app, s.audio, &audio), end, seen, bar, |x| ax.t(x), &|t| s.volume.at(t), base));
    // Le moment fort.
    let x = x_of(hit);
    let ink = if quiet { WEAK } else { Color32::WHITE };
    if bar.expand(1.0).x_range().contains(x) {
        p.vline(x, bar.y_range(), Stroke::new(1.5, ink));
        p.circle_filled(pos2(x, bar.bottom() - 1.0), 3.0, ink);
    }
    if on {
        p.rect_stroke(bar, 6, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    // Le nom, dans la barre s'il y tient, sinon à côté tant qu'il y a de la place.
    let g = p.layout_no_wrap(s.name.clone(), FontId::new(11.0, bold()), ink);
    let inside = g.size().x + 24.0 < seen.width();
    // Il laisse voir le moment fort.
    let after = |tx: f32| if (tx - 5.0..tx + g.size().x + 4.0).contains(&x) { x + 8.0 } else { tx };
    let (tx, stop) = if inside { (after(seen.left() + 7.0), seen.right()) } else { (bar.right() + 5.0, x_of(next.min(1e6)) - 4.0) };
    if stop - tx > 14.0 {
        let q = Rect::from_min_max(pos2(tx, r.top()), pos2(stop, r.bottom()));
        let y = r.center().y - g.size().y / 2.0;
        if inside {
            let back = Rect::from_min_size(pos2(tx - 3.0, y), g.size() + vec2(6.0, 0.0));
            p.rect_filled(back, 4, Color32::from_black_alpha(130));
        }
        p.with_clip_rect(q.intersect(p.clip_rect())).galley(pos2(tx, y), g, ink);
    }

    let free = ui.input(|i| i.modifiers.shift);
    let base = c.on.and_then(|h| app.doc.project.moment(h));
    // Attaché, il revient d'abord à sa vraie place.
    let near = (7.0 / ax.px) as f64;
    let home = |t: f64| base.filter(|b| (b - t).abs() < near);
    let snap = |app: &App, t: f64| home(t).or_else(|| pull(app, ax, t)).filter(|_| !free).unwrap_or(t);
    let sense = Sense::click_and_drag();
    let origin = |ui: &Ui, resp: &Response, v: f64| -> f64 {
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, v));
        }
        ui.data(|d| d.get_temp(resp.id)).unwrap_or(v)
    };
    let moved = |resp: &Response| (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64;
    let key = |k: &str| ui.scope_id().with((k, id));
    let (k_body, k_left, k_right) = (key("bruit"), key("bruit-debut"), key("bruit-bout"));
    group::chain(app, &p, bar, id);
    let body = ui.interact(seen, k_body, sense);
    if group::take(app, ui, &body, id) {
        return;
    }
    let mut note = None;
    app.timeline.pulled |= body.dragged();
    if body.dragged() {
        let v = origin(ui, &body, hit) + moved(&body);
        let v = snap(app, v).within(0.0, video);
        app.doc.strike(id, v);
        note = Some(match base {
            Some(b) if (v - b).abs() < 0.005 => "Pile au bon moment".into(),
            Some(b) => format!("{:+.2} s", v - b),
            None => format!("{v:.2} s"),
        });
    }
    // Un bord hors de l'écran, ou d'une barre minuscule, n'a pas de poignée.
    if bar.width() > 34.0 {
        let edge = |x: f32| Rect::from_center_size(pos2(x, r.center().y), vec2(9.0, ROW)).intersect(zone);
        let (a, b) = (ui.interact(edge(bar.left()), k_left, sense), ui.interact(edge(bar.right()), k_right, sense));
        let mut new = s.clone();
        if a.dragged() {
            new.trim_start(origin(ui, &a, s.start) + moved(&a), total);
        } else if b.dragged() {
            let v = origin(ui, &b, end) + moved(&b);
            new.len = (v - s.start).within(MIN_SOUND, s.max_len(total).min((video - s.start).max(MIN_SOUND)));
        }
        if a.dragged() || b.dragged() {
            note = Some(format!("{:.2} s", new.len));
        }
        if new != *s {
            new.trimmed();
            app.doc.sel = Some(id);
            *app.doc.sound_mut(id).unwrap() = new;
        }
        if a.drag_stopped() || b.drag_stopped() {
            app.doc.sound_mut(id).unwrap().recut(&audio);
        }
        if [&a, &b].iter().any(|h| h.hovered() || h.dragged()) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if a.drag_stopped() || b.drag_stopped() {
            app.doc.project.place_cues();
            app.preview_sound(id);
        }
    }
    if body.drag_stopped() {
        app.preview_sound(id);
    }
    if let Some(n) = note {
        let g = p.layout_no_wrap(n, FontId::new(12.0, bold()), DARK);
        let q = Rect::from_center_size(pos2(seen.center().x, bar.center().y), g.size() + vec2(12.0, 6.0));
        p.rect_filled(q, 5, LIME);
        p.galley(q.min + vec2(6.0, 3.0), g, DARK);
    }
    body.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Bruitage {}", s.name)));
    if !body.dragged() {
        let what = c.on.map_or("Posé librement".into(), |h| stage::capital(&app.hook_name(h)));
        body.clone().on_hover_text(format!("{} — {what}", s.name));
    }
    body.context_menu(|ui| menu(app, ui, id));
}

/// Tous les bruitages, rangés comme dans l'onglet, pour en prendre un.
fn pick_sound(app: &mut App, ui: &mut Ui) -> Option<Drag> {
    app.open_mine();
    let mut out = None;
    fn list(ui: &mut Ui, title: &str, items: Vec<(Drag, String)>, out: &mut Option<Drag>) {
        ui.menu_button(title, |ui| {
            ui.set_min_width(170.0);
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (d, name) in items {
                    if ui.button(name).clicked() {
                        *out = Some(d);
                    }
                }
            });
        });
    }
    for (family, shelves) in FAMILIES {
        ui.menu_button(family, |ui| {
            ui.set_min_width(170.0);
            for g in shelves {
                let items = Sfx::all().filter(|s| s.group() == *g).map(|s| (Drag::Sfx(s), s.label().into())).collect();
                list(ui, g, items, &mut out);
            }
        });
    }
    if !app.mine.list.is_empty() {
        let own = app.mine.list.iter().map(|m| (Drag::Mine(m.id), m.name.clone())).collect();
        list(ui, "Mes sons", own, &mut out);
    }
    if out.is_some() {
        ui.close();
    }
    out
}

/// Réglages d'un bruitage.
fn cue_panel(app: &mut App, ui: &mut Ui, s: &mut Sound) {
    let id = s.id;
    let Some(c) = s.cue else { return };
    let at = moment(app, s);
    section(ui, "Bruitage", |ui| {
        ui.horizontal(|ui| {
            if primary(ui, "Écouter", 30.0).on_hover_text("Joue ce moment de la vidéo, avec le son").clicked() {
                app.preview_sound(id);
            }
            let b = ui.add(Button::new("Remplacer par…").min_size(vec2(ui.available_width(), 30.0)));
            Popup::menu(&b).show(|ui| {
                ui.set_min_width(170.0);
                if let Some(d) = pick_sound(app, ui) {
                    app.sound_item(d, Then::Swap(id));
                }
                if ui.button("Un fichier…").clicked() {
                    app.ask_sound(Some(id));
                    ui.close();
                }
            });
        });
        volume(ui, &mut s.volume, at);
        switch(ui, "Couper le son", &mut s.muted);
    });
    let mut on = c.on;
    section(ui, "Moment", |ui| {
        match c.on {
            Some(h) => {
                ui.add(Label::new(stage::capital(&app.hook_name(h))).wrap());
                if let Hook::Enter(l) | Hook::Exit(l) = h {
                    let mut late = matches!(h, Hook::Exit(_));
                    if segmented(ui, &mut late, &[(false, "Arrivée"), (true, "Départ")]) {
                        on = Some(if late { Hook::Exit(l) } else { Hook::Enter(l) });
                    }
                }
                let mut nudge = c.nudge;
                let far = nudge.abs().max(1.0).min(cue::NUDGE);
                if slide64(ui, "Décalage", &mut nudge, -far, far)
                    && let Some(c) = &mut s.cue
                {
                    c.nudge = nudge;
                }
                if app.doc.project.unheard(s) {
                    ui.label(weak("Ce calque ne se voit pas : son bruitage se tait."));
                }
                if ui.add(Button::new("Détacher").min_size(vec2(ui.available_width(), 28.0)))
                    .on_hover_text("Le bruitage reste où il est, et ne suit plus rien").clicked()
                {
                    on = None;
                }
            }
            None => {
                let mut t = s.struck().unwrap_or(s.start);
                if slide64(ui, "Frappe à", &mut t, 0.0, app.doc.project.duration()) {
                    s.strike(t);
                }
                let b = ui.add(Button::new("Attacher à…").min_size(vec2(ui.available_width(), 28.0)));
                Popup::menu(&b.on_hover_text("Il suivra ce titre, cette photo ou ce passage")).show(|ui| {
                    ui.set_min_width(200.0);
                    let scene = app.doc.scene();
                    // Du plus proche de l'instant où il frappe au plus lointain.
                    let mut near: Vec<_> = scene.layers.iter().rev().filter(|l| !l.is_whole()).map(|l| ((arrives(l) - t).abs(), l.id)).collect();
                    near.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let hooks: Vec<Hook> = near.into_iter().map(|x| Hook::Enter(x.1)).collect();
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for h in hooks {
                            if ui.button(stage::capital(&app.hook_name(h))).clicked() {
                                on = Some(h);
                                ui.close();
                            }
                        }
                    });
                });
            }
        }
    });
    if on != c.on {
        // Les autres réglages d'abord : ils sont relus juste après.
        if let Some(d) = app.doc.sound_mut(id) {
            *d = s.clone();
        }
        app.doc.hook(id, on);
        *s = app.doc.sound_mut(id).unwrap().clone();
        if on.is_some() {
            app.preview_sound(id);
        }
    }
}

/// Un son, ou les morceaux d'un même son, sur une ligne.
fn row(app: &mut App, ui: &mut Ui, ids: &[u64], track: Rect, ax: Axis, first: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let list: Vec<Sound> = app.doc.project.sounds.iter().filter(|s| ids.contains(&s.id)).cloned().collect();
    let Some(s) = list.first() else { return };
    let id = s.id;
    list.iter().for_each(|s| net(app, ui, s, r, ax));
    if !ui.is_rect_visible(r) {
        return;
    }
    let on = list.iter().any(|s| app.doc.has(s.id));
    let silent = list.iter().all(|s| s.muted);
    let p = ui.painter().clone();
    if on {
        p.rect_filled(Rect::from_min_max(r.min + vec2(4.0, 1.0), pos2(track.right() + 6.0, r.bottom() - 1.0)), 6, Color32::from_rgb(0x2C, 0x2E, 0x22));
    }
    let head = Rect::from_min_max(r.min, pos2(track.left() - 4.0, r.bottom()));
    let button = |ui: &mut Ui, x: f32, i: Icon, tip: &str, c: Color32| {
        let q = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(22.0));
        let b = ui.interact(q, ui.scope_id().with((tip, id)), Sense::click());
        icon(ui.painter(), q.shrink(3.0), i, if b.hovered() { Color32::WHITE } else { c });
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        b.on_hover_text(tip).clicked()
    };
    let (ic, c) = if silent { (Icon::SpeakerOff, LIME) } else { (Icon::Speaker, Color32::from_gray(96)) };
    let mute = button(ui, head.left() + 20.0, ic, "Couper ou remettre ce son", c);
    let more = first && button(ui, head.right() - 14.0, Icon::Plus, "Ajouter un autre son", WEAK);
    let grab = Rect::from_min_max(pos2(head.left() + 34.0, r.top()), pos2(head.right() - 28.0, r.bottom()));
    let name = ui.interact(grab, ui.scope_id().with(("son", id)), Sense::click());
    if name.hovered() && !on {
        p.rect_filled(grab.shrink2(vec2(0.0, 2.0)), 6, CARD);
    }
    icon(&p, Rect::from_center_size(pos2(head.left() + 47.0, r.center().y), Vec2::splat(16.0)), Icon::Note, SOUND);
    let c = match (silent, on) {
        (true, _) => Color32::from_gray(100),
        (_, true) => Color32::WHITE,
        _ => TEXT,
    };
    let text = Rect::from_min_max(pos2(head.left() + 62.0, r.top()), grab.max);
    p.with_clip_rect(text.intersect(ui.clip_rect())).text(text.left_center(), Align2::LEFT_CENTER, &s.name, FontId::proportional(12.5), c);
    name.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Son {}", s.name)));
    if name.clicked() && ui.input(|i| i.modifiers.shift || i.modifiers.command) {
        ids.iter().for_each(|id| app.doc.toggle(*id));
    } else if name.clicked() || name.secondary_clicked() && !on {
        app.doc.choose(Some(id));
        if ids.len() > 1 {
            app.doc.choose_many(ids.to_vec());
        }
    }
    name.context_menu(|ui| menu(app, ui, id));
    blank(app, ui, r, track, ax, ("son vide", id));
    for s in &list {
        clip(app, ui, s, r, track, ax, app.doc.has(s.id));
    }
    if mute {
        app.doc.project.sounds.iter_mut().filter(|s| ids.contains(&s.id)).for_each(|s| s.muted = !silent);
    }
    if more {
        app.ask_sound(None);
    }
}

fn menu(app: &mut App, ui: &mut Ui, id: u64) {
    if app.doc.crowd() {
        return group::menu(app, ui);
    }
    ui.set_min_width(200.0);
    if app.doc.sel != Some(id) {
        app.doc.choose(Some(id));
    }
    let link = group::link_act(app);
    let beat = app.doc.sound().is_some_and(|s| app.doc.project.beat_of(s).is_some());
    let cue = app.doc.sound().and_then(|s| s.cue);
    if cue.is_none() && ui.add_enabled(beat, Button::new("Caler la vidéo sur le rythme")).clicked() {
        app.sync(id);
        ui.close();
    }
    if cue.is_none() && let Some(of) = app.doc.sound().map(|s| s.audio) && ui.button(care::offer(app, of)).clicked() {
        care::toggle(app, of);
        ui.close();
    }
    if cue.is_none() && let Some(of) = app.doc.sound().map(|s| s.audio) && ui.button("Couper par le texte").clicked() {
        app.open_words(Source::Sound(of));
        ui.close();
    }
    let spoken = app.doc.sound().is_some_and(|s| s.voice);
    let under = app.doc.sound().is_some_and(|s| s.under.is_some());
    if cue.is_none() && !spoken {
        let name = if under { "Ne plus baisser quand quelqu'un parle" } else { "Baisser quand quelqu'un parle" };
        if ui.button(name).clicked() {
            app.doc.sound_mut(id).into_iter().for_each(|s| s.under = (!under).then_some(UNDER));
            ui.close();
        }
    }
    if ui.button("Image clé de volume à la tête de lecture").clicked() {
        let t = app.doc.sound().map_or(0.0, |s| moment(app, s).t);
        app.doc.sound_mut(id).into_iter().for_each(|s| s.volume.toggle_key(t));
        ui.close();
    }
    if cue.is_some() && ui.button("Écouter").clicked() {
        app.preview_sound(id);
        ui.close();
    }
    if cue.is_some_and(|c| c.on.is_some()) && ui.button("Détacher").clicked() {
        app.doc.hook(id, None);
        ui.close();
    }
    if let Some((name, f)) = link && ui.button(name).clicked() {
        f(app);
        ui.close();
    }
    if ui.button(say("Couper à la tête de lecture (Ctrl+K)")).clicked() {
        app.split();
        ui.close();
    }
    if ui.button("Dupliquer").clicked() {
        app.doc.duplicate();
        ui.close();
    }
    if ui.button("Copier").clicked() {
        app.copy(&ui.ctx().clone());
        ui.close();
    }
    if ui.button("Coller").clicked() {
        app.paste();
        ui.close();
    }
    if ui.button("Remplacer…").clicked() {
        app.ask_sound(Some(id));
        ui.close();
    }
    if ui.button("Supprimer").clicked() {
        app.doc.delete(0.0);
        ui.close();
    }
}

fn clip(app: &mut App, ui: &mut Ui, s: &Sound, r: Rect, track: Rect, ax: Axis, on: bool) {
    let id = s.id;
    let Some(audio) = app.doc.project.audios.get(&s.audio).cloned() else { return };
    let total = audio.duration();
    let video = app.doc.project.duration();
    let x_of = |t: f64| ax.x(t);
    let end = app.doc.sound_end(s);
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    let p = ui.painter_at(zone.intersect(ui.clip_rect()));
    let bar = Rect::from_min_max(pos2(x_of(s.start), r.top() + 3.0), pos2(x_of(end), r.bottom() - 3.0));
    let seen = bar.intersect(zone);
    if !seen.is_positive() {
        return;
    }
    if app.timeline.blade {
        app.timeline.bars.push((seen.intersect(ui.clip_rect()), id, 0));
    }
    let base = if s.muted { Color32::from_gray(90) } else { SOUND };
    p.rect_filled(bar, 6, base.gamma_multiply(if on { 0.42 } else { 0.28 }));
    let dip = app.doc.project.ducking(s, false);
    // Volume entendu `t` secondes après le début du son.
    let loud = |t: f64| s.volume.at(t) * dip.as_ref().map_or(1.0, |d| d.at(s.start + t));
    p.add(wave(s, &heard(app, s.audio, &audio), end, seen, bar, |x| ax.t(x), &loud, base));
    // Les temps de la musique.
    for t in thinned(&app.doc.project.beats(s, end), ax.px) {
        let x = x_of(t);
        if seen.x_range().contains(x) {
            p.vline(x, bar.y_range().shrink(1.0), Stroke::new(1.0, Color32::from_white_alpha(130)));
        }
    }
    if on {
        p.rect_stroke(bar, 6, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }

    // Repères : bords des autres sons, tête de lecture, débuts des calques, temps de la musique.
    let mut marks = vec![0.0, video, app.time];
    marks.extend(app.timeline.marks.iter().map(|m| m.0));
    marks.extend(app.doc.project.sounds.iter().filter(|o| o.id != id).flat_map(|o| [o.start, app.doc.sound_end(o)]));
    // Une musique ne s'aimante pas à ses propres temps, qui bougent avec elle.
    let beats = app.timeline.beats.clone();
    let own = app.timeline.music == Some(id);
    let free = ui.input(|i| i.modifiers.shift);
    let snap = |t: f64| {
        let beat = beats.near(t, ax.px).filter(|_| !own);
        let mark = || nearest(marks.iter().copied(), t, (6.0 / ax.px) as f64);
        beat.or_else(mark).filter(|_| !free)
    };
    let sense = Sense::click_and_drag();
    let origin = |ui: &Ui, resp: &Response, v: f64| -> f64 {
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, v));
        }
        ui.data(|d| d.get_temp(resp.id)).unwrap_or(v)
    };
    let moved = |resp: &Response| (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64;
    let key = |k: &str| ui.scope_id().with((k, id));
    let (k_body, k_left, k_right, k_in, k_out) = (key("onde"), key("debut"), key("bout"), key("entree"), key("sortie"));

    let mut new = s.clone();
    group::chain(app, &p, bar.translate(vec2(-13.0, 1.0)), id);
    let body = ui.interact(seen, k_body, sense);
    if group::take(app, ui, &body, id) {
        return;
    }
    if body.dragged() {
        app.timeline.pulled = true;
        let v = origin(ui, &body, s.start) + moved(&body);
        let len = end - s.start;
        new.start = stick(v, len, snap).unwrap_or(v).within(0.0, (video - MIN_SOUND).max(0.0));
    }
    // Un bord hors de l'écran, ou d'une barre minuscule, n'a pas de poignée. Contre un voisin, chacun garde la sienne.
    let wide = bar.width() > 34.0;
    let edge = |x: f32| if wide { Rect::from_center_size(pos2(x, r.center().y), vec2(10.0, ROW)).intersect(zone) } else { Rect::NOTHING };
    let left = ui.interact(edge(bar.left() + 3.0), k_left, sense);
    if body.double_clicked() && let Some(at) = body.interact_pointer_pos() {
        let f = app.frame_len();
        let t = ((ax.t(at.x) / f).round() * f - s.start).within(0.0, end - s.start);
        let v = s.volume.at(t);
        new.volume.put_key(t, v);
    }
    if left.dragged() {
        let v = origin(ui, &left, s.start) + moved(&left);
        new.trim_start(snap(v).unwrap_or(v), total);
    }
    let right = ui.interact(edge(bar.right() - 3.0), k_right, sense);
    if right.dragged() {
        let v = origin(ui, &right, end) + moved(&right);
        let v = snap(v).unwrap_or(v);
        new.len = (v - s.start).within(MIN_SOUND, s.max_len(total).min((video - s.start).max(MIN_SOUND)));
    }
    if [&left, &right].iter().any(|h| h.hovered() || h.dragged()) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    // Le bord des clips liés suit, sauf avec Alt.
    for (h, edge) in [(&left, Edge::Start), (&right, Edge::End)] {
        if h.drag_started() {
            app.doc.commit();
            if ui.input(|i| i.modifiers.alt) { app.doc.choose_only(id) } else { app.doc.choose(Some(id)) }
        }
        if h.dragged() && h.total_drag_delta().is_some_and(|d| d.x != 0.0) && app.doc.sel == Some(id) && app.doc.many() {
            let to = if edge == Edge::Start { new.start } else { new.end() };
            app.doc.stretch_sound(id, edge, to);
            return;
        }
    }
    let len = end - s.start;
    let points = level(app, ui, &p, s, &dip, bar, seen, ax, on, &mut new);
    let knob = |x: f32, k: Id, tip: &str| {
        let q = Rect::from_center_size(pos2(x, bar.top() + 5.0), vec2(13.0, 13.0)).intersect(zone);
        let q = if wide { q } else { Rect::NOTHING };
        let k = ui.interact(q, k, sense);
        let hot = k.hovered() || k.dragged();
        if wide && (on || hot || body.hovered()) {
            p.circle(pos2(x, bar.top() + 2.0), if hot { 5.0 } else { 3.5 }, Color32::WHITE, Stroke::new(1.0, DARK));
        }
        k.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(tip)
    };
    let fade_in = (s.fade_in as f64).min(len);
    let a = knob(x_of(s.start + fade_in).max(bar.left() + 7.0), k_in, "Fondu d'entrée");
    let fade_out = (s.fade_out as f64).min(len);
    let b = knob(x_of(end - fade_out).min(bar.right() - 7.0), k_out, "Fondu de sortie");
    if a.dragged() {
        new.fade_in = (origin(ui, &a, fade_in) + moved(&a)).within(0.0, len) as f32;
    }
    if b.dragged() {
        new.fade_out = (origin(ui, &b, fade_out) - moved(&b)).within(0.0, len) as f32;
    }
    let note = match () {
        _ if body.dragged() || left.dragged() => Some(format!("{:.2} s", new.start)),
        _ if right.dragged() => Some(format!("{:.2} s", new.end())),
        _ if a.dragged() => Some(format!("{:.1} s", new.fade_in)),
        _ if b.dragged() => Some(format!("{:.1} s", new.fade_out)),
        _ => points,
    };
    if let Some(n) = note {
        let at = pos2(seen.center().x, bar.center().y);
        let g = p.layout_no_wrap(n, FontId::new(12.0, bold()), DARK);
        let q = Rect::from_center_size(at, g.size() + vec2(12.0, 6.0));
        p.rect_filled(q, 5, LIME);
        p.galley(q.min + vec2(6.0, 3.0), g, DARK);
    }
    if new != *s {
        app.doc.sel = Some(id);
        *app.doc.sound_mut(id).unwrap() = new;
    }
    body.context_menu(|ui| menu(app, ui, id));
}

/// Hauteur d'un volume sur la barre d'un son, de rien à 200 %. Les volumes faibles, plus délicats, ont plus de place.
fn height_of(v: f32, bar: Rect) -> f32 {
    bar.bottom() - 4.0 - (bar.height() - 8.0) * (v / 2.0).clamp(0.0, 1.0).sqrt()
}

fn level_at(y: f32, bar: Rect) -> f32 {
    2.0 * ((bar.bottom() - 4.0 - y) / (bar.height() - 8.0)).clamp(0.0, 1.0).powi(2)
}

/// La ligne du volume et ses points : ils se tirent dans tous les sens, un double-clic sur le son en pose un.
/// Rend ce qu'il faut écrire pendant le geste.
#[allow(clippy::too_many_arguments)]
fn level(app: &mut App, ui: &Ui, p: &Painter, s: &Sound, dip: &Option<Anim<f32>>, bar: Rect, seen: Rect, ax: Axis, on: bool, new: &mut Sound) -> Option<String> {
    let len = app.doc.sound_end(s) - s.start;
    let soft = |t: f64| dip.as_ref().map_or(1.0, |d| d.at(s.start + t));
    if !on && !s.volume.animated() && dip.is_none() {
        return None;
    }
    let line: Vec<Pos2> = (seen.left() as i32..=seen.right() as i32).step_by(2).map(|x| {
        let t = (ax.t(x as f32) - s.start).within(0.0, len);
        pos2(x as f32, height_of(s.volume.at(t) * soft(t), bar))
    }).collect();
    p.add(egui::Shape::line(line, Stroke::new(1.5, if on { LIME } else { Color32::from_white_alpha(170) })));
    let mut note = None;
    for (i, k) in s.volume.keys.iter().enumerate().filter(|(_, k)| (0.0..=len + 1e-6).contains(&k.t)) {
        let c = pos2(ax.x(s.start + k.t), height_of(k.v * soft(k.t), bar));
        let q = Rect::from_center_size(c, Vec2::splat(13.0)).intersect(seen.expand(4.0));
        if !q.is_positive() {
            continue;
        }
        let r = ui.interact(q, ui.scope_id().with(("volume", s.id, i)), Sense::click_and_drag());
        let hot = r.hovered() || r.dragged();
        let here = (app.time - s.start - k.t).abs() < app.frame_len() * 0.6;
        let size = Rect::from_center_size(c, Vec2::splat(if hot { 14.0 } else { 11.0 }));
        icon(p, size, Icon::DiamondFull, if here { LIME } else { Color32::WHITE });
        icon(p, size, Icon::Diamond, DARK);
        if r.drag_started() {
            ui.data_mut(|d| d.insert_temp(r.id, (k.t, c.y)));
        }
        if r.dragged() {
            let (t, y): (f64, f32) = ui.data(|d| d.get_temp(r.id)).unwrap_or((k.t, c.y));
            let pull = r.total_drag_delta().unwrap_or_default();
            // Un geste bien droit ne change que le volume, ou que le moment.
            let (dx, dy) = (if pull.x.abs() < 4.0 { 0.0 } else { pull.x }, if pull.y.abs() < 3.0 { 0.0 } else { pull.y });
            let lo = i.checked_sub(1).map_or(0.0, |j| s.volume.keys[j].t + 0.02);
            let hi = s.volume.keys.get(i + 1).map_or(len, |n| n.t - 0.02);
            let t = (t + (dx / ax.px) as f64).within(lo, hi.max(lo));
            let v = if dy == 0.0 { k.v } else { level_at(y + dy, bar) / soft(t).max(0.05) };
            // Le volume d'origine s'attrape facilement.
            let v = if dy != 0.0 && (v - 1.0).abs() < 0.07 { 1.0 } else { (v.min(2.0) * 100.0).round() / 100.0 };
            (new.volume.keys[i].t, new.volume.keys[i].v) = (t, if dy == 0.0 { k.v } else { v });
            note = Some(format!("{:.0} %", new.volume.keys[i].v * 100.0));
        } else if r.clicked() {
            app.doc.choose(Some(s.id));
            app.seek(s.start + k.t);
        }
        r.on_hover_text("Volume : tire en hauteur pour le changer, sur le côté pour le décaler. Clic : y aller.");
    }
    note
}

/// Ce qu'on entend vraiment de ce fichier : la voix améliorée, sauf quand on écoute l'original pour comparer.
fn heard(app: &App, id: u64, audio: &Arc<Audio>) -> Arc<Audio> {
    app.doc.project.care_of(id).filter(|_| app.raw != Some(id)).map_or(audio.clone(), |c| audio.cared_near(c))
}

/// Dessin de l'onde, à la hauteur réellement entendue : volume et fondus compris.
fn wave(s: &Sound, a: &Audio, end: f64, seen: Rect, bar: Rect, t_of: impl Fn(f32) -> f64, loud: &dyn Fn(f64) -> f32, c: Color32) -> Mesh {
    let mut m = Mesh::default();
    let (total, mid, half) = (a.duration(), bar.center().y, bar.height() / 2.0 - 2.0);
    let step = 2.0;
    let mut x = (seen.left() / step).floor() * step;
    while x < seen.right() {
        let (t, next) = (t_of(x).max(s.start), t_of(x + step).min(end));
        let (f, g) = (s.source(t - s.start, total), s.source(next - s.start, total));
        let v = if g >= f { a.peak(f, g) } else { a.peak(f, total).max(a.peak(0.0, g)) };
        let k = |d: f64, len: f32| if len > 0.0 { (d as f32 / len).clamp(0.0, 1.0) } else { 1.0 };
        let v = (v * loud(t - s.start) * k(next - s.start, s.fade_in) * k(end - t, s.fade_out)).min(1.0);
        // Les passages calmes restent lisibles.
        let h = (v.powf(0.7) * half).max(0.75);
        let r = Rect::from_min_max(pos2(x, mid - h), pos2(x + step * 0.75, mid + h)).intersect(seen);
        if r.is_positive() {
            m.add_colored_rect(r, c);
        }
        x += step;
    }
    m
}

fn clock(t: f64) -> String {
    let s = t.round() as u32;
    if s < 60 { format!("{t:.1} s") } else { format!("{} min {:02} s", s / 60, s % 60) }
}

/// Tempo lisible : « 120 », ou « 97.3 » quand il n'est pas rond.
pub fn tempo(b: Beat) -> String {
    if (b.bpm - b.bpm.round()).abs() < 0.05 { format!("{:.0}", b.bpm) } else { format!("{:.1}", b.bpm) }
}

/// Un coup sur « Taper le tempo ». Le premier lance la musique, les suivants comptent.
fn tap(app: &mut App, id: u64) {
    let Some(s) = app.doc.sound_mut(id).cloned() else { return };
    let Some(audio) = app.doc.project.audios.get(&s.audio).cloned() else { return };
    let end = app.doc.sound_end(&s);
    if !app.reading() {
        app.play = None;
        if app.time < s.start || app.time > end - 4.0 {
            app.seek(s.start);
        }
        app.tap = Tap { sound: id, at: Vec::new() };
        app.toggle_play();
        return;
    }
    if app.time < s.start || app.time > end {
        return;
    }
    let t = s.source(app.time - s.start, audio.duration());
    // Une longue pause, ou un retour au début, recommence le compte.
    if app.tap.sound != id || app.tap.at.last().is_some_and(|l| t <= *l || t - l > 2.5) {
        app.tap = Tap { sound: id, at: Vec::new() };
    }
    app.tap.at.push(t);
    if let Some(b) = Beat::tapped(&app.tap.at)
        && let Some(s) = app.doc.sound_mut(id)
    {
        s.beat = Some(audio.rhythm.near(b));
    }
}

fn fades(ui: &mut Ui, s: &mut Sound) {
    section(ui, "Fondus", |ui| {
        let far = if s.cue.is_some() { 2.0 } else { 10.0 };
        num(ui, "Entrée", &mut s.fade_in, 0.0..=far, 1.0, " s");
        num(ui, "Sortie", &mut s.fade_out, 0.0..=far, 1.0, " s");
        (s.fade_in, s.fade_out) = (s.fade_in.clamp(0.0, 60.0), s.fade_out.clamp(0.0, 60.0));
    });
}

/// L'instant de ce son sous la tête de lecture.
fn moment(app: &App, s: &Sound) -> At {
    At { t: (app.time - s.start).within(0.0, s.len), rec: app.rec }
}

/// L'image clé de volume sous la tête de lecture : son allure, et de quoi la retirer.
fn volume_key(ui: &mut Ui, s: &mut Sound, t: f64, frame: f64) {
    let Some(i) = s.volume.keys.iter().position(|k| (k.t - t).abs() < frame * 0.6) else { return };
    section(ui, "Image clé", |ui| {
        ui.label(weak("Volume, jusqu'à l'image clé suivante"));
        if let Some(e) = ease_grid(ui, Some(s.volume.keys[i].ease)) {
            s.volume.keys[i].ease = e;
        }
        if ui.button("Retirer cette image clé").clicked() {
            s.volume.remove_key(i);
        }
    });
}

/// Ce que fait ce son pendant qu'on parle. Vrai si on veut en faire des images clés.
fn duck(app: &App, ui: &mut Ui, s: &mut Sound) -> bool {
    let mut on = s.under.is_some();
    if switch(ui, "Baisser ce son", &mut on) {
        s.under = on.then_some(UNDER);
    }
    let Some(low) = &mut s.under else {
        ui.label(weak("Pour une musique : elle laisse la place à la voix, puis remonte toute seule."));
        return false;
    };
    num(ui, "Volume", low, 0.0..=100.0, 100.0, " %");
    *low = low.clamp(0.0, 1.0);
    let (list, late) = app.doc.project.spoken(false);
    let (from, to) = (s.start, app.doc.sound_end(s));
    let n = list.iter().filter(|p| p[1] > from && p[0] < to).count();
    ui.label(weak(match n {
        _ if late => "J'écoute où l'on parle…".into(),
        0 => "Personne ne parle pendant ce son : il ne baisse pas.".into(),
        1 => "Une prise de parole trouvée. Déplace la voix : la baisse la suit.".into(),
        n => format!("{n} prises de parole trouvées. Déplace une voix : la baisse la suit."),
    }));
    if late {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let b = Button::new("Transformer en images clés").min_size(vec2(ui.available_width(), 30.0));
    n > 0 && !late && ui.add(b).on_hover_text("Pour retoucher chaque baisse à la main. Elle ne suivra plus la voix.").clicked()
}

/// Réglages du son choisi.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(mut s) = app.doc.sound().cloned() else { return };
    let before = s.clone();
    let total = app.doc.sound_length(&s);
    let video = app.doc.project.duration();
    let (mut delete, mut copy, mut replace, mut looped) = (false, false, false, s.looped);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 28.0), Sense::hover());
        icon(ui.painter(), r.shrink2(vec2(1.0, 4.0)), Icon::Note, SOUND);
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            delete = icon_button(ui, Icon::Trash, "Supprimer (Suppr)").clicked();
            copy = icon_button(ui, Icon::Copy, &say("Dupliquer (Ctrl+D)")).clicked();
            let e = TextEdit::singleline(&mut s.name)
                .desired_width(ui.available_width() - 8.0)
                .font(FontId::new(14.0, bold()))
                .background_color(PANEL);
            ui.add(e).on_hover_text("Nom du son");
        });
    });
    if s.cue.is_some() {
        cue_panel(app, ui, &mut s);
        fades(ui, &mut s);
        let id = s.id;
        if app.doc.sound().is_some_and(|now| *now != s) {
            *app.doc.sound_mut(id).unwrap() = s;
            app.doc.project.place_cues();
        }
        if delete {
            app.doc.delete(0.0);
        } else if copy {
            app.doc.duplicate();
        }
        return;
    }
    let at = moment(app, &s);
    let mut settle = false;
    section(ui, "Son", |ui| {
        let b = Button::new("Remplacer le son…").min_size(vec2(ui.available_width(), 30.0));
        replace = ui.add(b).on_hover_text("Le nouveau son garde la place et les réglages").clicked();
        volume(ui, &mut s.volume, at);
        switch(ui, "Couper le son", &mut s.muted);
        switch(ui, "Répéter jusqu'à la fin de la vidéo", &mut looped);
        ui.label(weak(format!("Fichier de {}", clock(total))));
    });
    volume_key(ui, &mut s, at.t, app.frame_len());
    if !s.voice {
        section(ui, "Quand quelqu'un parle", |ui| settle = duck(app, ui, &mut s));
    }
    let mut words = false;
    section(ui, "Voix", |ui| {
        care::tools(app, ui, s.audio);
        ui.add_space(4.0);
        captions::button(app, ui, Source::Sound(s.audio));
        ui.label(weak(if s.voice {
            "Les mots de la vidéo sont calés sur cette voix."
        } else {
            "Si c'est ta voix, chaque mot de ta phrase peut apparaître quand tu le dis."
        }));
        let name = if s.voice { "Refaire le calage des mots…" } else { "Caler les mots sur ce son…" };
        words = ui.add(Button::new(name).min_size(vec2(ui.available_width(), 30.0))).clicked();
    });
    let beat = app.doc.project.beat_of(&s);
    let (mut sync, mut hit) = (false, false);
    // Un bruitage n'a pas de rythme à montrer.
    if !s.voice && (beat.is_some() || total > 6.0) {
        let on = app.tap.sound == s.id && app.reading();
        let audio = app.doc.project.audios.get(&s.audio).cloned();
        let taps = on.then_some(app.tap.at.len());
        section(ui, "Rythme", |ui| {
            if let (Some(b), Some(a)) = (beat, &audio) {
                ui.horizontal(|ui| {
                    ui.label(strong(tempo(b), 20.0));
                    ui.label(weak("temps par minute"));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let twice = Button::new("× 2").min_size(vec2(36.0, 26.0));
                        if ui.add_enabled(b.bpm <= 150.0, twice).on_hover_text("Compter deux fois plus vite").clicked() {
                            s.beat = Some(Beat { bpm: b.bpm * 2.0, ..b });
                        }
                        let half = Button::new("÷ 2").min_size(vec2(36.0, 26.0));
                        if ui.add_enabled(b.bpm >= 60.0, half).on_hover_text("Compter deux fois moins vite").clicked() {
                            s.beat = Some(a.rhythm.halve(b));
                        }
                    });
                });
                sync = primary(ui, "Caler sur le rythme", 34.0).clicked();
                ui.label(weak(say("Les coupes et l'arrivée des calques vont sur le temps le plus proche. Ctrl+Z annule tout.")));
            } else {
                ui.label(weak("Pas de rythme net dans ce son. S'il y en a un, tape-le toi-même en écoutant."));
            }
            let text = match taps {
                None => "Taper le tempo".to_string(),
                Some(n @ 0..4) => format!("Clique ici sur chaque temps : {n} / 4"),
                Some(_) => "C'est bon. Continue pour affiner".to_string(),
            };
            let b = ui.add(Button::new(text).selected(on).min_size(vec2(ui.available_width(), 30.0)));
            // À l'appui, pas au relâchement : c'est l'instant du coup qui compte.
            hit = b.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
            b.on_hover_text("Lance la musique, puis clique en rythme");
        });
    }
    section(ui, "Place dans la vidéo", |ui| {
        slide64(ui, "Début", &mut s.start, 0.0, (video - MIN_SOUND).max(0.0));
        if !s.looped && total > MIN_SOUND {
            let mut skip = s.offset;
            if slide64(ui, "Sauter", &mut skip, 0.0, total - MIN_SOUND) {
                // La fin du fichier ne bouge pas : on entend plus ou moins de musique.
                s.len = (s.len - (skip - s.offset)).within(MIN_SOUND, total - skip);
                s.offset = skip;
            }
            ui.label(weak("« Sauter » passe le début du fichier, une intro trop longue par exemple."));
        }
    });
    fades(ui, &mut s);
    let id = s.id;
    if s != before && let Some(d) = app.doc.sound_mut(id) {
        *d = s;
    }
    if looped != before.looped {
        app.doc.loop_sound(id, looped);
    }
    if settle && app.doc.project.settle_ducking(id) {
        app.say("La baisse est devenue des images clés : tire les points sur le son pour les changer.");
    }
    if hit {
        tap(app, id);
    }
    if words {
        app.open_voice(Some(id));
    }
    if sync {
        app.sync(id);
    }
    if delete {
        app.doc.delete(0.0);
    } else if copy {
        app.doc.duplicate();
    } else if replace {
        app.ask_sound(Some(id));
    }
}
