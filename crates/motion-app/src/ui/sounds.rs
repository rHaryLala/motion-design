//! Les sons : leur piste sous les calques, et leurs réglages à droite.
//! Un son appartient à toute la vidéo ; la piste montre ce qu'on en entend dans la scène affichée.

use super::inspector::{num, section, slide64};
use super::timeline::{Axis, nearest, stick, thinned};
use crate::app::App;
use crate::theme::*;
use eframe::egui::{self, *};
use motion_core::{Beat, Sound};
use motion_core::audio::MIN_SOUND;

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
    match app.doc.project.sounds.len() {
        0 => EMPTY,
        n => (n as f32 * ROW + 6.0).min((room * 0.55).max(ROW + 6.0)),
    }
}

pub(super) fn lane(app: &mut App, ui: &mut Ui, area: Rect, track: Rect, ax: Axis) {
    ui.painter().rect_filled(area, 0, Color32::from_rgb(0x16, 0x16, 0x19));
    ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, LINE));
    if app.doc.project.sounds.is_empty() {
        let r = area.shrink2(vec2(10.0, 5.0));
        let resp = ui.interact(r, Id::unique("ajouter un son"), Sense::click());
        let c = if resp.hovered() { TEXT } else { WEAK };
        if resp.hovered() {
            ui.painter().rect_filled(r, 6, CARD);
        }
        icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(12.0, 0.0), Vec2::splat(17.0)), Icon::Note, SOUND);
        let s = "Ajouter une musique ou un son : clique, ou glisse un fichier depuis l'Explorateur";
        ui.painter().text(r.left_center() + vec2(28.0, 0.0), Align2::LEFT_CENTER, s, FontId::proportional(12.5), c);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Ajouter une musique ou un son"));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.ask_sound(None);
        }
        return;
    }
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(0.0, 3.0))));
    ScrollArea::vertical().id_salt("sons").auto_shrink([false, false]).show(&mut ui, |ui| {
        let ids: Vec<u64> = app.doc.project.sounds.iter().map(|s| s.id).collect();
        for (i, id) in ids.into_iter().enumerate() {
            row(app, ui, id, track, ax, i == 0);
        }
    });
}

fn row(app: &mut App, ui: &mut Ui, id: u64, track: Rect, ax: Axis, first: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let Some(s) = app.doc.sound_mut(id).cloned() else { return };
    if !ui.is_rect_visible(r) {
        return;
    }
    let on = app.doc.sel == Some(id);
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
    let (ic, c) = if s.muted { (Icon::SpeakerOff, LIME) } else { (Icon::Speaker, Color32::from_gray(96)) };
    let mute = button(ui, head.left() + 20.0, ic, "Couper ou remettre ce son", c);
    let more = first && button(ui, head.right() - 14.0, Icon::Plus, "Ajouter un autre son", WEAK);
    let grab = Rect::from_min_max(pos2(head.left() + 34.0, r.top()), pos2(head.right() - 28.0, r.bottom()));
    let name = ui.interact(grab, ui.scope_id().with(("son", id)), Sense::click());
    if name.hovered() && !on {
        p.rect_filled(grab.shrink2(vec2(0.0, 2.0)), 6, CARD);
    }
    icon(&p, Rect::from_center_size(pos2(head.left() + 47.0, r.center().y), Vec2::splat(16.0)), Icon::Note, SOUND);
    let c = match (s.muted, on) {
        (true, _) => Color32::from_gray(100),
        (_, true) => Color32::WHITE,
        _ => TEXT,
    };
    let text = Rect::from_min_max(pos2(head.left() + 62.0, r.top()), grab.max);
    p.with_clip_rect(text.intersect(ui.clip_rect())).text(text.left_center(), Align2::LEFT_CENTER, &s.name, FontId::proportional(12.5), c);
    name.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Son {}", s.name)));
    if name.clicked() || name.secondary_clicked() {
        app.doc.sel = Some(id);
    }
    name.context_menu(|ui| menu(app, ui, id));
    clip(app, ui, &s, r, track, ax, on);
    if mute && let Some(s) = app.doc.sound_mut(id) {
        s.muted = !s.muted;
    }
    if more {
        app.ask_sound(None);
    }
}

fn menu(app: &mut App, ui: &mut Ui, id: u64) {
    ui.set_min_width(200.0);
    app.doc.sel = Some(id);
    let t = app.scene_time();
    let beat = app.doc.sound().is_some_and(|s| app.doc.project.beat_of(s).is_some());
    if ui.add_enabled(beat, Button::new("Caler la vidéo sur le rythme")).clicked() {
        app.sync(id);
        ui.close();
    }
    if ui.button("Couper à la tête de lecture (S)").clicked() {
        app.doc.split(t);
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
        app.doc.paste(t);
        ui.close();
    }
    if ui.button("Remplacer…").clicked() {
        app.ask_sound(Some(id));
        ui.close();
    }
    if ui.button("Supprimer").clicked() {
        app.doc.delete();
        ui.close();
    }
}

fn clip(app: &mut App, ui: &mut Ui, s: &Sound, r: Rect, track: Rect, ax: Axis, on: bool) {
    let id = s.id;
    let Some(audio) = app.doc.project.audios.get(&s.audio).cloned() else { return };
    let total = audio.duration();
    let from = app.doc.project.scene_start(app.doc.scene);
    let video = app.doc.project.duration();
    // La règle compte depuis le début de la scène, le son depuis le début de la vidéo.
    let x_of = |t: f64| ax.x(t - from);
    let end = app.doc.sound_end(s);
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    let p = ui.painter_at(zone.intersect(ui.clip_rect()));
    let bar = Rect::from_min_max(pos2(x_of(s.start), r.top() + 3.0), pos2(x_of(end), r.bottom() - 3.0));
    let seen = bar.intersect(zone);
    if !seen.is_positive() {
        // Rien à entendre dans cette scène : on dit où se trouve le son.
        let s = if s.start >= from { "Plus loin dans la vidéo" } else { "Terminé avant cette scène" };
        p.text(pos2(zone.left() + 10.0, r.center().y), Align2::LEFT_CENTER, s, FontId::proportional(11.5), Color32::from_gray(110));
        return;
    }
    let base = if s.muted { Color32::from_gray(90) } else { SOUND };
    p.rect_filled(bar, 6, base.gamma_multiply(if on { 0.42 } else { 0.28 }));
    p.add(wave(s, &audio, end, seen, bar, |x| ax.t(x) + from, base));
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

    // Repères : bords des scènes et des autres sons, tête de lecture, débuts des calques, temps de la musique.
    let mut marks = vec![0.0, video, app.time];
    marks.extend((0..app.doc.project.scenes.len()).map(|i| app.doc.project.scene_start(i)));
    marks.extend(app.doc.scene().layers.iter().map(|l| from + l.start));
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
    let body = ui.interact(seen, k_body, sense);
    if body.clicked() || body.drag_started() || body.secondary_clicked() {
        app.doc.sel = Some(id);
    }
    if body.dragged() {
        let v = origin(ui, &body, s.start) + moved(&body);
        let len = end - s.start;
        new.start = stick(v, len, snap).unwrap_or(v).clamp(0.0, (video - MIN_SOUND).max(0.0));
    }
    // Un bord hors de l'écran n'a pas de poignée.
    let edge = |x: f32| Rect::from_center_size(pos2(x, r.center().y), vec2(10.0, ROW)).intersect(zone);
    let left = ui.interact(edge(bar.left()), k_left, sense);
    if left.dragged() {
        let v = origin(ui, &left, s.start) + moved(&left);
        new.trim_start(snap(v).unwrap_or(v), total);
    }
    let right = ui.interact(edge(bar.right()), k_right, sense);
    if right.dragged() {
        let v = origin(ui, &right, end) + moved(&right);
        let v = snap(v).unwrap_or(v);
        new.len = (v - s.start).clamp(MIN_SOUND, s.max_len(total).min((video - s.start).max(MIN_SOUND)));
    }
    if [&left, &right].iter().any(|h| h.hovered() || h.dragged()) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    let len = end - s.start;
    let knob = |x: f32, k: Id, tip: &str| {
        let q = Rect::from_center_size(pos2(x, bar.top() + 5.0), vec2(13.0, 13.0)).intersect(zone);
        let k = ui.interact(q, k, sense);
        let hot = k.hovered() || k.dragged();
        if on || hot || body.hovered() {
            p.circle(pos2(x, bar.top() + 2.0), if hot { 5.0 } else { 3.5 }, Color32::WHITE, Stroke::new(1.0, DARK));
        }
        k.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(tip)
    };
    let fade_in = (s.fade_in as f64).min(len);
    let a = knob(x_of(s.start + fade_in).max(bar.left() + 7.0), k_in, "Fondu d'entrée");
    let fade_out = (s.fade_out as f64).min(len);
    let b = knob(x_of(end - fade_out).min(bar.right() - 7.0), k_out, "Fondu de sortie");
    if a.dragged() {
        new.fade_in = (origin(ui, &a, fade_in) + moved(&a)).clamp(0.0, len) as f32;
    }
    if b.dragged() {
        new.fade_out = (origin(ui, &b, fade_out) - moved(&b)).clamp(0.0, len) as f32;
    }
    let note = match () {
        _ if body.dragged() || left.dragged() => Some(format!("{:.2} s", new.start)),
        _ if right.dragged() => Some(format!("{:.2} s", new.end())),
        _ if a.dragged() => Some(format!("{:.1} s", new.fade_in)),
        _ if b.dragged() => Some(format!("{:.1} s", new.fade_out)),
        _ => None,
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

/// Dessin de l'onde, à la hauteur réellement entendue : volume et fondus compris.
fn wave(s: &Sound, a: &motion_core::Audio, end: f64, seen: Rect, bar: Rect, t_of: impl Fn(f32) -> f64, c: Color32) -> Mesh {
    let mut m = Mesh::default();
    let (total, mid, half) = (a.duration(), bar.center().y, bar.height() / 2.0 - 2.0);
    let step = 2.0;
    let mut x = (seen.left() / step).floor() * step;
    while x < seen.right() {
        let (t, next) = (t_of(x).max(s.start), t_of(x + step).min(end));
        let (f, g) = (s.source(t - s.start, total), s.source(next - s.start, total));
        let v = if g >= f { a.peak(f, g) } else { a.peak(f, total).max(a.peak(0.0, g)) };
        let k = |d: f64, len: f32| if len > 0.0 { (d as f32 / len).clamp(0.0, 1.0) } else { 1.0 };
        let v = (v * s.volume * k(next - s.start, s.fade_in) * k(end - t, s.fade_out)).min(1.0);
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
            copy = icon_button(ui, Icon::Copy, "Dupliquer (Ctrl+D)").clicked();
            let e = TextEdit::singleline(&mut s.name)
                .desired_width(ui.available_width() - 8.0)
                .font(FontId::new(14.0, bold()))
                .background_color(PANEL);
            ui.add(e).on_hover_text("Nom du son");
        });
    });
    section(ui, "Son", |ui| {
        let b = Button::new("Remplacer le son…").min_size(vec2(ui.available_width(), 30.0));
        replace = ui.add(b).on_hover_text("Le nouveau son garde la place et les réglages").clicked();
        num(ui, "Volume", &mut s.volume, 0.0..=200.0, 100.0, " %");
        s.volume = s.volume.clamp(0.0, 4.0);
        switch(ui, "Couper le son", &mut s.muted);
        switch(ui, "Répéter jusqu'à la fin de la vidéo", &mut looped);
        ui.label(weak(format!("Fichier de {}", clock(total))));
    });
    let beat = app.doc.project.beat_of(&s);
    let (mut sync, mut hit) = (false, false);
    // Un bruitage n'a pas de rythme à montrer.
    if beat.is_some() || total > 6.0 {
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
                ui.label(weak("Les scènes et l'arrivée des calques vont sur le temps le plus proche. Ctrl+Z annule tout."));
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
                s.len = (s.len - (skip - s.offset)).clamp(MIN_SOUND, total - skip);
                s.offset = skip;
            }
            ui.label(weak("« Sauter » passe le début du fichier, une intro trop longue par exemple."));
        }
    });
    section(ui, "Fondus", |ui| {
        num(ui, "Entrée", &mut s.fade_in, 0.0..=10.0, 1.0, " s");
        num(ui, "Sortie", &mut s.fade_out, 0.0..=10.0, 1.0, " s");
        (s.fade_in, s.fade_out) = (s.fade_in.clamp(0.0, 60.0), s.fade_out.clamp(0.0, 60.0));
    });
    let id = s.id;
    if s != before && let Some(d) = app.doc.sound_mut(id) {
        *d = s;
    }
    if looped != before.looped {
        app.doc.loop_sound(id, looped);
    }
    if hit {
        tap(app, id);
    }
    if sync {
        app.sync(id);
    }
    if delete {
        app.doc.delete();
    } else if copy {
        app.doc.duplicate();
    } else if replace {
        app.ask_sound(Some(id));
    }
}
