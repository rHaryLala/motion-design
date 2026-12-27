//! En bas : la bande des scènes, les calques de la scène affichée sur leur règle de temps, et les sons.

use super::{camera, captions, dropped, film, hovering, passage, sounds, stage};
use crate::app::{App, NO_CUT, Then, joint_name};
use crate::doc::{Drag, Element};
use crate::engine::preview_fps;
use crate::join::{Joint, spread};
use crate::keys::say;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{follow, Hook, Kind, Layer, MIN_SCENE, Prop, TransitionKind};
use std::sync::Arc;

pub struct State {
    zoom: f32,
    /// Décalage horizontal, en secondes.
    from: f64,
    rename: Option<(u64, String)>,
    /// La lame : un clic coupe au lieu de choisir.
    pub blade: bool,
    /// Ce que la lame peut couper dans l'image en cours : place, numéro, morceau.
    pub(super) bars: Vec<(Rect, u64, usize)>,
    /// Grossissement demandé au clavier ; rien : tout voir.
    pub zoom_by: Option<Option<f32>>,
    /// Dernier calque choisi, pour l'amener à l'écran quand le choix change.
    seen: Option<u64>,
    /// Passage de la vidéo à amener à l'écran.
    pub(super) reveal: Option<(f64, f64)>,
    /// Musique qui donne le rythme de la vidéo, et ses temps, comptés depuis le début de la vidéo.
    pub(super) music: Option<u64>,
    pub(super) beats: Arc<Beats>,
}

impl State {
    /// Change le nom du calque choisi, dans sa ligne.
    pub fn rename(&mut self, doc: &crate::doc::Doc) {
        self.rename = doc.layer().map(|l| (l.id, l.name.clone()));
    }
}

/// Temps d'une musique, dans l'ordre.
#[derive(Default)]
pub(super) struct Beats(Vec<f64>);

impl Beats {
    /// Temps assez proche de `t` pour l'attirer. Quand ils sont serrés, l'attirance faiblit.
    pub(super) fn near(&self, t: f64, px: f32) -> Option<f64> {
        let gap = self.0.get(..2).map_or(f64::MAX, |b| b[1] - b[0]);
        nearest(self.0.iter().copied(), t, (10.0 / px as f64).min(gap / 4.0))
    }
}

impl Default for State {
    fn default() -> Self {
        State { zoom: 1.0, from: 0.0, rename: None, blade: false, bars: Vec::new(), zoom_by: None, seen: None, reveal: None, music: None, beats: Default::default() }
    }
}

pub(super) const NAMES: f32 = 216.0;
pub(super) const ROW: f32 = 27.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    scenes(app, ui);
    let line = ui.available_rect_before_wrap();
    ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0, LINE));
    layers(app, ui);
}

// ---------------------------------------------------------------- scènes

fn scenes(app: &mut App, ui: &mut Ui) {
    let strip = Rect::from_min_size(ui.available_rect_before_wrap().min, vec2(ui.available_width(), 92.0));
    let mut cards: Vec<Rect> = Vec::new();
    ui.allocate_ui(strip.size(), |ui| {
        ui.set_min_height(92.0);
        ScrollArea::horizontal().id_salt("bande").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                let n = app.doc.project.scenes.len();
                for i in 0..n {
                    // Une suppression au milieu de la boucle raccourcit la liste.
                    if i < app.doc.project.scenes.len() {
                        cards.push(scene_card(app, ui, i));
                    }
                    if i + 1 < app.doc.project.scenes.len() {
                        transition(app, ui, i);
                    }
                }
                ui.add_space(8.0);
                let (r, resp) = ui.allocate_exact_size(vec2(44.0, 64.0), Sense::click());
                ui.painter().rect_filled(r, 8, if resp.hovered() { HOVER } else { CARD });
                icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(20.0)), Icon::Plus, LIME);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Ajouter une scène"));
                if resp.on_hover_text("Ajouter une scène vide. Les modèles sont dans l'onglet Scènes.").clicked() {
                    let at = app.doc.project.scenes.len();
                    app.doc.add_scene(at);
                    app.go_scene(at);
                }
                ui.add_space(16.0);
            });
        });
    });

    // Une transition ou un bruitage va au passage le plus proche.
    if let Some((item, at)) = hovering(ui, strip).filter(|(d, _)| d.is_sound() || matches!(d, Drag::Pass(_))) {
        let mids = cards.windows(2).map(|c| (c[0].right() + c[1].left()) / 2.0).enumerate();
        let near = mids.min_by(|a, b| (a.1 - at.x).abs().total_cmp(&(b.1 - at.x).abs()));
        let on = near.map(|(i, _)| Hook::Scene(app.doc.project.scenes[i].id));
        if let (Some((_, x)), Some(h)) = (near, on) {
            let r = Rect::from_center_size(pos2(x, strip.center().y), vec2(30.0, 74.0));
            ui.painter().rect(r, 8, LIME.gamma_multiply(0.15), Stroke::new(2.0, LIME), StrokeKind::Inside);
            let x = x.clamp(strip.left() + 140.0, (strip.right() - 140.0).max(strip.left() + 140.0));
            let what = match (item, near) {
                (Drag::Pass(_), Some((i, _))) => joint_name(Joint::Scenes(i)),
                _ => app.hook_name(h),
            };
            stage::tag(ui.painter(), pos2(x, strip.top() + 9.0), &stage::capital(&what));
        }
        if dropped(ui, strip, |_| true).is_some() {
            if let Drag::Pass(k) = item {
                match near {
                    Some((i, _)) => app.join(k, Joint::Scenes(i)),
                    None => app.fail(NO_CUT),
                }
                return;
            }
            match on {
                Some(_) => app.sound_item(item, Then::Put(on, 0.0)),
                None => app.fail("Il faut deux scènes : le bruitage accompagne le passage de l'une à l'autre"),
            }
        }
        return;
    }

    // Dépôt : ranger une scène, ou ajouter un modèle, entre deux cartes.
    let ok = |d: &Drag| matches!(d, Drag::Scene(_) | Drag::Template(_));
    if let Some((_, at)) = hovering(ui, strip).filter(|(d, _)| ok(d)) {
        let slot = cards.iter().filter(|c| c.center().x < at.x).count();
        let x = match (slot.checked_sub(1).and_then(|i| cards.get(i)), cards.get(slot)) {
            (Some(a), Some(b)) => (a.right() + b.left()) / 2.0,
            (Some(a), None) => a.right() + 6.0,
            (None, Some(b)) => b.left() - 6.0,
            _ => strip.left() + 8.0,
        };
        let r = Rect::from_center_size(pos2(x, strip.center().y), vec2(4.0, 74.0));
        ui.painter().rect_filled(r, 2, LIME);
        match dropped(ui, strip, ok) {
            Some((Drag::Scene(id), _)) => {
                app.doc.move_scene(id, slot);
                let i = app.doc.scene;
                app.go_scene(i);
            }
            Some((Drag::Template(t), _)) => {
                app.doc.add_template(t, slot);
                app.go_scene(slot);
            }
            _ => {}
        }
    }
}

fn scene_card(app: &mut App, ui: &mut Ui, i: usize) -> Rect {
    let (w, h) = (app.doc.project.width as f32, app.doc.project.height as f32);
    let ih = 58.0;
    let iw = (ih * w / h).round();
    let (r, resp) = ui.allocate_exact_size(vec2(iw.max(46.0) + 8.0, 78.0), Sense::click_and_drag());
    let on = app.doc.scene == i;
    let s = &app.doc.project.scenes[i];
    let (id, dur, name) = (s.id, s.duration, s.name.clone());
    let p = ui.painter();
    if on || resp.hovered() {
        p.rect_filled(r, 8, if on { HOVER } else { CARD });
    }
    let img = Rect::from_center_size(pos2(r.center().x, r.top() + 4.0 + ih / 2.0), vec2(iw, ih));
    checker(p, img, 6.0);
    if let Some(t) = app.scene_thumb(i) {
        p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    if on {
        p.rect_stroke(img, 2, Stroke::new(2.0, LIME), StrokeKind::Outside);
        // Avancée de la lecture dans la scène.
        let f = (app.scene_time() / dur).clamp(0.0, 1.0) as f32;
        p.rect_filled(Rect::from_min_size(img.left_bottom() - vec2(0.0, 3.0), vec2(img.width() * f, 3.0)), 0, LIME);
    }
    let label = format!("{}  {dur:.1} s", i + 1);
    let c = if on { TEXT } else { WEAK };
    p.text(pos2(r.center().x, r.bottom() - 8.0), Align2::CENTER_CENTER, label, FontId::proportional(10.5), c);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Scène {} : {name}", i + 1)));
    resp.dnd_set_drag_payload(Drag::Scene(id));
    if resp.clicked() {
        app.play = None;
        app.doc.sel = None;
        app.go_scene(i);
    }
    let resp = if DragAndDrop::has_any_payload(ui.ctx()) { resp } else { resp.on_hover_text(name) };
    resp.context_menu(|ui| {
        ui.set_min_width(180.0);
        if ui.button("Dupliquer la scène").clicked() {
            app.doc.duplicate_scene(i);
            app.go_scene(i + 1);
            ui.close();
        }
        if ui.button("Ajouter une scène vide après").clicked() {
            app.doc.add_scene(i + 1);
            app.go_scene(i + 1);
            ui.close();
        }
        if ui.add_enabled(app.doc.project.scenes.len() > 1, Button::new("Supprimer la scène")).clicked() {
            app.doc.delete_scene(i);
            let k = app.doc.scene;
            app.go_scene(k);
            ui.close();
        }
    });
    r
}

/// Pastille entre deux scènes : choix de la transition.
fn transition(app: &mut App, ui: &mut Ui, i: usize) {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 64.0), Sense::click());
    let t = app.doc.project.scenes[i].transition.clone();
    let c = r.center() - vec2(0.0, 6.0);
    let hot = resp.hovered() || resp.context_menu_opened();
    ui.painter().circle_filled(c, 10.0, if hot { HOVER } else { CARD });
    let (ic, col) = if t.kind == TransitionKind::Cut { (Icon::Plus, WEAK) } else { (Icon::Swap, LIME) };
    icon(ui.painter(), Rect::from_center_size(c, Vec2::splat(13.0)), ic, col);
    let id = app.doc.project.scenes[i].id;
    let heard = |s: &&motion_core::Sound| s.cue.is_some_and(|c| c.on == Some(Hook::Scene(id)));
    let with = app.doc.project.sounds.iter().find(heard).map(|s| s.name.clone());
    if with.is_some() {
        icon(ui.painter(), Rect::from_center_size(c + vec2(0.0, 19.0), Vec2::splat(13.0)), Icon::Note, SOUND);
    }
    let name = t.kind.label();
    let name = with.map_or(name.to_string(), |s| format!("{name}, avec « {s} »"));
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Transition : {name}")));
    let resp = resp.on_hover_text(format!("Transition : {name}"));
    Popup::menu(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(310.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(strong("Transition", 14.0));
        let most = ui.ctx().content_rect().height() - 90.0;
        let changed = ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, |ui| transition_controls(app, ui, i)).inner;
        if changed {
            app.show_join(Hook::Scene(id));
        }
    });
}

/// Réglages de la transition qui suit la scène `i`. Renvoie vrai après un changement net.
pub fn transition_controls(app: &mut App, ui: &mut Ui, i: usize) -> bool {
    let s = &app.doc.project.scenes[i];
    let (mut t, on) = (s.transition.clone(), Hook::Scene(s.id));
    let changed = passage::controls(app, ui, &mut t, on);
    app.doc.project.scenes[i].transition = t;
    changed
}

// ---------------------------------------------------------------- calques

/// Correspondance entre le temps de la scène et les positions à l'écran.
#[derive(Clone, Copy)]
pub(super) struct Axis {
    x0: f32,
    from: f64,
    pub(super) px: f32,
}

impl Axis {
    pub(super) fn x(self, t: f64) -> f32 {
        self.x0 + ((t - self.from) as f32) * self.px
    }

    pub(super) fn t(self, x: f32) -> f64 {
        self.from + ((x - self.x0) / self.px) as f64
    }
}

fn layers(app: &mut App, ui: &mut Ui) {
    let all = ui.available_rect_before_wrap();
    let dur = app.doc.scene().duration;
    let track = Rect::from_min_max(pos2(all.left() + NAMES, all.top()), all.max - vec2(14.0, 0.0));

    // Ctrl+molette : zoom autour de la souris ; molette horizontale ou Maj : défilement.
    let base = (track.width() - 16.0).max(50.0) / dur as f32;
    // Une longue vidéo se grossit jusqu'à voir chaque mot.
    let most = (240.0 / base).max(30.0);
    if let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| track.contains(*m)) {
        // Alt + molette grossit aussi, comme dans Premiere Pro ; la liste des calques ne défile pas en même temps.
        let (z, s) = ui.input_mut(|i| {
            if i.modifiers.alt && !i.modifiers.command {
                let y = std::mem::take(&mut i.smooth_scroll_delta).y;
                return ((y / 200.0).exp(), Vec2::ZERO);
            }
            (i.zoom_delta(), i.smooth_scroll_delta())
        });
        let st = &mut app.timeline;
        if z != 1.0 {
            let old = Axis { x0: track.left() + 4.0, from: st.from, px: base * st.zoom };
            let t = old.t(m.x);
            st.zoom = (st.zoom * z).clamp(1.0, most);
            st.from = t - ((m.x - old.x0) / (base * st.zoom)) as f64;
        }
        st.from -= (s.x / (base * st.zoom)) as f64;
    }
    zoom_buttons(app, ui, pos2(track.left(), all.top() + 13.0), dur, most);
    let visible = dur / app.timeline.zoom as f64;
    let (now, start) = (app.scene_time(), app.doc.project.scene_start(app.doc.scene));
    if let Some(from) = app.timeline.reveal.take().and_then(|(a, b)| turned(app.timeline.from, visible, a - start, b - start)) {
        app.timeline.from = from;
    } else if app.reading() && turned(app.timeline.from, visible, now, now).is_some() {
        // La vue tourne la page pour suivre la lecture.
        app.timeline.from = now - visible * 0.03;
    }
    app.timeline.from = app.timeline.from.clamp(0.0, (dur - visible).max(0.0));
    let ax = Axis { x0: track.left() + 4.0, from: app.timeline.from, px: base * app.timeline.zoom };

    let p = &app.doc.project;
    let music = p.music();
    // Au-delà de la fin de la vidéo aussi : une scène qu'on allonge doit trouver des temps.
    let beats = music.map_or(Vec::new(), |s| p.beats(s, p.duration() * 2.0 + 10.0));
    (app.timeline.music, app.timeline.beats) = (music.map(|s| s.id), Arc::new(Beats(beats)));

    ruler(app, ui, all, track, ax);
    let split = all.bottom() - sounds::height(app, all.height() - 26.0 - captions::height(app));
    let top = Rect::from_min_size(all.min + vec2(0.0, 26.0), vec2(all.width(), captions::height(app)));
    captions::lane(app, ui, top, track, ax);
    let body = Rect::from_min_max(pos2(all.left(), top.bottom()), pos2(all.right(), split));
    let mut ui2 = ui.new_child(UiBuilder::new().max_rect(body));
    let scene = app.doc.scene().id;
    ScrollArea::vertical().id_salt(("calques", scene, app.doc.project.name.as_str().to_owned())).auto_shrink([false, false]).show(&mut ui2, |ui| {
        rows(app, ui, track, ax);
    });
    sounds::lane(app, ui, Rect::from_min_max(pos2(all.left(), split), all.max), track, ax);

    // Tête de lecture.
    let x = ax.x(app.scene_time());
    if track.x_range().expand(2.0).contains(x) {
        ui.painter().vline(x, Rangef::new(all.top() + 12.0, all.bottom()), Stroke::new(1.5, LIME));
        let c = pos2(x, all.top() + 13.0);
        let tip = [c + vec2(-6.0, -7.0), c + vec2(6.0, -7.0), c + vec2(6.0, 1.0), c + vec2(0.0, 8.0), c + vec2(-6.0, 1.0)];
        ui.painter().add(Shape::convex_polygon(tip.to_vec(), LIME, Stroke::NONE));
    }
    if app.timeline.blade {
        blade(app, ui, all, track, ax);
    }
    ui.allocate_rect(all, Sense::hover());
}

/// Nouveau début de la vue pour montrer ce passage, s'il n'y est pas déjà.
fn turned(from: f64, visible: f64, a: f64, b: f64) -> Option<f64> {
    let mid = (a + b) / 2.0;
    (mid < from || mid > from + visible).then(|| a - (visible * 0.15).min(((visible - (b - a)) / 2.0).max(0.0)))
}

/// Grossir la timeline autour de la tête de lecture, sans connaître Ctrl + molette.
fn zoom_buttons(app: &mut App, ui: &mut Ui, right: Pos2, dur: f64, most: f32) {
    let zoom = app.timeline.zoom;
    for (x, i, k, tip) in [(-18.0, Icon::ZoomIn, 1.6, say("Agrandir la timeline (Ctrl + molette)")), (-41.0, Icon::ZoomOut, 1.0 / 1.6, say("Réduire la timeline"))] {
        let on = if k > 1.0 { zoom < most * 0.99 } else { zoom > 1.01 };
        let r = Rect::from_center_size(right + vec2(x, 0.0), Vec2::splat(22.0));
        let b = ui.interact(r, ui.scope_id().with(&tip), if on { Sense::click() } else { Sense::hover() });
        let c = if !on { Color32::from_gray(60) } else if b.hovered() { Color32::WHITE } else { WEAK };
        icon(ui.painter(), r.shrink(2.5), i, c);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, on, &*tip));
        if b.on_hover_text(tip).clicked() {
            app.timeline.zoom_by = Some(Some(k));
        }
    }
    let r = Rect::from_center_size(right + vec2(-66.0, 0.0), Vec2::splat(22.0));
    let on = app.timeline.blade;
    let b = ui.interact(r, ui.scope_id().with("lame"), Sense::click());
    let c = if on { LIME } else if b.hovered() { Color32::WHITE } else { WEAK };
    icon(ui.painter(), r.shrink(2.5), Icon::Blade, c);
    b.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, "Lame"));
    if b.on_hover_text("Lame (C) : clique sur un bloc pour le couper. V pour revenir.").clicked() {
        app.timeline.blade = !on;
    }
    let now = app.scene_time();
    let st = &mut app.timeline;
    if let Some(k) = st.zoom_by.take() {
        let old = dur / st.zoom as f64;
        st.zoom = k.map_or(1.0, |k| (st.zoom * k).clamp(1.0, most));
        let at = if (st.from..=st.from + old).contains(&now) { now } else { st.from + old / 2.0 };
        st.from = at - (at - st.from) * (dur / st.zoom as f64) / old;
    }
}

/// Par-dessus tout le reste : un trait suit la souris, un clic coupe ce qu'il touche.
fn blade(app: &mut App, ui: &mut Ui, all: Rect, track: Rect, ax: Axis) {
    let zone = Rect::from_min_max(pos2(track.left(), all.top() + 26.0), pos2(track.right() + 8.0, all.bottom()));
    let resp = ui.interact(zone, Id::unique("lame de la timeline"), Sense::click());
    let bars = std::mem::take(&mut app.timeline.bars);
    let Some(m) = resp.hover_pos() else { return };
    let frame = app.frame_len();
    let head = app.scene_time();
    // Tout près de la tête de lecture, on coupe exactement là.
    let t = if (ax.x(head) - m.x).abs() < 6.0 { head } else { (ax.t(m.x) / frame).round() * frame };
    let x = ax.x(t);
    let p = ui.painter_at(zone);
    ui.ctx().set_cursor_icon(CursorIcon::None);
    let under = bars.iter().rfind(|b| b.0.contains(m)).copied();
    let c = if under.is_some() { Color32::WHITE } else { WEAK };
    let span = under.map_or(Rangef::new(m.y - 13.0, m.y + 13.0), |b| b.0.y_range());
    p.vline(x, span, Stroke::new(3.0, Color32::from_black_alpha(160)));
    p.vline(x, span, Stroke::new(1.5, c));
    let q = Rect::from_center_size(pos2(x + 13.0, m.y + 3.0), Vec2::splat(18.0));
    icon(&p, q.translate(vec2(1.0, 1.0)), Icon::Blade, Color32::BLACK);
    icon(&p, q, Icon::Blade, c);
    if resp.clicked()
        && let Some((_, id, piece)) = under
    {
        (app.doc.sel, app.doc.piece) = (Some(id), piece);
        if !app.doc.split(t) {
            app.fail("Ce sous-titre se coupe entre deux mots");
        }
    }
}

fn ruler(app: &mut App, ui: &mut Ui, all: Rect, track: Rect, ax: Axis) {
    let r = Rect::from_min_size(all.min, vec2(all.width(), 26.0));
    let p = ui.painter().clone();
    let name = app.doc.scene().name.clone();
    p.with_clip_rect(Rect::from_min_size(r.min, vec2(NAMES - 82.0, 26.0))).text(
        r.left_center() + vec2(14.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        FontId::new(12.5, bold()),
        TEXT,
    );
    let zone = Rect::from_min_max(pos2(track.left(), r.top()), pos2(track.right(), r.bottom()));
    let p = p.with_clip_rect(zone.expand2(vec2(4.0, 0.0)));
    let dur = app.doc.scene().duration;

    // Ce qui est déjà calculé se lira sans à-coup.
    let fps = preview_fps(&app.doc.project) as f64;
    let s = app.doc.project.scene_start(app.doc.scene);
    let a = (s * fps).ceil() as u32;
    let ready = app.engine.ready(a..a + (dur * fps) as u32);
    let mut i = 0;
    while i < ready.len() {
        let j = ready[i..].iter().position(|r| *r != ready[i]).map_or(ready.len(), |k| i + k);
        if ready[i] {
            let x = Rangef::new(ax.x(i as f64 / fps), ax.x(j as f64 / fps));
            p.hline(x, zone.bottom() - 1.0, Stroke::new(2.0, Color32::from_rgb(0x6E, 0x7C, 0x12)));
        }
        i = j;
    }

    // Graduations espacées d'au moins 60 pixels.
    let step = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0]
        .into_iter()
        .find(|s| *s as f32 * ax.px >= 60.0)
        .unwrap_or(120.0);
    let mut k = (ax.from / step).floor() as i64;
    loop {
        let t = k as f64 * step;
        let x = ax.x(t);
        if x > zone.right() || t > dur + 1e-6 {
            break;
        }
        p.vline(x, Rangef::new(zone.bottom() - 8.0, zone.bottom()), Stroke::new(1.0, Color32::from_gray(90)));
        let label = match step {
            // Au-delà d'une minute, on compte en minutes.
            _ if dur > 60.0 => {
                let s = (t % 60.0 * 10.0).round() / 10.0;
                format!("{}:{}", (t / 60.0 + 1e-9) as u32, if step < 1.0 { format!("{s:04.1}") } else { format!("{s:02.0}") })
            }
            s if s < 1.0 => format!("{t:.1}"),
            _ => format!("{t:.0} s"),
        };
        p.text(pos2(x + 4.0, zone.top() + 10.0), Align2::LEFT_CENTER, label, FontId::proportional(10.0), WEAK);
        k += 1;
    }

    // Fin de scène : poignée qui règle sa durée.
    let end = ax.x(dur);
    let handle = Rect::from_center_size(pos2(end, zone.center().y), vec2(14.0, 26.0));
    let scrub = ui.interact(zone, Id::unique("regle"), Sense::click_and_drag());
    let h = ui.interact(handle, Id::unique("fin"), Sense::click_and_drag());
    let bar = Rect::from_center_size(pos2(end, zone.center().y), vec2(5.0, 18.0));
    ui.painter().rect_filled(bar, 2, if h.hovered() || h.dragged() { Color32::WHITE } else { WEAK });
    let h = h.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text("Durée de la scène");
    if h.dragged() {
        // Le déplacement s'ajoute à la durée : l'échelle change en même temps que la scène.
        let held = ui.data(|d| d.get_temp(h.id)).filter(|_| !h.drag_started()).unwrap_or(dur);
        let held = (held + (h.drag_delta().x / ax.px) as f64).max(MIN_SCENE);
        ui.data_mut(|d| d.insert_temp(h.id, held));
        let free = ui.input(|i| i.modifiers.shift);
        let beat = app.timeline.beats.near(s + held, ax.px).map(|b| b - s);
        let d = beat.filter(|b| !free && *b >= MIN_SCENE).unwrap_or(held);
        app.doc.scene_mut().set_duration(d);
        ui.painter().text(end_label(bar), Align2::RIGHT_CENTER, format!("{d:.2} s"), FontId::new(12.0, bold()), LIME);
    } else if h.drag_stopped() {
        // Une scène calée sur un temps y reste ; sinon, une durée ronde.
        if nearest(app.timeline.beats.0.iter().copied(), s + dur, 1e-6).is_none() {
            app.doc.scene_mut().set_duration((dur * 20.0).round() / 20.0);
        }
        let t = app.scene_time();
        app.seek_in_scene(t);
    } else if (scrub.dragged() || scrub.clicked())
        && let Some(m) = scrub.interact_pointer_pos()
    {
        app.seek_in_scene(ax.t(m.x));
    }
}

/// Repère le plus proche de `t`, à moins de `tol`.
pub(super) fn nearest(marks: impl Iterator<Item = f64>, t: f64, tol: f64) -> Option<f64> {
    marks.filter(|m| (m - t).abs() < tol).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// Nouveau début d'une barre qu'on glisse : son début ou sa fin, selon ce qui s'aimante au plus près.
pub(super) fn stick(start: f64, len: f64, snap: impl Fn(f64) -> Option<f64>) -> Option<f64> {
    let ends = [snap(start), snap(start + len).map(|e| e - len)];
    nearest(ends.into_iter().flatten(), start, f64::MAX)
}

/// Temps à dessiner : tous s'il y a la place, sinon un sur deux, sur quatre…
pub(super) fn thinned(beats: &[f64], px: f32) -> impl Iterator<Item = f64> {
    let gap = beats.get(..2).map_or(f32::MAX, |b| (b[1] - b[0]) as f32 * px);
    let mut step = 1;
    while gap * (step as f32) < 9.0 && step < 1024 {
        step *= 2;
    }
    beats.iter().copied().step_by(step)
}

fn end_label(bar: Rect) -> Pos2 {
    bar.left_center() - vec2(8.0, 0.0)
}

fn rows(app: &mut App, ui: &mut Ui, track: Rect, ax: Axis) {
    let ids: Vec<u64> = app.doc.scene().layers.iter().rev().map(|l| l.id).collect();
    // Une traversée a déjà sa caméra ; une scène vide n'a rien à filmer.
    if !app.doc.travels() && (!ids.is_empty() || app.doc.filmed()) {
        camera::row(app, ui, track, ax);
    }
    let top = ui.cursor().top();
    let full = ui.clip_rect();
    if ids.is_empty() {
        ui.add_space(26.0);
        ui.vertical_centered(|ui| {
            ui.label(weak("Cette scène est vide. Glisse ici un élément de la bibliothèque."));
        });
    }
    let fresh = app.timeline.seen != app.doc.sel && !DragAndDrop::has_any_payload(ui.ctx());
    for id in &ids {
        let y = ui.cursor().top();
        row(app, ui, *id, track, ax);
        if fresh && app.doc.sel == Some(*id) {
            let r = Rect::from_x_y_ranges(full.x_range(), Rangef::new(y, y + ROW));
            ui.scroll_to_rect(r, None);
        }
    }
    if fresh {
        app.timeline.seen = app.doc.sel;
    }
    ui.add_space(12.0);

    // Dépôts dans la zone des calques.
    let ok = |d: &Drag| !matches!(d, Drag::Scene(_));
    let Some((item, at)) = hovering(ui, full).filter(|(d, _)| ok(d)) else { return };
    let pos = (at.y - top) / ROW;
    let under = (pos >= 0.0).then(|| ids.get(pos as usize)).flatten().copied();
    let slot = (pos.round().max(0.0) as usize).min(ids.len());
    let line = |y: f32| {
        let r = Rect::from_min_max(pos2(full.left() + 8.0, y - 1.5), pos2(full.right() - 14.0, y + 1.5));
        ui.painter().rect_filled(r, 1, LIME);
    };
    if item.is_sound() {
        let from = app.doc.project.scene_start(app.doc.scene);
        // Au bout de sa barre, c'est le départ du calque qu'on vise.
        let on = under.and_then(|id| app.doc.scene().layer(id)).map(|l| {
            let late = at.x > track.left() && ax.t(at.x) > l.start + l.len() * 0.75;
            if late { Hook::Exit(l.id) } else { Hook::Enter(l.id) }
        });
        let free = if at.x > track.left() { from + ax.t(at.x).max(0.0) } else { app.time };
        let t = on.and_then(|h| app.doc.project.moment(h)).unwrap_or(free);
        let x = ax.x(t - from).max(track.left());
        ui.painter().vline(x, full.y_range(), Stroke::new(1.5, LIME));
        if let Some(i) = under.and_then(|id| ids.iter().position(|x| *x == id)) {
            let r = Rect::from_min_size(pos2(full.left() + 4.0, top + i as f32 * ROW), vec2(full.width() - 14.0, ROW));
            ui.painter().rect(r, 6, LIME.gamma_multiply(0.15), Stroke::new(2.0, LIME), StrokeKind::Inside);
        }
        let s = on.map_or(format!("{:.2} s", t - from), |h| stage::capital(&app.hook_name(h)));
        let y = if at.y - 26.0 > full.top() { at.y - 26.0 } else { at.y + 30.0 };
        stage::tag(ui.painter(), pos2(x.clamp(track.left() + 120.0, (track.right() - 120.0).max(track.left() + 120.0)), y), &s);
        if dropped(ui, full, ok).is_some() {
            app.sound_item(item, Then::Put(on, t));
        }
        return;
    }
    if let Drag::Pass(k) = item {
        let dur = app.doc.scene().duration;
        let held = at.x > track.left();
        let t = if held { ax.t(at.x).clamp(0.0, dur) } else { app.scene_time() };
        let when = |j: Joint| match j {
            Joint::Cut(t) => t,
            Joint::Scenes(i) if i == app.doc.scene => dur,
            Joint::Scenes(_) => 0.0,
        };
        // Près d'une coupe, elle s'y met ; loin de toutes, elle va où on la lâche. Posée à côté d'une coupe
        // qu'elle recouvre, elle ne relierait rien.
        let reach = (40.0 / ax.px as f64).max(k.length() as f64 / 2.0);
        let near = app.doc.near_joint(k, t).filter(|j| !held || !k.is_pass() || (when(*j) - t).abs() < reach);
        let to = near.or((held && k.is_pass() && dur > 0.4).then(|| Joint::Cut(((t * 20.0).round() / 20.0).clamp(0.2, dur - 0.2))));
        if let Some(j) = to {
            let (t, half) = (when(j), k.length() as f64 / 2.0);
            let (a, b) = if matches!(j, Joint::Cut(_)) { (t - half, t + half) } else if t > 0.0 { (t - half * 2.0, t) } else { (t, t) };
            let r = Rect::from_x_y_ranges(ax.x(a.max(0.0)).max(track.left())..=ax.x(b.min(dur)).max(track.left()), full.y_range());
            ui.painter().rect_filled(r, 4, LIME.gamma_multiply(0.18));
            ui.painter().vline(ax.x(t).max(track.left()), full.y_range(), Stroke::new(2.0, LIME));
            let x = ax.x(t).clamp(track.left() + 120.0, (track.right() - 120.0).max(track.left() + 120.0));
            let y = if at.y - 26.0 > full.top() { at.y - 26.0 } else { at.y + 30.0 };
            let what = if near.is_some() && matches!(j, Joint::Cut(_)) { format!("Sur la coupe, {}", joint_name(j)) } else { joint_name(j) };
            stage::tag(ui.painter(), pos2(x, y), &stage::capital(&what));
        }
        if dropped(ui, full, ok).is_some() {
            match to {
                Some(j) => app.join(k, j),
                None => app.fail(NO_CUT),
            }
        }
        return;
    }
    match item {
        Drag::Layer(_) => line(top + slot as f32 * ROW),
        Drag::Element(_) => {
            line(top + slot as f32 * ROW);
            if at.x > track.left() {
                ui.painter().vline(at.x, full.y_range(), Stroke::new(1.0, LIME));
            }
        }
        d if d.targets_layer() => {
            if let Some(i) = under.and_then(|id| ids.iter().position(|x| *x == id)) {
                let r = Rect::from_min_size(pos2(full.left() + 4.0, top + i as f32 * ROW), vec2(full.width() - 14.0, ROW));
                ui.painter().rect(r, 6, LIME.gamma_multiply(0.15), Stroke::new(2.0, LIME), StrokeKind::Inside);
            }
        }
        _ => {}
    }
    match dropped(ui, full, ok) {
        Some((Drag::Layer(id), _)) => {
            app.doc.move_layer(id, slot);
            app.doc.sel = Some(id);
        }
        Some((Drag::Element(e), _)) => {
            let t = if at.x > track.left() { ax.t(at.x) } else { 0.0 };
            let id = app.doc.insert(e, None, (t * 20.0).round() / 20.0);
            app.doc.move_layer(id, slot);
            app.write_name(id);
            if e == Element::Label {
                app.ask_object(id);
            }
        }
        Some((d @ (Drag::Template(_) | Drag::Camera(_)), _)) => app.use_item(d),
        Some((d, _)) => match under {
            Some(id) => app.drop_on(id, d),
            None => app.fail("Dépose l'effet sur la ligne d'un calque"),
        },
        None => {}
    }
}

fn row(app: &mut App, ui: &mut Ui, id: u64, track: Rect, ax: Axis) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let Some(l) = app.doc.scene().layer(id).cloned() else { return };
    if !ui.is_rect_visible(r) {
        return;
    }
    let on = app.doc.sel == Some(id);
    let col = kind_color(&l.kind);
    let head = Rect::from_min_max(r.min, pos2(track.left() - 4.0, r.bottom()));
    let p = ui.painter().clone();
    if on {
        p.rect_filled(Rect::from_min_max(r.min + vec2(4.0, 1.0), pos2(track.right() + 6.0, r.bottom() - 1.0)), 6, Color32::from_rgb(0x2C, 0x2E, 0x22));
    }

    // Nom : clic pour choisir, glisser pour changer l'ordre, double-clic pour renommer.
    let grab = Rect::from_min_max(pos2(head.left() + 62.0, head.top()), head.max);
    let nr = ui.interact(grab, ui.scope_id().with(("nom", id)), Sense::click_and_drag());
    if nr.hovered() && !on {
        p.rect_filled(grab.shrink2(vec2(0.0, 1.0)), 6, CARD);
    }
    let small = |x: f32| Rect::from_center_size(pos2(head.left() + x, r.center().y), Vec2::splat(22.0));
    let toggle = |ui: &mut Ui, x: f32, i: Icon, tip: &str, dim: bool| {
        let q = small(x);
        let b = ui.interact(q, ui.scope_id().with((tip, id)), Sense::click());
        let c = if b.hovered() {
            Color32::WHITE
        } else if dim {
            Color32::from_gray(96)
        } else {
            LIME
        };
        icon(ui.painter(), q.shrink(3.5), i, c);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        b.on_hover_text(tip).clicked()
    };
    if toggle(ui, 20.0, if l.visible { Icon::Eye } else { Icon::EyeOff }, "Afficher ou masquer", l.visible) {
        let l = app.doc.scene_mut().layer_mut(id).unwrap();
        l.visible = !l.visible;
    }
    if toggle(ui, 44.0, if l.locked { Icon::Lock } else { Icon::Unlock }, "Verrouiller", !l.locked) {
        let l = app.doc.scene_mut().layer_mut(id).unwrap();
        l.locked = !l.locked;
    }
    let ic = Rect::from_center_size(pos2(head.left() + 75.0, r.center().y), Vec2::splat(16.0));
    icon(&p, ic, kind_icon(&l.kind), col);
    let text = Rect::from_min_max(pos2(head.left() + 90.0, r.top()), head.max);
    if let Some((_, s)) = app.timeline.rename.as_mut().filter(|x| x.0 == id) {
        let e = ui.put(text.shrink2(vec2(0.0, 3.0)), TextEdit::singleline(s).font(FontId::proportional(12.5)));
        e.request_focus();
        let (ok, no) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if ok || e.clicked_elsewhere() {
            let s = s.trim().to_string();
            if !s.is_empty() {
                app.doc.scene_mut().layer_mut(id).unwrap().name = s;
            }
            app.timeline.rename = None;
        } else if no {
            app.timeline.rename = None;
        }
    } else {
        let c = match (l.visible, on) {
            (false, _) => Color32::from_gray(100),
            (_, true) => Color32::WHITE,
            _ => TEXT,
        };
        p.with_clip_rect(text.intersect(ui.clip_rect())).text(
            text.left_center(),
            Align2::LEFT_CENTER,
            &l.name,
            FontId::proportional(12.5),
            c,
        );
    }
    nr.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Calque {}", l.name)));
    nr.dnd_set_drag_payload(Drag::Layer(id));
    if nr.clicked() || nr.secondary_clicked() {
        select(app, id);
    }
    if nr.double_clicked() {
        app.timeline.rename = Some((id, l.name.clone()));
    }
    nr.context_menu(|ui| stage::layer_menu(app, ui));

    clip(app, ui, &l, r, track, ax, on, col);
}

/// Choisit un calque ; s'il n'est pas visible à cet instant, on va le voir.
fn select(app: &mut App, id: u64) {
    app.doc.sel = Some(id);
    let t = app.scene_time();
    if let Some(l) = app.doc.layer()
        && l.visible
        && app.play.is_none()
        && (!l.active_at(t) || t < l.rest_time() - 0.05)
    {
        let r = l.rest_time();
        app.seek_in_scene(r);
    }
}

#[allow(clippy::too_many_arguments)]
fn clip(app: &mut App, ui: &mut Ui, l: &Layer, r: Rect, track: Rect, ax: Axis, on: bool, col: Color32) {
    let id = l.id;
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    let p = ui.painter_at(zone.intersect(ui.clip_rect()));
    let bar = Rect::from_min_max(pos2(ax.x(l.start), r.top() + 3.0), pos2(ax.x(l.end), r.bottom() - 3.0));
    let fill = if l.visible { col.gamma_multiply(if on { 1.0 } else { 0.72 }) } else { CARD };
    p.rect_filled(bar, 6, fill);
    let film = l.take().copied().zip(app.doc.scene().layer(id).and_then(|l| app.doc.video_of(l)).cloned());
    if let Some((k, v)) = &film {
        let seen = bar.shrink(2.0);
        // L'instant 0 du fichier est à gauche de la barre quand on a coupé le début.
        let total = v.duration;
        let (mean, lead) = (k.mean(total), k.between(0.0, k.from) + k.skip / k.speed);
        let zero = bar.left() - lead as f32 * ax.px;
        film::strip(app, &p, v, seen, zero, mean / ax.px as f64, |t| k.source(t / mean - lead, total));
        p.rect_filled(seen, 4, if l.visible { Color32::from_black_alpha(70) } else { Color32::from_black_alpha(190) });
        if k.ramp.is_some() {
            let c = k.pace().course();
            let line = seen.intersect(p.clip_rect());
            film::curve(&p, seen, line.x_range(), k, |x| c.speed(k.source(((x - bar.left()) / ax.px) as f64, total)));
        }
        // Passé la fin du fichier, l'image est arrêtée.
        let end = ax.x(l.start + k.left(total));
        if !k.looped && end < seen.right() - 2.0 {
            let still = seen.with_min_x(end.max(seen.left()));
            p.rect_filled(still, 4, Color32::from_black_alpha(110));
            p.vline(still.left(), seen.y_range(), Stroke::new(1.0, Color32::from_white_alpha(170)));
        }
        if let Some(x) = v.progress() {
            let w = seen.width() * x.clamp(0.0, 1.0);
            p.rect_filled(Rect::from_min_size(seen.left_bottom() - vec2(0.0, 2.5), vec2(w, 2.5)), 1, LIME);
        }
    }

    let pass = matches!(l.kind, Kind::Pass(_));
    if pass {
        // La coupe est en son milieu.
        let b = bar.shrink(4.0);
        p.line_segment([b.left_bottom(), b.right_top()], Stroke::new(1.0, Color32::from_white_alpha(90)));
        p.vline(bar.center().x, bar.y_range(), Stroke::new(1.5, Color32::from_white_alpha(210)));
    }

    // Suivi d'un objet : passages où il se cache, et points posés.
    let trace = if l.follow.is_some() { follow::trace(&app.doc.project, l) } else { Default::default() };
    // Dans une traversée : une fois la carte passée derrière la caméra, on ne la voit plus.
    let s = app.doc.scene();
    let deep = s.depth_of(l).filter(|_| s.travel > 0.0);
    let past = deep.and_then(|d| s.passed(d)).map(|t| (t - l.start, l.len())).filter(|(a, b)| a < b);
    for (a, b) in trace.gaps.into_iter().chain(past) {
        let r = Rect::from_x_y_ranges(ax.x(l.start + a)..=ax.x(l.start + b), bar.y_range()).intersect(bar);
        let q = p.with_clip_rect(r.intersect(p.clip_rect()));
        q.rect_filled(r, 0, Color32::from_black_alpha(130));
        let mut x = r.left() - r.height();
        while x < r.right() {
            q.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.5, Color32::from_black_alpha(140)));
            x += 7.0;
        }
    }
    if let Some(t) = deep.filter(|_| l.follow.is_none()).map(|d| s.reached(d)).filter(|t| *t >= l.start && *t < l.end) {
        let x = ax.x(t);
        p.line_segment([pos2(x, bar.top() + 2.0), pos2(x, bar.bottom() - 2.0)], Stroke::new(2.0, Color32::WHITE));
    }
    for t in trace.marks {
        let c = Rect::from_center_size(pos2(ax.x(l.start + t), bar.bottom() - 5.0), Vec2::splat(11.0));
        icon(&p, c, Icon::DiamondFull, LIME);
    }

    // Entrée et sortie : zones plus sombres, dont le bord se tire.
    let shade = Color32::from_black_alpha(80);
    let said: Vec<(f64, String)> = l.speech().map_or(Vec::new(), |(t, _)| {
        let all = motion_core::text::words(&t.text).into_iter().enumerate();
        all.map(|(i, w)| (t.said(i) as f64, w.to_string())).collect()
    });
    let enter = l.enter.as_ref().filter(|_| said.is_empty()).map(|m| ((m.delay + m.dur) as f64).min(l.len()));
    let exit = l.exit.as_ref().map(|m| (m.dur as f64).min(l.len()));
    if let (Some(d), Some(m)) = (enter, &l.enter) {
        let a = pos2(ax.x(l.start + (m.delay as f64).min(d)), bar.bottom());
        let b = ax.x(l.start + d);
        p.add(Shape::convex_polygon(vec![a, pos2(b, bar.top()), pos2(bar.left(), bar.top()), bar.left_bottom()], shade, Stroke::NONE));
    }
    if let Some(d) = exit {
        let a = ax.x(l.end - d);
        p.add(Shape::convex_polygon(vec![pos2(a, bar.top()), bar.right_top(), bar.right_bottom()], shade, Stroke::NONE));
    }
    if l.repeat.is_some() {
        let c = Rect::from_center_size(pos2(bar.right() - 14.0, bar.center().y), Vec2::splat(14.0));
        icon(&p, c, Icon::Repeat, Color32::from_white_alpha(200));
    }
    let tx = bar.left().max(zone.left()) + 9.0;
    let mut parts: Vec<&str> = Vec::new();
    if let Some(m) = l.enter.as_ref().filter(|_| said.is_empty()) {
        parts.push(m.preset.label());
    }
    if let Some(m) = &l.exit {
        parts.push(m.preset.label());
    }
    let label = if parts.is_empty() { l.name.clone() } else { format!("{}   ({})", l.name, parts.join(", ")) };
    let ink = if l.visible { Color32::WHITE } else { WEAK };
    let label = match &film {
        Some((_, v)) if v.is_lost() => format!("{} — fichier introuvable", l.name),
        Some((k, _)) if k.speed != 1.0 => format!("{}   {label}", film::times(k.speed)),
        _ => label,
    };
    if film.is_some() {
        // Le nom se lit sur n'importe quelle image.
        let g = p.layout_no_wrap(label.clone(), FontId::new(11.5, bold()), ink);
        let q = Rect::from_center_size(pos2(tx + g.size().x / 2.0, bar.center().y), g.size() + vec2(10.0, 2.0));
        p.with_clip_rect(bar.shrink(2.0).intersect(p.clip_rect())).rect_filled(q, 4, Color32::from_black_alpha(130));
    }
    let font = FontId::new(11.5, bold());
    let inside = p.with_clip_rect(bar.intersect(p.clip_rect()));
    if said.is_empty() {
        inside.text(pos2(tx, bar.center().y), Align2::LEFT_CENTER, label, font.clone(), ink);
    }
    // Une phrase dite montre ses mots, chacun à son instant, s'il a la place de se lire.
    for (i, (t, w)) in said.iter().enumerate() {
        let x = ax.x(l.start + t);
        let room = said.get(i + 1).map_or(bar.right(), |n| ax.x(l.start + n.0)) - x;
        inside.vline(x, Rangef::new(bar.top() + 3.0, bar.bottom() - 3.0), Stroke::new(1.5, Color32::from_white_alpha(if on { 230 } else { 130 })));
        let g = inside.layout_no_wrap(w.clone(), font.clone(), ink);
        if g.size().x + 7.0 <= room {
            inside.galley(pos2(x + 5.0, bar.center().y - g.size().y / 2.0), g, ink);
        }
    }
    if on {
        p.rect_stroke(bar, 6, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    if app.timeline.blade && !l.locked {
        let shown = bar.intersect(zone).intersect(ui.clip_rect());
        app.timeline.bars.push((shown, id, 0));
    }
    if l.locked {
        let b = ui.interact(bar.intersect(zone), ui.scope_id().with(("barre", id)), Sense::click());
        if b.clicked() {
            select(app, id);
        }
        return;
    }

    // Aimantation sur les repères utiles et les temps de la musique, sinon sur une grille de 0,05 s.
    let mut marks = vec![0.0, app.doc.scene().duration, app.scene_time()];
    marks.extend(app.doc.scene().layers.iter().filter(|o| o.id != id).flat_map(|o| [o.start, o.end]));
    let from = app.doc.project.scene_start(app.doc.scene);
    let beats = app.timeline.beats.clone();
    let free = ui.input(|i| i.modifiers.shift);
    let pull = |t: f64| {
        let beat = beats.near(from + t, ax.px).map(|b| b - from);
        let mark = || nearest(marks.iter().copied(), t, (6.0 / ax.px) as f64);
        beat.or_else(mark).filter(|_| !free)
    };
    let step = if free { 100.0 } else { 20.0 };
    let grid = |t: f64| (t * step).round() / step;
    let snap = |t: f64| pull(t).unwrap_or(grid(t));
    let dur = app.doc.scene().duration;
    let body = ui.interact(bar.intersect(zone), ui.scope_id().with(("barre", id)), Sense::click_and_drag());
    let edge = |x: f32| Rect::from_center_size(pos2(x, r.center().y), vec2(10.0, ROW)).intersect(zone);
    let sense = Sense::click_and_drag();
    let mut change: Option<Box<dyn FnOnce(&mut Layer)>> = None;
    let origin = |ui: &Ui, resp: &Response, v: f64| -> f64 {
        // Valeur au début du geste, pour appliquer le déplacement total sans dérive.
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, v));
        }
        ui.data(|d| d.get_temp(resp.id)).unwrap_or(v)
    };
    let moved = |resp: &Response| (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64;

    if body.clicked() || body.drag_started() || body.secondary_clicked() {
        app.doc.sel = Some(id);
    }
    if body.dragged() {
        let v = origin(ui, &body, l.start) + moved(&body);
        let len = l.len();
        // Une transition se met au milieu de la coupe qu'elle recouvre.
        let cut = || nearest(app.doc.inner_cuts().into_iter(), v + len / 2.0, len / 2.0).filter(|_| !free);
        let to = if pass { cut().or_else(|| pull(v + len / 2.0)).map(|m| m - len / 2.0) } else { stick(v, len, pull) };
        let s = to.unwrap_or(grid(v)).clamp(0.0, (dur - len).max(0.0));
        change = Some(Box::new(move |l| {
            l.start = s;
            l.end = s + len;
        }));
    }
    let left = ui.interact(edge(bar.left()), ui.scope_id().with(("debut", id)), sense);
    if left.dragged() {
        let v = snap(origin(ui, &left, l.start) + moved(&left)).clamp(0.0, l.end - 0.1);
        let mid = (l.start + l.end) / 2.0;
        change = Some(Box::new(move |l| if pass { spread(l, (mid - v).max(0.0) * 2.0, dur) } else { l.trim_start(v) }));
    }
    let right = ui.interact(edge(bar.right()), ui.scope_id().with(("bout", id)), sense);
    if right.dragged() {
        let v = snap(origin(ui, &right, l.end) + moved(&right)).clamp(l.start + 0.1, dur);
        let mid = (l.start + l.end) / 2.0;
        change = Some(Box::new(move |l| if pass { spread(l, (v - mid).max(0.0) * 2.0, dur) } else { l.end = v }));
    }
    let knob = |x: f32, key: &str, tip: &str| {
        let q = Rect::from_center_size(pos2(x, bar.top() + 4.0), vec2(12.0, 12.0)).intersect(zone);
        let k = ui.interact(q, ui.scope_id().with((key, id)), sense);
        let hot = k.hovered() || k.dragged();
        if on || hot || body.hovered() {
            p.circle(pos2(x, bar.top() + 1.0), if hot { 5.0 } else { 3.5 }, Color32::WHITE, Stroke::new(1.0, DARK));
        }
        k.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(tip)
    };
    if let Some(d) = enter {
        let k = knob(ax.x(l.start + d), "entree", "Durée de l'entrée");
        if k.dragged() {
            let delay = l.enter.as_ref().unwrap().delay as f64;
            let v = (origin(ui, &k, d) + moved(&k)).clamp(delay + 0.05, l.len());
            change = Some(Box::new(move |l| l.enter.as_mut().unwrap().dur = (v - delay) as f32));
        }
        if k.drag_stopped() {
            app.doc.sel = Some(id);
            app.preview(l.start, l.start + d + 0.3);
        }
    }
    if let Some(d) = exit {
        let k = knob(ax.x(l.end - d), "sortie", "Durée de la sortie");
        if k.dragged() {
            let v = (origin(ui, &k, d) - moved(&k)).clamp(0.05, l.len());
            change = Some(Box::new(move |l| l.exit.as_mut().unwrap().dur = v as f32));
        }
        if k.drag_stopped() {
            app.doc.sel = Some(id);
            app.preview(l.end - d - 0.3, l.end);
        }
    }
    // Repères des mots : la moitié basse de la barre, pour laisser le haut à ses bords.
    for (i, (t, w)) in said.iter().enumerate() {
        let x = ax.x(l.start + t);
        let q = Rect::from_x_y_ranges(x - 4.0..=x + 4.0, bar.center().y - 1.0..=bar.bottom()).intersect(zone);
        if q.width() <= 0.0 {
            continue;
        }
        let k = ui.interact(q, ui.scope_id().with(("mot", id, i)), sense);
        if k.hovered() || k.dragged() {
            p.vline(x, bar.y_range(), Stroke::new(3.0, LIME));
        }
        if k.dragged() {
            let v = (origin(ui, &k, *t) + moved(&k)).min(l.len() - 0.05);
            change = Some(Box::new(move |l| {
                if let Kind::Text(t) = &mut l.kind {
                    t.say(i, (v * 100.0).round() as f32 / 100.0);
                }
            }));
        }
        if k.clicked() || k.drag_stopped() {
            app.doc.sel = Some(id);
            app.preview_word(l.start + t);
        }
        k.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(format!("« {w} » : tire pour changer son moment"));
    }
    let resizing = |r: &Response| r.hovered() || r.dragged();
    if resizing(&left) || resizing(&right) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }

    // Images clés, toutes propriétés confondues.
    let mut times: Vec<f64> = Prop::ALL.iter().flat_map(|p| l.key_times(*p)).collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    for (i, t) in times.iter().copied().enumerate() {
        let c = pos2(ax.x(l.start + t), bar.bottom() - 6.0);
        if !zone.contains(c) {
            continue;
        }
        let q = Rect::from_center_size(c, Vec2::splat(13.0));
        let k = ui.interact(q, ui.scope_id().with(("cle", id, i)), sense);
        let here = on && (app.scene_time() - l.start - t).abs() < app.frame_len() * 0.6;
        let hot = k.hovered() || k.dragged();
        icon(&p, q.expand(if hot { 1.5 } else { 0.0 }), Icon::DiamondFull, if here { LIME } else { Color32::WHITE });
        icon(&p, q.expand(if hot { 1.5 } else { 0.0 }), Icon::Diamond, DARK);
        if k.clicked() {
            app.doc.sel = Some(id);
            app.seek_in_scene(l.start + t);
        }
        if k.dragged() {
            let v = (snap(l.start + origin(ui, &k, t) + moved(&k)) - l.start).clamp(0.0, l.len());
            // Deux images clés ne se croisent pas : l'ordre reste celui qu'on voit.
            let lo = if i > 0 { times[i - 1] + 0.02 } else { 0.0 };
            let hi = times.get(i + 1).map_or(l.len(), |n| n - 0.02);
            let v = v.clamp(lo, hi.max(lo));
            app.doc.sel = Some(id);
            change = Some(Box::new(move |l| {
                for p in Prop::ALL {
                    l.move_key(p, t, v);
                }
            }));
        }
        k.on_hover_text("Image clé : clic pour y aller, glisser pour la décaler");
    }
    if let Some(f) = change {
        app.doc.sel = Some(id);
        if let Some(l) = app.doc.layer_mut() {
            f(l);
        }
    }
    body.context_menu(|ui| stage::layer_menu(app, ui));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_turns_only_when_the_passage_is_out_of_sight() {
        assert_eq!(turned(10.0, 20.0, 12.0, 15.0), None);
        // Un bloc à moitié visible ne fait pas sauter la vue.
        assert_eq!(turned(10.0, 20.0, 8.0, 14.0), None);
        assert_eq!(turned(10.0, 20.0, 40.0, 44.0), Some(37.0));
        assert_eq!(turned(10.0, 20.0, 2.0, 4.0), Some(-1.0));
        assert_eq!(turned(10.0, 20.0, 40.0, 70.0), Some(40.0));
    }

    #[test]
    fn time_and_position_are_inverse_of_each_other() {
        let a = Axis { x0: 216.0, from: 1.25, px: 87.0 };
        assert!((a.t(a.x(3.7)) - 3.7).abs() < 1e-5);
        assert_eq!(a.x(1.25), 216.0);
    }

    #[test]
    fn a_beat_attracts_what_passes_nearby() {
        let b = Beats((0..9).map(|i| i as f64 * 0.5).collect());
        assert_eq!(b.near(1.485, 500.0), Some(1.5));
        assert_eq!(b.near(1.47, 500.0), None);
        // Vus de loin, les temps se touchent presque : il reste de la place entre eux.
        assert_eq!(b.near(1.4, 5.0), Some(1.5));
        assert_eq!(b.near(1.25, 5.0), None);
        assert_eq!(Beats::default().near(1.0, 5.0), None);
    }

    #[test]
    fn a_dragged_bar_sticks_by_its_start_or_its_end() {
        let pull = |marks: &'static [f64]| move |t: f64| nearest(marks.iter().copied(), t, 0.02);
        // Une fin libre ne doit pas l'emporter sur un début aimanté, même à un arrondi près.
        for len in [0.1, 0.7, 1.2, 3.3] {
            assert_eq!(stick(1.484, len, pull(&[1.5])), Some(1.5));
        }
        assert!((stick(1.0, 0.49, pull(&[1.5])).unwrap() - 1.01).abs() < 1e-9);
        assert_eq!(stick(0.7, 0.3, pull(&[1.5])), None);
    }

    #[test]
    fn dense_beats_are_drawn_one_out_of_two_or_four() {
        let b: Vec<f64> = (0..9).map(|i| i as f64 * 0.5).collect();
        assert_eq!(thinned(&b, 40.0).count(), 9);
        assert_eq!(thinned(&b, 10.0).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(thinned(&b, 5.0).collect::<Vec<_>>(), [0.0, 2.0, 4.0]);
        assert_eq!(thinned(&[], 5.0).count() + thinned(&[1.0], 5.0).count(), 1);
    }
}
