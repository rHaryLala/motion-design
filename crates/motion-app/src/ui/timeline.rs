//! En bas : toute la vidéo sur une seule règle de temps. Les sous-titres, les pistes des calques, et les sons.

use crate::own::is_model;
use motion_core::Within;
use super::{camera, captions, dropped, film, group, hovering, sounds, stage};
use crate::app::{App, NO_CUT, Then, file_pos, is_project, is_sound, is_video, joint_name};
use crate::doc::Drag;
use crate::engine::preview_fps;
use crate::join::spread;
use crate::keys::say;
use crate::theme::*;
use crate::track::{Place, places, roams};
use eframe::egui::*;
use motion_core::captions::Edge;
use motion_core::templates;
use motion_core::{Hook, Kind, Layer, Prop, follow};
use std::sync::Arc;

pub struct State {
    zoom: f32,
    /// Décalage horizontal, en secondes.
    from: f64,
    rename: Option<(u64, String)>,
    /// La lame : un clic coupe au lieu de choisir.
    pub blade: bool,
    /// L'outil « tout ce qui suit » : un clic choisit ce clip et tous ceux qui commencent après.
    pub after: bool,
    /// Plusieurs clips tenus par la souris.
    pub(super) crowd: Option<group::Crowd>,
    /// Un cadre tiré à la souris, et la place à l'écran de tous les clips qu'il peut prendre.
    pub(super) lasso: Option<group::Lasso>,
    pub(super) nets: Vec<(u64, Rect)>,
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
    /// Bords des calques et des plans, et le calque dont ils sont : ce qu'on glisse s'y aimante.
    pub(super) marks: Arc<Vec<(f64, u64)>>,
    /// Durée qui fixe l'échelle, nombre de pistes et leur hauteur : tout cela attend la fin du geste pour changer.
    span: f64,
    tall: usize,
    high: f32,
    /// Un bloc est tenu : la vue défile quand il touche un bord.
    pub(super) pulled: bool,
    /// Hauteur des sons, qui attend elle aussi la fin du geste.
    low: f32,
    /// Bloc à ouvrir une fois la timeline dessinée.
    opens: Option<u64>,
    /// Bloc jusqu'auquel revenir, une fois la timeline dessinée : 0 pour la vidéo.
    pub(super) leaves: Option<usize>,
    /// Où sont les choses à l'écran, pour ce qu'on lâche depuis l'ordinateur.
    pub zones: Option<Zones>,
}

/// Où sont les pistes et les sons.
#[derive(Clone, Copy)]
pub struct Zones {
    ax: Axis,
    track: Rect,
    tracks: Rect,
    /// Bas de la première piste.
    foot: f32,
    grid: Grid,
    sounds: Rect,
}

/// Les pistes : leur nombre et leur hauteur.
#[derive(Clone, Copy)]
struct Grid {
    tall: usize,
    high: f32,
}

impl Grid {
    /// Piste sous cette hauteur, comptée depuis le bas ; rien sous la première.
    fn at(self, foot: f32, y: f32) -> Option<usize> {
        (y < foot).then(|| (((foot - y) / self.high) as usize).min(self.tall.saturating_sub(1)))
    }
}

/// Endroit de la timeline où l'on lâche quelque chose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// À cet instant, sur cette piste ; sans numéro, derrière tout.
    Track(f64, Option<usize>),
    /// Parmi les sons.
    Sound(f64),
}

impl Zones {
    #[cfg(test)]
    pub fn place(&self, t: f64, row: usize) -> Pos2 {
        pos2(self.ax.x(t), self.foot - (row as f32 + 0.5) * self.grid.high)
    }

    pub(super) fn time(&self, x: f32) -> f64 {
        self.ax.t(x)
    }

    /// Piste à cette hauteur ; −1 sous la première.
    pub(super) fn row(&self, y: f32) -> i32 {
        self.grid.at(self.foot, y).map_or(-1, |r| r as i32)
    }
}

impl State {
    /// Après un geste, la piste du clip choisi revient à l'écran si elle en est sortie.
    pub(super) fn show_choice(&mut self) {
        self.seen = None;
    }

    /// Retient où est un clip, pour le cadre tiré à la souris.
    pub(super) fn net(&mut self, id: u64, x: std::ops::RangeInclusive<f32>, y: Rangef, seen: Rect) {
        if self.lasso.is_some() && y.min < seen.bottom() && y.max > seen.top() {
            let y = y.intersection(seen.y_range());
            self.nets.push((id, Rect::from_x_y_ranges(x, y)));
        }
    }

    /// Change le nom du calque choisi, dans sa ligne.
    pub fn rename(&mut self, doc: &crate::doc::Doc) {
        self.rename = doc.layer().map(|l| (l.id, l.name.clone()));
    }

    /// Ce que vise un fichier tenu au-dessus de la timeline.
    pub fn spot(&self, at: Pos2) -> Option<Spot> {
        let z = self.zones?;
        let t = if at.x > z.track.left() { z.ax.t(at.x).max(0.0) } else { 0.0 };
        // Bout à bout avec ce qui est tout près.
        let t = nearest(self.marks.iter().map(|m| m.0), t, (8.0 / z.ax.px) as f64).unwrap_or(t);
        match () {
            _ if z.sounds.contains(at) => Some(Spot::Sound(t)),
            _ if z.tracks.contains(at) => Some(Spot::Track(t, z.grid.at(z.foot, at.y))),
            _ => None,
        }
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
        State {
            zoom: 1.0,
            from: 0.0,
            rename: None,
            blade: false,
            after: false,
            crowd: None,
            lasso: None,
            nets: Vec::new(),
            bars: Vec::new(),
            zoom_by: None,
            seen: None,
            reveal: None,
            music: None,
            beats: Default::default(),
            marks: Default::default(),
            span: 0.0,
            tall: 0,
            high: ROW,
            pulled: false,
            low: 0.0,
            opens: None,
            leaves: None,
            zones: None,
        }
    }
}

pub(super) const NAMES: f32 = 216.0;
pub(super) const ROW: f32 = 27.0;
const RULER: f32 = 26.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let all = ui.available_rect_before_wrap();
    let track = Rect::from_min_max(pos2(all.left() + NAMES, all.top()), all.max - vec2(14.0, 0.0));
    let down = ui.input(|i| i.pointer.any_down());
    let ax = view(app, ui, all, track, down);
    group::carry(app, ui, ax);

    let p = &app.doc.project;
    let music = p.music();
    // Au-delà de la fin de la vidéo aussi : un plan qu'on allonge doit trouver des temps.
    let beats = music.map_or(Vec::new(), |s| p.beats(s, p.duration() * 2.0 + 10.0));
    let list = places(p);
    let mut marks: Vec<(f64, u64)> = vec![(0.0, 0), (p.duration(), 0)];
    marks.extend(list.iter().filter(|o| o.end > o.start).flat_map(|o| [(o.start, o.id), (o.end, o.id)]));
    let st = &mut app.timeline;
    (st.music, st.beats, st.marks) = (music.map(|s| s.id), Arc::new(Beats(beats)), Arc::new(marks));

    ruler(app, ui, all, track, ax);
    // Dans un bloc, pas de sous-titres : ils sont ceux de la vidéo.
    let inside = app.doc.inside();
    let head = if inside { group::CRUMBS } else { captions::height(app) };
    let top = Rect::from_min_size(all.min + vec2(0.0, RULER), vec2(all.width(), head));
    let room = all.height() - RULER - top.height();
    if !down || app.timeline.low <= 0.0 {
        app.timeline.low = sounds::height(app, room);
    }
    let split = all.bottom() - app.timeline.low;
    let body = Rect::from_min_max(pos2(all.left(), top.bottom()), pos2(all.right(), split));
    if !down {
        // Peu de pistes : elles sont plus hautes. Une piste vide attend au-dessus de la dernière.
        let used = list.iter().map(|o| o.row + 1).max().unwrap_or(0);
        let st = &mut app.timeline;
        st.high = (body.height() / (used + 1).max(3) as f32).within(ROW, 40.0);
        st.tall = (used + 1).max((body.height() / st.high) as usize).max(3);
    }
    let grid = Grid { tall: app.timeline.tall, high: app.timeline.high };
    if inside {
        group::crumbs(app, ui, top);
    } else {
        captions::lane(app, ui, top, track, ax);
    }
    let foot = tracks(app, ui, body, track, ax, grid, &list);
    let low = Rect::from_min_max(pos2(all.left(), split), all.max);
    sounds::lane(app, ui, low, track, ax);
    app.timeline.zones = Some(Zones { ax, track, tracks: body, foot, grid, sounds: low });

    // Ce que la page des paroles s'apprête à retirer.
    for [a, b] in app.doomed() {
        let r = Rect::from_x_y_ranges(Rangef::new(ax.x(a), ax.x(b)), Rangef::new(all.top() + 12.0, all.bottom())).intersect(Rect::from_x_y_ranges(track.x_range(), all.y_range()));
        if r.width() > 0.0 {
            ui.painter().rect_filled(r, 0, REC.gamma_multiply(0.28));
        }
    }

    // Tête de lecture.
    let x = ax.x(app.time);
    if track.x_range().expand(2.0).contains(x) {
        ui.painter().vline(x, Rangef::new(all.top() + 12.0, all.bottom()), Stroke::new(1.5, LIME));
        let c = pos2(x, all.top() + 13.0);
        let tip = [c + vec2(-6.0, -7.0), c + vec2(6.0, -7.0), c + vec2(6.0, 1.0), c + vec2(0.0, 8.0), c + vec2(-6.0, 1.0)];
        ui.painter().add(Shape::convex_polygon(tip.to_vec(), LIME, Stroke::NONE));
    }
    let zone = Rect::from_min_max(pos2(track.left(), all.top() + RULER), pos2(track.right() + 8.0, all.bottom()));
    group::lasso(app, ui, zone, ax);
    if app.timeline.blade {
        blade(app, ui, all, track, ax);
    } else if app.timeline.after {
        group::after(ui, zone);
    }
    held_file(app, ui);
    ui.allocate_rect(all, Sense::hover());
    let was = app.doc.trail().len();
    if let Some(id) = app.timeline.opens.take() {
        app.open_block(id);
    } else if let Some(n) = app.timeline.leaves.take() {
        (n..was).for_each(|_| _ = app.close_block());
    }
}

/// Correspondance entre le temps et les positions à l'écran.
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

/// Part de la vue laissée libre après la fin de la vidéo, pour y poser la suite.
const AFTER: f64 = 1.12;

/// Ce que montre la timeline : grossissement et défilement.
fn view(app: &mut App, ui: &mut Ui, all: Rect, track: Rect, down: bool) -> Axis {
    let film = app.doc.project.duration();
    if !down || app.timeline.span <= 0.0 {
        app.timeline.span = film;
    }
    let dur = app.timeline.span * AFTER;
    let base = (track.width() - 8.0).max(50.0) / dur as f32;
    // Une longue vidéo se grossit jusqu'à voir chaque mot.
    let most = (240.0 / base).max(30.0);
    // Ctrl+molette : zoom autour de la souris ; molette horizontale ou Maj : défilement.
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
            st.zoom = (st.zoom * z).within(1.0, most);
            st.from = t - ((m.x - old.x0) / (base * st.zoom)) as f64;
        }
        st.from -= (s.x / (base * st.zoom)) as f64;
    }
    zoom_buttons(app, ui, pos2(track.left(), all.top() + 13.0), dur, most);
    let visible = dur / app.timeline.zoom as f64;
    let now = app.time;
    if let Some(from) = app.timeline.reveal.take().and_then(|(a, b)| turned(app.timeline.from, visible, a, b)) {
        app.timeline.from = from;
    } else if app.reading() && turned(app.timeline.from, visible, now, now).is_some() {
        // La vue tourne la page pour suivre la lecture.
        app.timeline.from = now - visible * 0.03;
    }
    if std::mem::take(&mut app.timeline.pulled) && let Some(m) = ui.ctx().pointer_latest_pos() {
        // Un bloc tenu contre un bord fait défiler la vue.
        let out = (m.x - (track.right() - 14.0)).max(0.0) - ((track.left() + 14.0) - m.x).max(0.0);
        if out != 0.0 {
            app.timeline.from += visible * (out.clamp(-30.0, 30.0) / 30.0) as f64 * 0.012;
            ui.ctx().request_repaint();
        }
    }
    let long = dur.max(film * AFTER);
    app.timeline.from = app.timeline.from.within(0.0, (long - visible).max(0.0));
    Axis { x0: track.left() + 4.0, from: app.timeline.from, px: base * app.timeline.zoom }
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
    if b.on_hover_text("Lame (C) : clique sur un bloc pour le couper, avec Maj pour couper toutes les pistes. V pour revenir.").clicked() {
        (app.timeline.blade, app.timeline.after) = (!on, false);
    }
    let r = Rect::from_center_size(right + vec2(-91.0, 0.0), Vec2::splat(22.0));
    let on = app.timeline.after;
    let b = ui.interact(r, ui.scope_id().with("tout ce qui suit"), Sense::click());
    let c = if on { LIME } else if b.hovered() { Color32::WHITE } else { WEAK };
    icon(ui.painter(), r.shrink(2.5), Icon::After, c);
    b.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, "Tout ce qui suit"));
    if b.on_hover_text("Tout ce qui suit (A) : clique sur un bloc pour le prendre avec tous ceux qui viennent après. Maj : seulement sa piste.").clicked() {
        (app.timeline.after, app.timeline.blade) = (!on, false);
    }
    let now = app.time;
    let st = &mut app.timeline;
    if let Some(k) = st.zoom_by.take() {
        let old = dur / st.zoom as f64;
        st.zoom = k.map_or(1.0, |k| (st.zoom * k).within(1.0, most));
        let at = if (st.from..=st.from + old).contains(&now) { now } else { st.from + old / 2.0 };
        st.from = at - (at - st.from) * (dur / st.zoom as f64) / old;
    }
}

/// Par-dessus tout le reste : un trait suit la souris, un clic coupe ce qu'il touche.
fn blade(app: &mut App, ui: &mut Ui, all: Rect, track: Rect, ax: Axis) {
    let zone = Rect::from_min_max(pos2(track.left(), all.top() + RULER), pos2(track.right() + 8.0, all.bottom()));
    let resp = ui.interact(zone, Id::unique("lame de la timeline"), Sense::click());
    let bars = std::mem::take(&mut app.timeline.bars);
    let Some(m) = resp.hover_pos() else { return };
    let frame = app.frame_len();
    let head = app.time;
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
        let (alone, through) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        if through {
            app.doc.cut_through(t);
            return;
        }
        app.doc.choose(Some(id));
        app.doc.piece = piece;
        if alone {
            app.doc.choose_only(id);
        }
        if !app.doc.split(t) {
            app.fail("Ce sous-titre se coupe entre deux mots");
        }
    }
}

fn ruler(app: &mut App, ui: &mut Ui, all: Rect, track: Rect, ax: Axis) {
    let r = Rect::from_min_size(all.min, vec2(all.width(), RULER));
    let p = ui.painter().clone();
    p.text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, stage::clock(app.time), FontId::monospace(13.5), LIME);
    let zone = Rect::from_min_max(pos2(track.left(), r.top()), pos2(track.right() + 8.0, r.bottom()));
    let p = p.with_clip_rect(zone.expand2(vec2(4.0, 0.0)));
    let dur = app.doc.project.duration();

    // Ce qui est déjà calculé se lira sans à-coup.
    let fps = preview_fps(&app.doc.project) as f64;
    let (a, b) = ((ax.from.max(0.0) * fps) as u32, (ax.t(zone.right()).min(dur) * fps).max(0.0) as u32);
    let ready = app.engine.ready(a..b.max(a));
    let mut i = 0;
    while i < ready.len() {
        let j = ready[i..].iter().position(|r| *r != ready[i]).map_or(ready.len(), |k| i + k);
        if ready[i] {
            let x = |k: usize| ax.x((a as usize + k) as f64 / fps);
            p.hline(Rangef::new(x(i), x(j)), zone.bottom() - 1.0, Stroke::new(2.0, Color32::from_rgb(0x6E, 0x7C, 0x12)));
        }
        i = j;
    }

    // Graduations espacées d'au moins 60 pixels.
    let step = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0]
        .into_iter()
        .find(|s| *s as f32 * ax.px >= 60.0)
        .unwrap_or(120.0);
    let mut k = (ax.from / step).floor() as i64;
    while ax.x(k as f64 * step) <= zone.right() {
        let t = k as f64 * step;
        let x = ax.x(t);
        // Passé la fin, la règle continue, plus discrète.
        let past = t > dur + 1e-6;
        p.vline(x, Rangef::new(zone.bottom() - 8.0, zone.bottom()), Stroke::new(1.0, Color32::from_gray(if past { 50 } else { 90 })));
        let label = match step {
            // Au-delà d'une minute, on compte en minutes.
            _ if dur > 60.0 => {
                let s = (t % 60.0 * 10.0).round() / 10.0;
                format!("{}:{}", (t / 60.0 + 1e-9) as u32, if step < 1.0 { format!("{s:04.1}") } else { format!("{s:02.0}") })
            }
            s if s < 1.0 => format!("{t:.1}"),
            _ => format!("{t:.0} s"),
        };
        let c = if past { Color32::from_gray(80) } else { WEAK };
        p.text(pos2(x + 4.0, zone.top() + 10.0), Align2::LEFT_CENTER, label, FontId::proportional(10.0), c);
        k += 1;
    }
    let end = ax.x(dur);
    if zone.x_range().contains(end) {
        p.vline(end, Rangef::new(zone.top() + 4.0, zone.bottom()), Stroke::new(1.5, WEAK));
    }

    let scrub = ui.interact(zone, Id::unique("regle"), Sense::click_and_drag());
    if (scrub.dragged() || scrub.clicked())
        && let Some(m) = scrub.interact_pointer_pos()
    {
        app.timeline.pulled = scrub.dragged();
        app.seek(ax.t(m.x));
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

/// Un clip qu'on glisse revient à son instant de départ. En changeant de piste, la main dévie toujours un peu : il s'y
/// tient alors plus fort, et ne part de côté que si on le pousse vraiment.
pub(super) fn home(away: f64, px: f32, moved: bool) -> bool {
    away.abs() * px as f64 <= if moved { 18.0 } else { 6.0 }
}

/// Le trait qui le montre, sur toute la hauteur des pistes.
pub(super) fn home_line(app: &App, ui: &Ui, t: f64) {
    let Some(z) = app.timeline.zones else { return };
    let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("départ"))).with_clip_rect(z.tracks);
    p.vline(z.ax.x(t), z.tracks.y_range(), Stroke::new(1.0, LIME));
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

/// Les pistes des calques, la première en bas. Renvoie la hauteur de son pied.
fn tracks(app: &mut App, ui: &mut Ui, body: Rect, track: Rect, ax: Axis, g: Grid, list: &[Place]) -> f32 {
    let Grid { tall, high } = g;
    let mut ui = ui.new_child(UiBuilder::new().max_rect(body));
    // On voit d'abord la première piste, tout en bas.
    let view = ScrollArea::vertical().id_salt("pistes").auto_shrink([false, false]).stick_to_bottom(true);
    view.show(&mut ui, |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(body.width(), (tall as f32 * high).max(body.height())), Sense::hover());
        let foot = all.bottom();
        let line = |row: usize| Rect::from_min_max(pos2(all.left(), foot - (row + 1) as f32 * high), pos2(all.right(), foot - row as f32 * high));
        // Un clic dans le vide ne choisit plus rien ; un cadre tiré de là choisit tout ce qu'il touche.
        let empty = Rect::from_min_max(pos2(track.left(), all.top()), pos2(track.right() + 8.0, foot));
        let blank = ui.interact(empty, ui.scope_id().with("pistes vides"), Sense::click_and_drag());
        group::empty(app, ui, &blank, ax);
        blank.context_menu(|ui| group::blank_menu(app, ui));
        for o in list.iter().filter(|o| o.end > o.start) {
            app.timeline.net(o.id, ax.x(o.start)..=ax.x(o.end), line(o.row).y_range().shrink(3.0), ui.clip_rect());
        }
        let shows = (all.height() / high).ceil() as usize;
        for row in 0..shows {
            let r = line(row);
            if !ui.is_rect_visible(r) {
                continue;
            }
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, Color32::from_rgb(0x22, 0x22, 0x27)));
            if row < tall {
                let own: Vec<Place> = list.iter().filter(|o| o.row == row && o.end > o.start).copied().collect();
                head(app, ui, row, r, track, &own);
            }
        }
        if list.is_empty() {
            let s = "Glisse ici un titre, une photo ou une vidéo : tout se range sur ces pistes.";
            ui.painter().text(pos2(track.left() + 14.0, line(0).center().y), Align2::LEFT_CENTER, s, FontId::proportional(12.5), WEAK);
        }
        let (now, seen) = (app.doc.sel, app.timeline.seen);
        if seen != now && !DragAndDrop::has_any_payload(ui.ctx()) && !ui.input(|i| i.pointer.any_down()) {
            app.timeline.seen = now;
            if let Some(o) = list.iter().find(|o| Some(o.id) == now) {
                ui.scroll_to_rect(line(o.row), None);
            }
        }
        for o in list {
            clip(app, ui, o, line(o.row), (foot, g), track, ax);
        }
        drops(app, ui, foot, g, track, ax, list);
        foot
    })
    .inner
}

/// Le début d'une piste : ce qui la montre ou la cache, la verrouille, et le nom de ce qu'on y voit maintenant.
fn head(app: &mut App, ui: &mut Ui, row: usize, r: Rect, track: Rect, own: &[Place]) {
    let r = Rect::from_min_max(r.min, pos2(track.left() - 4.0, r.bottom()));
    let p = ui.painter().clone();
    let y = r.center().y;
    let c = if own.is_empty() { Color32::from_gray(70) } else { WEAK };
    p.text(pos2(r.left() + 14.0, y), Align2::LEFT_CENTER, format!("V{}", row + 1), FontId::new(11.5, bold()), c);
    if own.is_empty() {
        return;
    }
    let all = |f: fn(&Layer) -> bool| own.iter().filter_map(|o| app.doc.project.layer(o.id)).all(f);
    let (hidden, locked) = (all(|l| !l.visible), all(|l| l.locked));
    let toggle = |ui: &mut Ui, x: f32, i: Icon, tip: &str, on: bool| {
        let q = Rect::from_center_size(pos2(r.left() + x, y), Vec2::splat(22.0));
        let b = ui.interact(q, ui.scope_id().with((tip, row)), Sense::click());
        let c = if b.hovered() { Color32::WHITE } else if on { LIME } else { Color32::from_gray(96) };
        icon(ui.painter(), q.shrink(3.5), i, c);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{tip}, piste {}", row + 1)));
        b.on_hover_text(tip).clicked()
    };
    if toggle(ui, 46.0, if hidden { Icon::EyeOff } else { Icon::Eye }, "Afficher ou masquer la piste", hidden) {
        app.doc.set_row(row, |l| l.visible = hidden);
    }
    if toggle(ui, 68.0, if locked { Icon::Lock } else { Icon::Unlock }, "Verrouiller la piste", locked) {
        app.doc.set_row(row, |l| l.locked = !locked);
    }

    // Ce qui est choisi sur cette piste, sinon ce qu'on y voit maintenant.
    let now = |o: &&Place| (o.start..o.end).contains(&app.time);
    let Some(o) = own.iter().find(|o| Some(o.id) == app.doc.sel).or_else(|| own.iter().find(|o| app.doc.has(o.id))).or_else(|| own.iter().find(now)) else { return };
    let Some(l) = app.doc.project.layer(o.id).cloned() else { return };
    let (id, on) = (l.id, app.doc.has(o.id));
    let ic = Rect::from_center_size(pos2(r.left() + 94.0, y), Vec2::splat(15.0));
    icon(&p, ic, kind_icon(&l.kind), kind_color(&l.kind));
    let text = Rect::from_min_max(pos2(r.left() + 107.0, r.top()), r.max);
    if let Some((_, s)) = app.timeline.rename.as_mut().filter(|x| x.0 == id) {
        let e = ui.put(text.shrink2(vec2(0.0, 3.0)), TextEdit::singleline(s).font(FontId::proportional(12.5)));
        e.request_focus();
        let (ok, no) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if ok || e.clicked_elsewhere() {
            let s = s.trim().to_string();
            if let Some(l) = app.doc.scene_mut().layer_mut(id).filter(|_| !s.is_empty()) {
                l.name = s;
            }
            app.timeline.rename = None;
        } else if no {
            app.timeline.rename = None;
        }
        return;
    }
    let nr = ui.interact(text.with_min_x(ic.left() - 3.0), ui.scope_id().with(("nom", id)), Sense::click());
    if nr.hovered() && !on {
        p.rect_filled(nr.rect.shrink2(vec2(0.0, 1.0)), 6, CARD);
        icon(&p, ic, kind_icon(&l.kind), kind_color(&l.kind));
    }
    let c = match (l.visible, on) {
        (false, _) => Color32::from_gray(100),
        (_, true) => Color32::WHITE,
        _ => TEXT,
    };
    p.with_clip_rect(text.intersect(ui.clip_rect())).text(text.left_center(), Align2::LEFT_CENTER, &l.name, FontId::proportional(12.5), c);
    nr.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Calque {}", l.name)));
    if nr.clicked() && ui.input(|i| i.modifiers.shift || i.modifiers.command) {
        app.doc.toggle(id);
    } else if nr.clicked() || nr.secondary_clicked() && !on {
        select(app, id);
    }
    if nr.double_clicked() {
        app.timeline.rename = Some((id, l.name.clone()));
    }
    nr.context_menu(|ui| stage::layer_menu(app, ui));
}

/// Ce qui vient de la bibliothèque et se lâche sur les pistes.
/// Un fichier de l'ordinateur tenu au-dessus de la timeline : où il ira, et ce qu'on en prendra.
fn held_file(app: &App, ui: &Ui) {
    let Some(f) = ui.input(|i| i.raw.hovered_files.first().cloned()) else { return };
    let path = f.path.unwrap_or_default();
    let (Some(at), Some(z)) = (file_pos(ui.ctx()).filter(|_| !is_project(&path) && !is_model(&path)), app.timeline.zones) else { return };
    let Some(spot) = app.timeline.spot(at) else { return };
    let (t, area, what) = match spot {
        Spot::Sound(t) if is_video(&path) => (t, z.sounds, "Seulement le son de la vidéo".to_string()),
        Spot::Sound(t) | Spot::Track(t, _) if is_sound(&path) => (t, z.sounds, format!("À {}", stage::clock(t))),
        Spot::Sound(t) => (t, z.tracks, format!("À {}", stage::clock(t))),
        Spot::Track(t, None) => (t, z.tracks, "Derrière tout le reste".into()),
        Spot::Track(t, Some(row)) => {
            let y = z.foot - row as f32 * z.grid.high;
            let r = Rect::from_x_y_ranges(z.tracks.x_range(), y - z.grid.high..=y).intersect(z.tracks);
            ui.painter().rect_filled(r, 6, LIME.gamma_multiply(0.12));
            (t, z.tracks, format!("À {}, piste V{}", stage::clock(t), row + 1))
        }
    };
    let x = z.ax.x(t).max(z.track.left());
    ui.painter().vline(x, area.y_range(), Stroke::new(2.0, LIME));
    let y = if at.y - 26.0 > z.tracks.top() { at.y - 26.0 } else { at.y + 30.0 };
    stage::tag(ui.painter(), pos2(x.within(z.track.left() + 120.0, (z.track.right() - 120.0).max(z.track.left() + 120.0)), y), &what);
}

fn drops(app: &mut App, ui: &mut Ui, foot: f32, g: Grid, track: Rect, ax: Axis, list: &[Place]) {
    let full = ui.clip_rect();
    let ok = |_: &Drag| true;
    let Some((item, at)) = hovering(ui, full) else { return };
    let held = at.x > track.left();
    let row = g.at(foot, at.y);
    let line = |row: usize| Rect::from_min_max(pos2(full.left() + 4.0, foot - (row + 1) as f32 * g.high), pos2(track.right() + 6.0, foot - row as f32 * g.high));
    // Le bloc sous la souris ; dans la colonne des noms, celui qu'on voit maintenant sur la piste.
    let t = if held { ax.t(at.x).max(0.0) } else { app.time };
    let under = list.iter().find(|o| Some(o.row) == row && (o.start..o.end).contains(&t)).copied();
    let bar = |o: &Place| {
        let x = Rangef::new(ax.x(o.start).max(track.left()), ax.x(o.end).min(track.right() + 6.0));
        Rect::from_x_y_ranges(x, line(o.row).y_range()).shrink2(vec2(0.0, 2.0))
    };
    let aim = |o: &Place| _ = ui.painter().rect(bar(o), 6, LIME.gamma_multiply(0.2), Stroke::new(2.0, LIME), StrokeKind::Outside);
    let say = |x: f32, s: &str| {
        let y = if at.y - 26.0 > full.top() { at.y - 26.0 } else { at.y + 30.0 };
        stage::tag(ui.painter(), pos2(x.within(track.left() + 120.0, (track.right() - 120.0).max(track.left() + 120.0)), y), s);
    };
    if item.is_sound() {
        // Au bout de sa barre, c'est le départ du calque qu'on vise.
        let on = under.map(|o| {
            let late = held && t > o.start + (o.end - o.start) * 0.75;
            if late { Hook::Exit(o.id) } else { Hook::Enter(o.id) }
        });
        let t = on.and_then(|h| app.doc.project.moment(h)).unwrap_or(t);
        let x = ax.x(t).max(track.left());
        ui.painter().vline(x, full.y_range(), Stroke::new(1.5, LIME));
        under.iter().for_each(aim);
        say(x, &on.map_or(format!("À {}", stage::clock(t)), |h| stage::capital(&app.hook_name(h))));
        if dropped(ui, full, ok).is_some() {
            app.sound_item(item, Then::Put(on, t));
        }
        return;
    }
    if let Drag::Pass(k) = item {
        // Près d'une coupe, elle s'y met ; loin de toutes, elle va où on la lâche. Posée à côté d'une coupe
        // qu'elle recouvre, elle ne relierait rien. Un fondu, lui, n'a de sens que sur une coupe.
        let dur = app.doc.project.duration();
        let reach = (40.0 / ax.px as f64).max(k.length() as f64 / 2.0);
        let near = app.doc.near_cut(t).filter(|c| !held || !k.is_pass() || (c - t).abs() < reach);
        let to = near.or((held && k.is_pass() && dur > 0.4).then(|| ((t * 20.0).round() / 20.0).within(0.2, dur - 0.2)));
        if let Some(t) = to {
            let half = k.length() as f64 / 2.0;
            let r = Rect::from_x_y_ranges(ax.x((t - half).max(0.0)).max(track.left())..=ax.x((t + half).min(dur)).max(track.left()), full.y_range());
            ui.painter().rect_filled(r, 4, LIME.gamma_multiply(0.18));
            ui.painter().vline(ax.x(t).max(track.left()), full.y_range(), Stroke::new(2.0, LIME));
            let what = if near.is_some() { joint_name(t) } else { format!("À {}", stage::clock(t)) };
            say(ax.x(t), &stage::capital(&what));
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
        Drag::Element(_) => {
            ui.painter().rect_filled(line(row.unwrap_or(0)), 6, LIME.gamma_multiply(0.12));
            if held {
                ui.painter().vline(at.x, full.y_range(), Stroke::new(1.5, LIME));
                say(at.x, &if row.is_none() { "Derrière tout le reste".into() } else { format!("À {}, piste V{}", stage::clock(t), row.unwrap_or(0) + 1) });
            }
        }
        Drag::Template(i) => {
            let t = if app.doc.bare() { 0.0 } else { t };
            ui.painter().vline(ax.x(t).max(track.left()), full.y_range(), Stroke::new(2.0, LIME));
            let film = templates::ALL[i].group == templates::ON_FILM && app.doc.project.on_film(t);
            say(ax.x(t), if film { "Poser sur la vidéo" } else { "Poser ce modèle ici" });
        }
        Drag::Model(_) => {
            let t = if app.doc.bare() { 0.0 } else { t };
            ui.painter().vline(ax.x(t).max(track.left()), full.y_range(), Stroke::new(2.0, LIME));
            say(ax.x(t), "Poser ce modèle ici");
        }
        Drag::Camera(_) => {
            ui.painter().vline(ax.x(t).max(track.left()), full.y_range(), Stroke::new(2.0, LIME));
            say(ax.x(t), &format!("Une caméra à {}, sur ce qui est dessous", stage::clock(t)));
        }
        d if d.targets_layer() => under.iter().for_each(aim),
        _ => {}
    }
    match dropped(ui, full, ok) {
        Some((Drag::Element(e), _)) => app.insert_at(e, (t * 20.0).round() / 20.0, row),
        Some((Drag::Template(i), _)) => app.template_at(i, t),
        Some((Drag::Model(id), _)) => app.use_model(id, crate::own::To::Here(t)),
        Some((Drag::Folk(id), _)) => {
            app.seek((t * 20.0).round() / 20.0);
            app.add_person(id, None);
        }
        // Une action commence là où on la lâche.
        Some((d, _)) if d.is_play() && under.is_some() => {
            app.seek(t);
            app.drop_on(under.unwrap().id, d);
        }
        // Sur un clip de caméra, il en change le mouvement ; ailleurs il en pose un autre.
        Some((Drag::Camera(m), _)) => match under.filter(|o| app.doc.project.layer(o.id).is_some_and(|l| matches!(l.kind, Kind::Camera(_)))) {
            Some(o) => {
                app.doc.choose(Some(o.id));
                app.film(m);
            }
            None => app.film_at(m, (t * 20.0).round() / 20.0, under.is_none().then_some(row).flatten()),
        },
        Some((d, _)) => match under {
            Some(o) => app.drop_on(o.id, d),
            None => app.fail("Dépose l'effet sur un bloc : un texte, une photo, une vidéo…"),
        },
        None => {}
    }
}

/// Choisit un calque ; s'il n'est pas visible à cet instant, on va le voir.
fn select(app: &mut App, id: u64) {
    app.doc.choose(Some(id));
    let t = app.time;
    if let Some(l) = app.doc.layer()
        && l.visible
        && !l.is_tool()
        && app.play.is_none()
        && (!l.active_at(t) || t < l.rest_time() - 0.05)
    {
        let r = l.rest_time();
        app.seek(r);
    }
}

/// Le bloc d'un calque sur sa piste. `film` : la règle de toute la vidéo ; `grid` : le pied des pistes, et les pistes.
fn clip(app: &mut App, ui: &mut Ui, o: &Place, r: Rect, grid: (f32, Grid), track: Rect, film: Axis) {
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    let key = |k: &'static str| ui.scope_id().with((k, o.id));
    let tied = ["barre", "debut", "bout"].iter().any(|k| ui.ctx().is_being_dragged(key(k)));
    let x = Rangef::new(film.x(o.start), film.x(o.end));
    if !tied && (o.end <= o.start || x.max < zone.left() || x.min > zone.right() || !ui.is_rect_visible(r)) {
        return;
    }
    block(app, ui, o, r, grid, zone, film);
}

fn block(app: &mut App, ui: &mut Ui, o: &Place, r: Rect, (foot, g): (f32, Grid), zone: Rect, ax: Axis) {
    let id = o.id;
    let Some(l) = app.doc.scene().layer(id).cloned() else { return };
    let l = &l;
    let (on, col) = (app.doc.has(id), kind_color(&l.kind));
    let p = ui.painter_at(zone.intersect(ui.clip_rect()));
    let bar = Rect::from_min_max(pos2(ax.x(l.start), r.top() + 3.0), pos2(ax.x(l.end), r.bottom() - 3.0));
    let fill = if l.visible { col.gamma_multiply(if on { 1.0 } else { 0.72 }) } else { CARD };
    p.rect_filled(bar, 6, fill);
    let film = l.take().cloned().zip(app.doc.scene().layer(id).and_then(|l| app.doc.video_of(l)).cloned());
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

    if !roams(l) {
        // La coupe est en son milieu, ou à sa fin.
        let b = bar.shrink(4.0);
        p.line_segment([b.left_bottom(), b.right_top()], Stroke::new(1.0, Color32::from_white_alpha(90)));
        p.vline(ax.x(l.seam()), bar.y_range(), Stroke::new(1.5, Color32::from_white_alpha(210)));
    }

    // Suivi d'un objet : passages où il se cache, et points posés.
    let trace = if l.follow.is_some() { follow::trace(&app.doc.project, l) } else { Default::default() };
    // Dans une traversée : une fois la carte passée derrière la caméra, on ne la voit plus.
    let s = app.doc.scene();
    let film_of = s.camera_over(l, l.start.max(app.time).min(l.end - 1e-3)).and_then(Layer::filming).filter(|f| f.travel > 0.0);
    let deep = s.depth_of(l).zip(film_of);
    let past = deep.and_then(|(d, f)| f.passed(d)).map(|t| (t - l.start, l.len())).filter(|(a, b)| a < b);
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
    if let Some(t) = deep.filter(|_| l.follow.is_none()).map(|(d, f)| f.reached(d)).filter(|t| *t >= l.start && *t < l.end) {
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
    if let Kind::Camera(r) = &l.kind {
        parts.push(camera::name(r));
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
    group::chain(app, &p, bar, id);
    if app.timeline.blade && !l.locked {
        let shown = bar.intersect(zone).intersect(ui.clip_rect());
        app.timeline.bars.push((shown, id, 0));
    }
    if l.locked {
        let b = ui.interact(bar.intersect(zone), ui.scope_id().with(("barre", id)), Sense::click());
        if b.clicked() && ui.input(|i| i.modifiers.shift || i.modifiers.command) {
            app.doc.toggle(id);
        } else if b.clicked() || b.secondary_clicked() && !on {
            select(app, id);
        }
        b.context_menu(|ui| stage::layer_menu(app, ui));
        return;
    }

    // Aimantation sur les repères utiles et les temps de la musique, sinon sur une grille de 0,05 s.
    let (marks, beats, head) = (app.timeline.marks.clone(), app.timeline.beats.clone(), app.time);
    let free = ui.input(|i| i.modifiers.shift);
    // Instants de toute la vidéo.
    let near = |t: f64| {
        let all = marks.iter().filter(|m| m.1 != id).map(|m| m.0).chain([head]);
        beats.near(t, ax.px).or_else(|| nearest(all, t, (6.0 / ax.px) as f64)).filter(|_| !free)
    };
    let step = if free { 100.0 } else { 20.0 };
    let grid = |t: f64| (t * step).round() / step;
    let snap = |t: f64| near(t).unwrap_or(grid(t));
    let dur = app.doc.project.duration();
    let body = ui.interact(bar.intersect(zone), ui.scope_id().with(("barre", id)), Sense::click_and_drag());
    // Surtout du côté du clip : quand deux clips se touchent, chacun garde son bord.
    let inside = (bar.width() / 6.0).min(3.5);
    let edge = |x: f32| Rect::from_center_size(pos2(x, r.center().y), vec2(10.0, ROW)).intersect(zone);
    let sense = Sense::click_and_drag();
    let pass = matches!(l.kind, Kind::Pass(_));
    let mut change: Option<Box<dyn FnOnce(&mut Layer)>> = None;
    let origin = |ui: &Ui, resp: &Response, v: f64| -> f64 {
        // Valeur au début du geste, pour appliquer le déplacement total sans dérive.
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(resp.id, v));
        }
        ui.data(|d| d.get_temp(resp.id)).unwrap_or(v)
    };
    let moved = |resp: &Response| (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64;

    if group::take(app, ui, &body, id) {
        return;
    }
    if body.double_clicked() && l.block().is_some() {
        app.timeline.opens = Some(id);
        return;
    }
    if body.double_clicked() && matches!(l.kind, Kind::Text(_) | Kind::Label(_) | Kind::Banner(_)) {
        app.focus_text = true;
    }
    // Un calque se glisse partout dans la vidéo, d'une piste à l'autre. Chaque image du geste repart du début :
    // on retient où l'on tient le bloc, et sur quelle piste.
    let roams = roams(l);
    let press = |ui: &Ui| ui.input(|i| i.pointer.press_origin()).unwrap_or(r.center());
    let mouse = ui.ctx().pointer_latest_pos().unwrap_or(r.center());
    let mut note = None;
    if body.drag_started() && roams {
        app.doc.commit();
        let m = press(ui);
        ui.data_mut(|d| d.insert_temp(body.id, (ax.t(m.x) - o.start, o.row, g.at(foot, m.y))));
    } else if body.drag_started() {
        app.doc.commit();
        let m = press(ui);
        // Vrai dès qu'elle a changé de piste.
        ui.data_mut(|d| d.insert_temp(body.id, (ax.t(m.x) - o.start, o.row, g.at(foot, m.y), false)));
    }
    if body.dragged() && roams {
        app.timeline.pulled = true;
        if body.total_drag_delta().is_some_and(|d| d != Vec2::ZERO)
            && let Some((held, row, pressed)) = ui.data(|d| d.get_temp::<(f64, usize, Option<usize>)>(body.id))
        {
            let v = ax.t(mouse.x) - held;
            let at = g.at(foot, mouse.y);
            // Où il était quand on l'a pris.
            let was = ax.t(press(ui).x) - held;
            let stays = !free && home(v - was, ax.px, at != pressed);
            let to = if stays { was } else { stick(v, l.len(), near).unwrap_or(grid(v)).max(0.0) };
            let low = app.timeline.zones.map(|z| z.sounds).filter(|r| film.is_some() && r.contains(mouse));
            ui.data_mut(|d| d.insert_temp(body.id, low.map(|_| to)));
            if let Some(low) = low {
                // Tenue au-dessus des sons, une vidéo reste à sa place : elle n'y laisserait que son son.
                app.doc.rewind();
                app.doc.sel = Some(id);
                let mute = film.as_ref().is_some_and(|(_, v)| !v.has_sound());
                let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("son à prendre"))).with_clip_rect(low);
                let x = Rangef::new(ax.x(to), ax.x(to + l.len()));
                let ghost = Rect::from_x_y_ranges(x, mouse.y - 14.0..=mouse.y + 14.0);
                p.rect(ghost, 6, SOUND.gamma_multiply(0.45), Stroke::new(1.5, if mute { REC } else { Color32::WHITE }), StrokeKind::Inside);
                note = Some(if mute { "Cette vidéo n'a pas de son".into() } else { "Seulement le son de la vidéo".into() });
            } else {
                let row = if at == pressed { Some(row) } else { at };
                app.doc.move_clip(id, to, row);
                if stays && at != pressed {
                    home_line(app, ui, to);
                }
                note = Some(if ax.t(zone.right()) > 60.0 { stage::clock(to) } else { format!("{to:.2} s") });
            }
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if body.drag_stopped() {
        if let Some(at) = ui.data_mut(|d| d.remove_temp::<Option<f64>>(body.id)).flatten() {
            app.take_sound(id, false, Some(at));
        }
        // Il a pu passer au-dessus de tout, hors de la vue.
        app.timeline.seen = None;
    } else if body.dragged() {
        let grip = ui.data(|d| d.get_temp::<(f64, usize, Option<usize>, bool)>(body.id));
        let (held, row, pressed, away) = grip.unwrap_or((0.0, o.row, None, false));
        let v = if grip.is_some() { ax.t(mouse.x) - held } else { l.start };
        let len = l.len();
        // Une transition se met sur la coupe qu'elle recouvre.
        let seam = l.seam() - l.start;
        let cut = || nearest(app.doc.inner_cuts().into_iter(), v + seam, len / 2.0).filter(|_| !free);
        let to = cut().or_else(|| near(v + seam)).map(|m| m - seam);
        let at = g.at(foot, mouse.y);
        let was = ax.t(press(ui).x) - held;
        let stays = grip.is_some() && !free && home(v - was, ax.px, at != pressed);
        let s = if stays { was } else { to.unwrap_or(grid(v)).within(0.0, (dur - len).max(0.0)) };
        if stays && at != pressed {
            home_line(app, ui, s);
        }
        if grip.is_some() && (away || at != pressed) {
            // Elle passe au-dessus d'un plan, ou en dessous.
            app.doc.move_clip(id, s, if at == pressed { Some(row) } else { at });
            ui.data_mut(|d| d.insert_temp(body.id, (held, row, pressed, true)));
        } else {
            change = Some(Box::new(move |l| {
                l.start = s;
                l.end = s + len;
            }));
        }
    }
    let left = ui.interact(edge(bar.left() + inside), ui.scope_id().with(("debut", id)), sense);
    let right = ui.interact(edge(bar.right() - inside), ui.scope_id().with(("bout", id)), sense);
    for (side, resp, at) in [(Edge::Start, &left, l.start), (Edge::End, &right, l.end)] {
        if resp.drag_started() {
            app.doc.commit();
            // Avec Alt, un bord se tire sans emmener ceux des clips liés.
            if ui.input(|i| i.modifiers.alt) {
                app.doc.choose_only(id);
            } else {
                app.doc.choose(Some(id));
            }
            let held = ax.t(press(ui).x) - at;
            ui.data_mut(|d| d.insert_temp(resp.id, held));
        }
        if !resp.dragged() || resp.total_drag_delta().is_none_or(|d| d.x == 0.0) {
            continue;
        }
        app.timeline.pulled = true;
        let v = ax.t(mouse.x) - ui.data(|d| d.get_temp::<f64>(resp.id)).unwrap_or_default();
        let t = near(v).unwrap_or(grid(v));
        if pass {
            // Les deux côtés d'une transition vont ensemble.
            let late = matches!(&l.kind, Kind::Pass(p) if p.late);
            let half = if side == Edge::Start { l.seam() - t } else { t - l.seam() };
            change = Some(Box::new(move |l| spread(l, half.max(0.0) * if late { 1.0 } else { 2.0 }, dur)));
        } else {
            app.doc.stretch_clip(id, side, t);
            note = app.doc.layer().map(|l| format!("{:.2} s", l.len()));
        }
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
            let v = (origin(ui, &k, d) + moved(&k)).within(delay + 0.05, l.len());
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
            let v = (origin(ui, &k, d) - moved(&k)).within(0.05, l.len());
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
        let here = on && (app.time - l.start - t).abs() < app.frame_len() * 0.6;
        let hot = k.hovered() || k.dragged();
        icon(&p, q.expand(if hot { 1.5 } else { 0.0 }), Icon::DiamondFull, if here { LIME } else { Color32::WHITE });
        icon(&p, q.expand(if hot { 1.5 } else { 0.0 }), Icon::Diamond, DARK);
        if k.clicked() {
            app.doc.sel = Some(id);
            app.seek(l.start + t);
        }
        if k.dragged() {
            let v = (snap(l.start + origin(ui, &k, t) + moved(&k)) - l.start).within(0.0, l.len());
            // Deux images clés ne se croisent pas : l'ordre reste celui qu'on voit.
            let lo = if i > 0 { times[i - 1] + 0.02 } else { 0.0 };
            let hi = times.get(i + 1).map_or(l.len(), |n| n - 0.02);
            let v = v.within(lo, hi.max(lo));
            app.doc.sel = Some(id);
            change = Some(Box::new(move |l| {
                for p in Prop::ALL {
                    l.move_key(p, t, v);
                }
            }));
        }
        k.on_hover_text("Image clé : clic pour y aller, glisser pour la décaler");
    }
    camera::keys(app, ui, id, bar, zone, ax);
    super::folk::marks(app, ui, &l, bar, zone, ax);
    if let Some(f) = change {
        app.doc.sel = Some(id);
        if let Some(l) = app.doc.layer_mut() {
            f(l);
        }
    }
    if let Some(s) = note {
        // Au-dessus de tout : le bloc peut être tout en haut des pistes.
        let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("mesure")));
        let y = if app.timeline.zones.is_some_and(|z| z.sounds.contains(mouse)) { mouse.y - 30.0 } else { r.top() - 12.0 };
        stage::tag(&p, pos2(mouse.x, y), &s.replace('.', ","));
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
