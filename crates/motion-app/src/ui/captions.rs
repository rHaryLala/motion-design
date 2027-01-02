//! Les sous-titres : leur piste en haut de la timeline, leurs textes à gauche et leur style à droite.

use motion_core::Within;
use super::inspector::{choice, color_row, face, num, section};
use super::group;
use super::timeline::{Axis, nearest, stick};
use crate::app::App;
use crate::hear::Speaker;
use crate::keys::say;
use crate::theme::*;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::*;
use motion_core::captions::{Edge, Look, SIZES, Shown, Style, Track};
use motion_core::text::words;
use motion_core::{Color, Fill, Project, Scene, Source};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    /// Les sous-titres de ce projet, dans l'ordre où ils passent.
    list: Arc<Vec<Shown>>,
    of: Option<Project>,
    /// Le texte choisi doit recevoir le curseur, à cet endroit de l'écran s'il a été montré du doigt.
    focus: Option<Option<Pos2>>,
    /// On écrit dans un sous-titre.
    pub typing: bool,
    /// Dernière place du curseur, en nombre de lettres, dans ce sous-titre.
    cursor: Option<(u64, usize)>,
    held: Option<Held>,
    /// Ligne à amener à l'écran.
    reveal: Option<(u64, usize)>,
    /// Mot à remplacer partout, et le nouveau.
    swap: Option<(String, String)>,
    /// Hauteur des textes, pour cette largeur de liste.
    tall: (f32, HashMap<String, f32>),
    /// Dernier sous-titre suivi pendant la lecture.
    passed: Option<(u64, usize)>,
}

/// Un bloc tenu à la souris. Tout repart de l'état de départ : le voisin qu'on repousse revient si on recule.
struct Held {
    track: Track,
    next: u64,
    list: Arc<Vec<Shown>>,
    id: u64,
    piece: usize,
    part: Part,
    from: f64,
    len: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Body,
    Side(Edge),
}

const ROW: f32 = 32.0;
const LINE_ROW: f32 = 30.0;
const GUTTER: f32 = 50.0;

/// Les sous-titres du projet ouvert.
pub fn list(app: &mut App) -> Arc<Vec<Shown>> {
    let (p, st) = (&app.doc.project, &mut app.captions);
    if st.of.as_ref() != Some(p) {
        st.list = Arc::new(p.subtitles());
        st.of = Some(p.clone());
    }
    st.list.clone()
}

fn chosen(app: &App, s: &Shown) -> bool {
    app.doc.sel == Some(s.id) && app.doc.piece == s.piece
}

pub(super) fn clock(t: f64) -> String {
    format!("{}:{:04.1}", (t / 60.0) as u32, t % 60.0).replace('.', ",")
}

/// Une seule ligne, pour un bloc ou une bulle.
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl App {
    /// Amène la tête de lecture sur ce sous-titre, une fois qu'il est bien visible.
    pub fn show_caption(&mut self, s: &Shown) {
        self.timeline.reveal = Some((s.start, s.end));
        let at = s.start + (s.end - s.start).min(0.4) / 2.0;
        if self.time < s.start + 0.05 || self.time > s.end - self.frame_len() {
            self.seek(at);
        }
    }

    /// Choisit ce sous-titre et ouvre son texte.
    pub fn edit_caption(&mut self, s: &Shown, at: Option<Pos2>) {
        self.doc.pick(s);
        self.library.tab = super::library::Tab::Captions;
        self.captions.focus = Some(at);
        self.captions.reveal = Some((s.id, s.piece));
    }

    fn choose_caption(&mut self, s: &Shown) {
        self.doc.pick(s);
        self.library.tab = super::library::Tab::Captions;
        self.captions.reveal = Some((s.id, s.piece));
        self.show_caption(s);
    }

    /// Un sous-titre vide à cet instant, prêt à être écrit.
    pub fn add_caption(&mut self, t: f64) {
        match self.doc.project.add_caption(t) {
            Some(id) => {
                self.doc.sel = Some(id);
                self.doc.piece = 0;
                if let Some(s) = self.doc.shown() {
                    self.edit_caption(&s, None);
                    self.show_caption(&s);
                }
            }
            None => self.fail("Il n'y a plus de place pour un sous-titre dans la vidéo"),
        }
    }

    pub fn join_captions(&mut self) {
        let Some(s) = self.doc.shown() else { return };
        if self.doc.project.join_caption(s.id, s.piece) {
            self.doc.pick_near(s.start);
        } else {
            self.fail("C'est le dernier sous-titre : il n'y en a pas après lui");
        }
    }

    /// Coupe ce qui est choisi à la tête de lecture.
    pub fn split(&mut self) {
        let t = self.time;
        if !self.doc.split(t) {
            self.fail("Place la tête de lecture entre deux mots de ce sous-titre, puis recommence");
        }
    }

    /// Coupe à l'endroit du curseur s'il est entre deux mots du texte, sinon à la tête de lecture.
    fn split_text(&mut self) {
        let Some(s) = self.doc.shown() else { return };
        let word = self.captions.cursor.filter(|c| c.0 == s.id).and_then(|c| word_at(&s.text, c.1));
        let Some(w) = word.and_then(|k| s.said.get(k)) else { return self.split() };
        match self.doc.project.split_caption(s.id, s.piece, w[0]) {
            Some(new) => {
                (self.doc.sel, self.doc.piece) = (Some(new), 0);
                self.captions.reveal = Some((new, 0));
            }
            None => self.fail("Ce sous-titre est trop court pour être coupé là"),
        }
    }

    /// Fait entendre ce sous-titre, puis revient dessus.
    pub fn hear_caption(&mut self, s: &Shown) {
        self.seek(s.start + (s.end - s.start).min(0.4) / 2.0);
        self.preview_span((s.start - 0.1).max(0.0), s.end + 0.15);
    }

    /// À la fin de chaque image : un sous-titre laissé vide disparaît.
    pub fn settle_text(&mut self) {
        if !self.captions.typing && self.captions.focus.is_none() && self.captions.held.is_none() {
            self.doc.project.tidy_captions();
        }
    }
}

/// Rang du mot qui commence après `at` lettres. Rien au début ou à la fin du texte.
fn word_at(text: &str, at: usize) -> Option<usize> {
    let byte = text.char_indices().nth(at).map_or(text.len(), |c| c.0);
    let all = words(text);
    let start = |w: &&str| w.as_ptr() as usize - text.as_ptr() as usize;
    // Au milieu d'un mot, on coupe avant lui.
    let k = all.partition_point(|w| start(w) + w.len() <= byte);
    (k > 0 && k < all.len()).then_some(k)
}

// ---------------------------------------------------------------- piste

/// Hauteur réservée en haut de la timeline.
pub fn height(app: &App) -> f32 {
    let some = app.doc.project.captions.as_ref().is_some_and(|t| !t.items.is_empty());
    // Une voix dont les mots s'affichent déjà, calés un par un, n'attend pas de sous-titres.
    let ask = app.listening.is_some()
        || !some && app.doc.project.voice().is_none() && app.speakers().iter().any(|s| !s.music);
    (if some { ROW } else { 0.0 }) + if ask { LINE_ROW } else { 0.0 }
}

pub(super) fn lane(app: &mut App, ui: &mut Ui, area: Rect, track: Rect, ax: Axis) {
    if area.height() < 1.0 {
        return;
    }
    ui.painter().rect_filled(area, 0, Color32::from_rgb(0x16, 0x16, 0x19));
    ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(1.0, LINE));
    let mut left = area;
    if app.doc.project.captions.as_ref().is_some_and(|t| !t.items.is_empty()) {
        let row = Rect::from_min_size(area.min, vec2(area.width(), ROW));
        head(app, ui, row, track);
        blocks(app, ui, row, track, ax);
        left.min.y += ROW;
    }
    if left.height() < 1.0 {
        return;
    }
    let r = left.shrink2(vec2(10.0, 3.0));
    if app.listening.is_some() {
        progress(app, ui, r);
        return;
    }
    let resp = ui.interact(r, Id::unique("demander des sous-titres"), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6, CARD);
    }
    icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(12.0, 0.0), Vec2::splat(17.0)), Icon::Caption, CAPTION);
    let c = if resp.hovered() { TEXT } else { WEAK };
    ui.painter().text(r.left_center() + vec2(28.0, 0.0), Align2::LEFT_CENTER, "Sous-titres automatiques", FontId::proportional(12.5), c);
    let s = "Clique ici : le logiciel écoute la voix et écrit ce qu'elle dit";
    ui.painter().text(pos2(track.left() + 14.0, r.center().y), Align2::LEFT_CENTER, s, FontId::proportional(12.0), Color32::from_gray(120));
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Sous-titres automatiques"));
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        let list = app.speakers().into_iter().filter(|s| !s.music).collect();
        app.write_captions(list);
    }
}

/// Avancée de l'écoute, avec de quoi l'arrêter.
pub(super) fn progress(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(l) = &app.listening else { return };
    let x = l.progress();
    let p = ui.painter();
    p.rect_filled(r, 6, CARD);
    p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * x, r.height())), 6, LIME.gamma_multiply(0.3));
    let q = Rect::from_min_max(pos2(r.right() - 74.0, r.top()), r.max);
    let s = if x > 0.0 { format!("J'écoute « {} »… {:.0} %", l.now.name, x * 100.0) } else { format!("Je prépare l'écoute de « {} »…", l.now.name) };
    let f = FontId::proportional(12.5);
    let s = shorten(p, &s, &f, q.left() - r.left() - 18.0);
    p.text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, s, f, TEXT);
    let stop = ui.interact(q, ui.scope_id().with("arrêter l'écoute"), Sense::click());
    let c = if stop.hovered() { Color32::WHITE } else { LIME };
    ui.painter().text(q.center(), Align2::CENTER_CENTER, "Annuler", FontId::new(12.5, bold()), c);
    stop.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Annuler l'écoute"));
    if stop.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.stop_listening();
    }
}

fn head(app: &mut App, ui: &mut Ui, r: Rect, track: Rect) {
    let t = app.doc.project.captions.as_ref().unwrap();
    let (shown, locked) = (t.shown, t.locked);
    let y = r.center().y;
    let button = |ui: &mut Ui, x: f32, i: Icon, tip: &str, c: Color32| {
        let q = Rect::from_center_size(pos2(x, y), Vec2::splat(22.0));
        let b = ui.interact(q, ui.scope_id().with((tip, "sous-titres")), Sense::click());
        icon(ui.painter(), q.shrink(3.5), i, if b.hovered() { Color32::WHITE } else { c });
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        b.on_hover_text(tip).clicked()
    };
    let gray = Color32::from_gray(96);
    let eye = if shown { (Icon::Eye, gray) } else { (Icon::EyeOff, LIME) };
    let lock = if locked { (Icon::Lock, LIME) } else { (Icon::Unlock, gray) };
    let hide = button(ui, r.left() + 20.0, eye.0, "Afficher ou masquer les sous-titres", eye.1);
    let hold = button(ui, r.left() + 44.0, lock.0, "Verrouiller les sous-titres", lock.1);
    let more = button(ui, track.left() - 18.0, Icon::Plus, "Ajouter un sous-titre à la tête de lecture", WEAK);
    icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 75.0, y), Vec2::splat(16.0)), Icon::Caption, CAPTION);
    let q = Rect::from_min_max(pos2(r.left() + 62.0, r.top() + 2.0), pos2(track.left() - 32.0, r.bottom() - 2.0));
    let name = ui.interact(q, ui.scope_id().with("piste des sous-titres"), Sense::click());
    let c = if !shown { Color32::from_gray(100) } else if name.hovered() { Color32::WHITE } else { TEXT };
    ui.painter().text(pos2(r.left() + 90.0, y), Align2::LEFT_CENTER, "Sous-titres", FontId::proportional(12.5), c);
    name.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Piste des sous-titres"));
    if name.on_hover_text("Ouvrir la liste des textes et leur style").clicked() {
        let all = list(app);
        if let Some(s) = all.iter().find(|s| s.end > app.time).or(all.last()) {
            app.choose_caption(s);
        }
    }
    let t = app.doc.project.captions.as_mut().unwrap();
    t.shown ^= hide;
    t.locked ^= hold;
    if more {
        app.add_caption(app.time);
    }
}

/// Le bloc sous ce point, et ce qu'on y prend. Un bord se prend aussi juste à côté du bloc.
fn grip(bars: &[(usize, Rangef)], x: f32) -> Option<(usize, Part)> {
    if let Some((i, b)) = bars.iter().find(|b| x >= b.1.min && x < b.1.max) {
        let edge = if b.span() < 14.0 { 0.0 } else { (b.span() / 4.0).min(7.0) };
        let part = match x {
            x if x < b.min + edge => Part::Side(Edge::Start),
            x if x > b.max - edge => Part::Side(Edge::End),
            _ => Part::Body,
        };
        return Some((*i, part));
    }
    let sides = bars.iter().flat_map(|(i, b)| [(b.min - x, *i, Edge::Start), (x - b.max, *i, Edge::End)]);
    let near = sides.filter(|s| (0.0..5.0).contains(&s.0)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some((near.1, Part::Side(near.2)))
}

fn blocks(app: &mut App, ui: &mut Ui, r: Rect, track: Rect, ax: Axis) {
    let zone = Rect::from_min_max(pos2(track.left() - 3.0, r.top()), pos2(track.right() + 8.0, r.bottom()));
    let p = ui.painter_at(zone);
    let resp = ui.interact(zone, Id::unique("blocs des sous-titres"), Sense::click_and_drag());
    if app.timeline.lasso.is_some() {
        for s in list(app).iter() {
            app.timeline.net(s.id, ax.x(s.start)..=ax.x(s.end), r.y_range().shrink(3.0), zone);
        }
    }
    drag(app, ui, &resp, zone, ax);

    let all = list(app);
    let bars = spans(&all, ax, zone);
    let over = resp.hover_pos().and_then(|m| grip(&bars, m.x)).filter(|_| app.captions.held.is_none());
    let t = app.doc.project.captions.as_ref().unwrap();
    let (locked, base) = (t.locked, if t.shown { CAPTION } else { Color32::from_gray(110) });
    for (i, x) in &bars {
        let s = &all[*i];
        let on = chosen(app, s) || app.doc.sel != Some(s.id) && app.doc.has(s.id);
        // Un cheveu sépare deux blocs qui se touchent.
        let bar = Rect::from_x_y_ranges(Rangef::new(x.min + 0.5, (x.max - 0.5).max(x.min + 1.5)), r.y_range().shrink(3.0));
        let hot = over.is_some_and(|o| o.0 == *i);
        if app.timeline.blade && !locked {
            app.timeline.bars.push((bar.intersect(zone), s.id, s.piece));
        }
        p.rect_filled(bar, 5, base.gamma_multiply(if on { 0.55 } else if hot { 0.42 } else { 0.3 }));
        let seen = bar.intersect(zone);
        if seen.width() > 16.0 {
            let text = if s.text.trim().is_empty() { "…".into() } else { flat(&s.text) };
            let q = p.with_clip_rect(seen.shrink2(vec2(5.0, 0.0)));
            let c = if on { Color32::WHITE } else { TEXT };
            q.text(pos2(seen.left() + 6.0, r.center().y - 0.5), Align2::LEFT_CENTER, text, FontId::proportional(11.5), c);
        }
        if on {
            p.rect_stroke(bar, 5, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
            // Où commence chaque mot : là où un bord s'aimante et où l'on peut couper.
            for w in s.said.iter().skip(1).map(|w| ax.x(w[0])).filter(|x| bar.width() > 9.0 * s.said.len() as f32 && bar.x_range().contains(*x)) {
                p.vline(w, Rangef::new(bar.bottom() - 6.0, bar.bottom() - 1.5), Stroke::new(1.0, Color32::from_white_alpha(170)));
            }
        }
        group::chain(app, &p, bar, s.id);
        if t.get(s.id).is_some_and(|c| c.look.is_some()) && bar.width() > 12.0 {
            p.circle_filled(bar.right_top() + vec2(-6.0, 6.0), 2.5, LIME);
        }
    }

    if let Some(h) = &app.captions.held
        && let Some(s) = app.doc.shown()
    {
        let n = if h.part == Part::Body { format!("{:.2} s", s.start) } else { format!("{:.2} s", s.end - s.start) };
        let x = match h.part {
            Part::Body => (ax.x(s.start) + ax.x(s.end)) / 2.0,
            Part::Side(Edge::Start) => ax.x(s.start) + 28.0,
            Part::Side(Edge::End) => ax.x(s.end) - 28.0,
        };
        let g = p.layout_no_wrap(n.replace('.', ","), FontId::new(12.0, bold()), DARK);
        let q = Rect::from_center_size(pos2(x.within(zone.left() + 30.0, zone.right() - 30.0), r.center().y), g.size() + vec2(12.0, 6.0));
        p.rect_filled(q, 5, LIME);
        p.galley(q.min + vec2(6.0, 3.0), g, DARK);
    }
    match over {
        Some((_, Part::Side(_))) if !locked => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
        Some(_) => ui.ctx().set_cursor_icon(CursorIcon::PointingHand),
        None => {}
    }

    if resp.clicked() || resp.secondary_clicked() {
        match over {
            Some((i, _)) if resp.double_clicked() => {
                app.choose_caption(&all[i]);
                app.edit_caption(&all[i], None);
            }
            Some((i, _)) => {
                let s = &all[i];
                let plain = !app.timeline.after && ui.input(|i| !i.modifiers.any());
                let held = resp.secondary_clicked() && app.doc.has(s.id);
                if plain && !held {
                    app.choose_caption(s);
                }
                if !held {
                    group::take(app, ui, &resp, s.id);
                    app.doc.piece = if app.doc.sel == Some(s.id) { s.piece } else { 0 };
                }
            }
            None if resp.double_clicked() && !locked => {
                let at = resp.interact_pointer_pos().map_or(app.time, |m| ax.t(m.x));
                app.add_caption(at);
            }
            None => group::empty(app, ui, &resp, ax),
        }
    }
    if app.doc.caption().is_some() {
        resp.context_menu(|ui| menu(app, ui));
    } else if let Some((i, _)) = over {
        let s = &all[i];
        resp.on_hover_text_at_pointer(flat(&s.text));
    }
}

/// Place à l'écran des sous-titres qui se voient dans cette zone.
fn spans(all: &[Shown], ax: Axis, zone: Rect) -> Vec<(usize, Rangef)> {
    let one = |s: &Shown| Rangef::new(ax.x(s.start), ax.x(s.end));
    let bars = all.iter().enumerate().map(|(i, s)| (i, one(s)));
    bars.filter(|(_, b)| b.max > zone.left() && b.min < zone.right()).collect()
}

/// Glisser un bloc ou tirer un de ses bords.
fn drag(app: &mut App, ui: &Ui, resp: &Response, zone: Rect, ax: Axis) {
    let locked = app.doc.project.captions.as_ref().is_some_and(|t| t.locked);
    if resp.drag_started_by(PointerButton::Primary) && !locked {
        // L'endroit où l'on a appuyé : une souris rapide a déjà quitté le bord.
        let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        let all = list(app);
        let found = press.and_then(|m| grip(&spans(&all, ax, zone), m.x));
        if found.is_none() {
            group::empty(app, ui, resp, ax);
        }
        if let Some((i, Part::Body)) = found {
            let s = &all[i];
            if app.doc.sel != Some(s.id) {
                app.doc.piece = s.piece;
            }
            if group::take(app, ui, resp, s.id) {
                return;
            }
        }
        if let (Some((i, part)), Some(track)) = (found, app.doc.project.captions.clone()) {
            let s = &all[i];
            let at = if part == Part::Side(Edge::End) { s.end } else { s.start };
            app.doc.pick(s);
            app.captions.reveal = Some((s.id, s.piece));
            let (id, piece, len) = (s.id, s.piece, s.end - s.start);
            app.captions.held = Some(Held { track, next: app.doc.project.next_id, list: all, id, piece, part, from: at, len });
        }
    }
    if resp.dragged()
        && let Some(h) = &app.captions.held
    {
        app.timeline.pulled = true;
        let p = &mut app.doc.project;
        let mut marks = vec![0.0, app.time, p.duration()];
        let own = |s: &Shown| s.id == h.id && s.piece == h.piece;
        marks.extend(h.list.iter().filter(|s| !own(s)).flat_map(|s| [s.start, s.end]));
        marks.extend(h.list.iter().flat_map(|s| s.said.iter().flatten().copied()));
        let free = ui.input(|i| i.modifiers.shift);
        let snap = |t: f64| nearest(marks.iter().copied(), t, (6.0 / ax.px) as f64).filter(|_| !free);
        let to = h.from + (resp.total_drag_delta().unwrap_or_default().x / ax.px) as f64;
        (p.captions, p.next_id) = (Some(h.track.clone()), h.next);
        let at = match h.part {
            Part::Body => {
                let t = stick(to, h.len, snap).unwrap_or(to);
                p.move_caption(h.id, h.piece, t);
                t
            }
            Part::Side(e) => {
                let t = snap(to).unwrap_or(to);
                p.trim_caption(h.id, h.piece, e, t);
                t
            }
        };
        app.doc.sel = Some(h.id);
        app.doc.pick_near(at);
        ui.ctx().set_cursor_icon(if h.part == Part::Body { CursorIcon::Grabbing } else { CursorIcon::ResizeHorizontal });
    }
    if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
        app.captions.held = None;
    }
}

/// Menu du clic droit sur un sous-titre, commun à la piste, à la liste et à l'image.
pub fn menu(app: &mut App, ui: &mut Ui) {
    if app.doc.crowd() {
        return group::menu(app, ui);
    }
    let link = group::link_act(app);
    ui.set_min_width(210.0);
    let Some(s) = app.doc.shown() else { return };
    let ctx = ui.ctx().clone();
    let own = app.doc.caption().is_some_and(|c| c.look.is_some());
    let mut item = |name: &str, f: &mut dyn FnMut(&mut App)| {
        if ui.button(name).clicked() {
            f(app);
            ui.close();
        }
    };
    item("Corriger le texte", &mut |a| a.edit_caption(&s, None));
    item("Réécouter", &mut |a| a.hear_caption(&s));
    item(&say("Couper à la tête de lecture (Ctrl+K)"), &mut |a| a.split());
    if let Some((name, f)) = link {
        item(&name, &mut |a| f(a));
    }
    item("Fusionner avec le suivant", &mut |a| a.join_captions());
    item("Copier", &mut |a| a.copy(&ctx));
    if own {
        item("Même style que les autres", &mut |a| a.doc.own_look(false));
    }
    item("Supprimer", &mut |a| a.doc.delete(0.0));
}

// ---------------------------------------------------------------- liste

pub fn tab(app: &mut App, ui: &mut Ui) {
    let all = list(app);
    // La barre garde sa largeur, quel que soit ce qu'elle montre.
    ui.expand_to_include_x(ui.max_rect().right());
    ui.set_max_width(ui.available_width() - 6.0);
    if app.listening.is_some() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        progress(app, ui, r);
    } else {
        ask(app, ui, all.is_empty());
    }
    if all.is_empty() {
        ui.add_space(6.0);
        if ui.add(Button::new("Écrire un sous-titre à la main").min_size(vec2(ui.available_width(), 32.0))).clicked() {
            app.add_caption(app.time);
        }
        return;
    }
    tools(app, ui, all.len());
    super::mend::button(app, ui);
    rows(app, ui, &all);
}

/// Le bouton qui lance l'écoute.
fn ask(app: &mut App, ui: &mut Ui, empty: bool) {
    let voices = app.speakers();
    if voices.is_empty() {
        let s = "Pose d'abord une vidéo où quelqu'un parle, ou l'enregistrement d'une voix. Le logiciel écoutera et écrira les sous-titres tout seul, en français ou en anglais, sans internet.";
        ui.add(Label::new(weak(s).size(12.0)).wrap());
        return;
    }
    let wide = vec2(ui.available_width(), 36.0);
    let (r, resp) = ui.allocate_exact_size(wide, Sense::click());
    let (back, ink) = match (empty, resp.hovered()) {
        (true, h) => (if h { Color32::from_rgb(0xE8, 0xFF, 0x3A) } else { LIME }, DARK),
        (_, h) => (if h { HOVER } else { CARD }, TEXT),
    };
    ui.painter().rect_filled(r, 8, back);
    let name = if empty { "Sous-titres automatiques" } else { "Refaire l'écoute…" };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, name, FontId::new(13.5, bold()), ink);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let speech: Vec<Speaker> = voices.iter().filter(|s| !s.music).cloned().collect();
    if empty && speech.len() == 1 {
        let tip = format!("Écoute « {} » et écrit ce qui est dit, en français ou en anglais", speech[0].name);
        if resp.on_hover_text(tip).clicked() {
            app.write_captions(speech);
        }
        return;
    }
    Popup::menu(&resp).show(|ui| {
        ui.set_width(wide.x - 14.0);
        let mut go = None;
        if speech.len() > 1 && ui.button("Toutes les voix").clicked() {
            go = Some(speech);
        }
        for s in voices {
            let more = if s.done { " — refaire" } else if s.music { " — musique ?" } else { "" };
            let b = ui.add(Button::new(format!("{}{more}", s.name)).truncate());
            let b = if s.done { b.on_hover_text(say("Tes corrections de cette voix seront remplacées. Ctrl+Z revient en arrière.")) } else { b };
            if b.clicked() {
                go = Some(vec![s]);
            }
        }
        if let Some(list) = go {
            app.write_captions(list);
            ui.close();
        }
    });
    if empty {
        ui.add(Label::new(weak("Le logiciel écoute la voix et écrit ce qu'elle dit, en français ou en anglais, sans internet.").size(12.0)).wrap());
    }
}

fn tools(app: &mut App, ui: &mut Ui, n: usize) {
    let on = app.doc.caption().is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().button_padding.x = 7.0;
        if icon_button(ui, Icon::Plus, "Ajouter un sous-titre à la tête de lecture").clicked() {
            app.add_caption(app.time);
        }
        let b = ui.add_enabled(on, Button::new("Couper"));
        if b.on_hover_text("Clique d'abord dans le texte, entre deux mots").clicked() {
            app.split_text();
        }
        let b = ui.add_enabled(on, Button::new("Fusionner"));
        if b.on_hover_text("Réunit ce sous-titre et celui d'après").clicked() {
            app.join_captions();
        }
        let b = ui.add_enabled_ui(on, |ui| icon_button(ui, Icon::Trash, "Supprimer ce sous-titre")).inner;
        if b.clicked() {
            app.doc.delete(0.0);
        }
        let open = app.captions.swap.is_some();
        if icon_toggle(ui, Icon::Swap, "Remplacer un mot dans tous les sous-titres", open).clicked() {
            app.captions.swap = if open { None } else { Some(Default::default()) };
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(weak(n.to_string())).on_hover_text("Nombre de sous-titres"));
    });
    if let Some((old, new)) = &mut app.captions.swap {
        let mut go = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let w = ((ui.available_width() - 86.0) / 2.0).max(40.0);
            ui.add(TextEdit::singleline(old).hint_text("Ce mot").desired_width(w));
            let e = ui.add(TextEdit::singleline(new).hint_text("Devient").desired_width(w));
            go = ui.add_enabled(!old.trim().is_empty(), Button::new("Tout")).on_hover_text("Remplacer partout").clicked()
                || e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !old.trim().is_empty();
        });
        if go {
            let (old, new) = (old.clone(), new.clone());
            match app.doc.project.replace_words(&old, &new) {
                0 => app.fail(format!("« {} » n'est dans aucun sous-titre", old.trim())),
                1 => app.say("Un remplacement"),
                n => app.say(format!("{n} remplacements")),
            }
        }
    }
}

fn rows(app: &mut App, ui: &mut Ui, all: &[Shown]) {
    let font = FontId::proportional(14.0);
    let w = ui.available_width() - 10.0;
    let wrap = (w - GUTTER - 10.0).max(40.0);
    let known = &mut app.captions.tall;
    if known.0 != wrap || known.1.len() > 20_000 {
        *known = (wrap, HashMap::new());
    }
    let tall: Vec<f32> = all
        .iter()
        .map(|s| {
            let measure = || ui.painter().layout(s.text.clone(), font.clone(), TEXT, wrap).size().y.max(18.0) + 14.0;
            *known.1.entry(s.text.clone()).or_insert_with(measure)
        })
        .collect();
    let now = all.iter().position(|s| app.time >= s.start && app.time < s.end);
    let key = |i: usize| (all[i].id, all[i].piece);
    // Pendant la lecture, la liste suit la voix.
    if app.reading() && now.map(key) != app.captions.passed && now.is_some() {
        app.captions.passed = now.map(key);
        app.captions.reveal = app.captions.reveal.or(now.map(key));
    }
    let reveal = app.captions.reveal.take();
    ScrollArea::vertical().id_salt("textes").auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        ui.set_width(w);
        ui.set_height(tall.iter().sum::<f32>() + 24.0);
        let top = ui.min_rect().min;
        let mut y = 0.0;
        for (i, s) in all.iter().enumerate() {
            let r = Rect::from_min_size(top + vec2(0.0, y), vec2(w, tall[i]));
            if reveal == Some((s.id, s.piece)) {
                ui.scroll_to_rect(r.expand2(vec2(0.0, 40.0)), None);
            }
            if y + tall[i] > view.top() - 60.0 && y < view.bottom() + 60.0 {
                row(app, ui, all, i, r, now == Some(i), &font);
            }
            y += tall[i];
        }
    });
}

fn row(app: &mut App, ui: &mut Ui, all: &[Shown], i: usize, r: Rect, now: bool, font: &FontId) {
    let s = &all[i];
    let on = chosen(app, s);
    let p = ui.painter().clone();
    let resp = ui.interact(r, ui.scope_id().with(("sous-titre", s.id, s.piece)), Sense::click());
    let line = r.shrink2(vec2(0.0, 1.0));
    if on {
        p.rect_filled(line, 6, Color32::from_rgb(0x2C, 0x2E, 0x22));
    } else if resp.hovered() {
        p.rect_filled(line, 6, CARD);
    }
    if now {
        p.rect_filled(Rect::from_min_size(line.min, vec2(3.0, line.height())), 1, LIME);
    }
    // L'instant ; sous la souris, il devient un bouton pour réécouter.
    let q = Rect::from_min_size(r.min, vec2(GUTTER - 2.0, r.height()));
    let ear = ui.interact(q, resp.id.with("réécouter"), Sense::click());
    let mid = pos2(q.left() + 24.0, r.top() + 16.0);
    if ear.hovered() || resp.hovered() && !on {
        icon(&p, Rect::from_center_size(mid, Vec2::splat(15.0)), Icon::Play, if ear.hovered() { LIME } else { WEAK });
    } else {
        p.text(mid, Align2::CENTER_CENTER, clock(s.start), FontId::proportional(11.0), if on { TEXT } else { WEAK });
    }
    ear.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Réécouter : {}", flat(&s.text))));
    let ear = ear.on_hover_text(format!("Réécouter, de {} à {}", clock(s.start), clock(s.end)));
    if ear.clicked() {
        app.doc.pick(s);
        app.hear_caption(s);
    }
    let at = Rect::from_min_max(pos2(r.left() + GUTTER, r.top() + 7.0), pos2(r.right() - 10.0, r.bottom() - 7.0));
    if on {
        write(app, ui, all, i, at, font);
    } else {
        let c = if now { Color32::WHITE } else { TEXT };
        let g = p.layout(s.text.clone(), font.clone(), c, at.width());
        p.galley(at.min, g, c);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Sous-titre : {}", flat(&s.text))));
        if resp.clicked() {
            app.edit_caption(s, resp.interact_pointer_pos());
            app.captions.reveal = None;
            app.show_caption(s);
        }
    }
    if resp.secondary_clicked() {
        app.doc.pick(s);
    }
    if chosen(app, s) {
        resp.context_menu(|ui| menu(app, ui));
    }
}

/// Le texte choisi, qu'on corrige sur place. Entrée passe au suivant, Maj+Entrée change de ligne.
fn write(app: &mut App, ui: &mut Ui, all: &[Shown], i: usize, at: Rect, font: &FontId) {
    let s = &all[i];
    let id = Id::unique(("texte du sous-titre", s.id));
    let ours = ui.memory(|m| m.has_focus(id));
    let next = ours && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter));
    let mut text = s.text.clone();
    let mut inner = ui.new_child(UiBuilder::new().max_rect(at));
    let out = TextEdit::multiline(&mut text)
        .id(id)
        .layouter(&mut crate::ui::spell::lay(Some(font.size), true))
        .font(font.clone())
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(at.width())
        .desired_rows(1)
        .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
        .hint_text("Écris ce qui est dit")
        .show(&mut inner);
    let st = &mut app.captions;
    if let Some(at) = st.focus.take() {
        out.response.request_focus();
        let place = at.map(|m| out.galley.cursor_from_pos(m - out.galley_pos));
        let place = place.unwrap_or(CCursor::new(text.chars().count()));
        let mut state = out.state;
        state.cursor.set_char_range(Some(CCursorRange::one(place)));
        state.store(ui.ctx(), id);
        st.typing = true;
        ui.ctx().request_repaint();
    } else if out.response.has_focus() {
        st.typing = true;
        st.cursor = out.cursor_range.map(|c| (s.id, c.primary.index.into()));
    }
    if text != s.text {
        app.doc.project.write_caption(s.id, s.piece, &text);
        app.doc.pick_near(s.start);
    }
    if next {
        match all.get(i + 1) {
            Some(n) => {
                app.edit_caption(n, None);
                app.hear_caption(n);
            }
            None => ui.memory_mut(|m| m.surrender_focus(id)),
        }
    }
}

// ---------------------------------------------------------------- style

/// Réglages du sous-titre choisi, ou de tous.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let (Some(old), Some(s)) = (app.doc.look().cloned(), app.doc.shown()) else {
        ui.label(weak("Ce sous-titre ne passe plus dans la vidéo : le moment où il est dit a été coupé."));
        if ui.button("Le supprimer").clicked() {
            app.doc.delete(0.0);
        }
        return;
    };
    let (w, h) = (app.doc.project.width, app.doc.project.height);
    let sw = app.doc.project.palette();
    let mut look = old.clone();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 28.0), Sense::hover());
        icon(ui.painter(), r.shrink2(vec2(1.0, 4.0)), Icon::Caption, CAPTION);
        ui.label(strong("Sous-titre", 14.0));
        ui.label(weak(format!("{} – {}", clock(s.start), clock(s.end))));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Trash, "Supprimer (Suppr)").clicked() {
                app.doc.delete(0.0);
            }
        });
    });
    if app.doc.caption().is_none() {
        return;
    }
    let mut own = app.doc.caption().is_some_and(|c| c.look.is_some());
    if segmented(ui, &mut own, &[(false, "Tous les sous-titres"), (true, "Seulement celui-ci")]) {
        app.doc.own_look(own);
        return;
    }
    section(ui, "Style", |ui| {
        let gap = 8.0;
        let size = vec2(((ui.available_width() - gap) / 2.0).floor(), 0.0);
        let size = vec2(size.x, (size.x * 0.5).round());
        for pair in Style::ALL.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &style in pair {
                    if card(app, ui, style, look.style == style, size) && look.style != style {
                        look = turn(&look, style, w, h);
                    }
                }
            });
        }
    });
    if look.style == Style::Stack {
        section(ui, "Mots forts", |ui| strong_words(app, ui, &s));
    }
    section(ui, "Écriture", |ui| {
        face(ui, &mut look.font, &mut look.weight);
        if num(ui, "Taille", &mut look.size, 2.0..=25.0, 100.0, " %") {
            look.size = look.size.within(*SIZES.start(), *SIZES.end());
        }
        color_row(ui, "Couleur", &mut look.color, &sw);
        match look.style {
            Style::Color => color_row(ui, "Mot dit", &mut look.accent, &sw),
            Style::Frame => color_row(ui, "Cadre", &mut look.accent, &sw),
            Style::Stack => color_row(ui, "Mot fort", &mut look.accent, &sw),
            _ => {}
        }
        switch(ui, "Majuscules", &mut look.caps);
        switch(ui, "Points et virgules", &mut look.signs);
    });
    section(ui, "Se détacher de l'image", |ui| {
        num(ui, "Ombre", &mut look.shadow, 0.0..=100.0, 100.0, " %");
        num(ui, "Contour", &mut look.outline, 0.0..=30.0, 100.0, " %");
        num(ui, "Bande", &mut look.band, 0.0..=100.0, 100.0, " %");
        (look.shadow, look.outline, look.band) = (look.shadow.clamp(0.0, 1.0), look.outline.clamp(0.0, 0.4), look.band.clamp(0.0, 1.0));
    });
    section(ui, "Place", |ui| {
        num(ui, "Hauteur", &mut look.y, 0.0..=100.0, 100.0, " %");
        num(ui, "Côté", &mut look.x, 0.0..=100.0, 100.0, " %");
        num(ui, "Largeur", &mut look.width, 20.0..=100.0, 100.0, " %");
        (look.x, look.y, look.width) = (look.x.clamp(0.0, 1.0), look.y.clamp(0.0, 1.0), look.width.clamp(0.2, 1.0));
        if look.style != Style::Single {
            choice(ui, "Lignes", &mut look.rows, &[(1, "Une"), (2, "Deux au plus"), (3, "Trois au plus")]);
        }
        if look.y != old.y {
            // Placé à la main : il reste où on l'a mis.
            look.dodge = false;
        }
        switch(ui, "Éviter les visages", &mut look.dodge);
        ui.label(weak("Tu peux aussi glisser le texte dans l'image."));
        let new = Look::new(look.style, w, h);
        if (look.x, look.y) != (new.x, new.y) && ui.button("Remettre à sa place").clicked() {
            (look.x, look.y, look.dodge) = (new.x, new.y, new.dodge);
        }
    });
    let mut all = false;
    if own {
        let b = Button::new("Donner ce style à tous").min_size(vec2(ui.available_width(), 30.0));
        all = ui.add(b).clicked();
    }
    if look != old {
        app.doc.set_look(look.clone());
    }
    if all {
        app.doc.project.restyle(look);
        app.doc.pick_near(s.start);
    }
    if app.doc.project.captions.as_ref().is_some_and(|t| t.arranged && t.items.iter().any(|c| c.of.is_some())) {
        ui.add_space(4.0);
        let b = Button::new("Redécouper selon le style").min_size(vec2(ui.available_width(), 30.0));
        let tip = "Tu as déplacé ou coupé des blocs : le logiciel n'y touche plus. Ce bouton refait tout le découpage. Tes corrections de texte restent.";
        if ui.add(b).on_hover_text(tip).clicked() {
            app.doc.recut_captions();
        }
    }
}

/// Les mots de ce sous-titre : un clic met en valeur ou rend ordinaire.
fn strong_words(app: &mut App, ui: &mut Ui, s: &Shown) {
    let on = s.strong_words();
    let mut flip = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for (i, w) in words(&s.text).into_iter().enumerate() {
            let lit = on.get(i) == Some(&true);
            let b = Button::new(RichText::new(w).color(if lit { Color32::BLACK } else { TEXT })).fill(if lit { LIME } else { CARD });
            let tip = if lit { "Le rendre ordinaire" } else { "Le mettre en valeur" };
            let b = ui.add(b).on_hover_text(tip);
            b.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, lit, w));
            if b.clicked() {
                flip = Some(i);
            }
        }
    });
    if let Some(i) = flip {
        app.doc.project.toggle_strong(s.id, s.piece, i);
    }
    if s.strong.is_none() {
        ui.label(weak("Le logiciel a choisi. Clique sur un mot pour changer."));
    } else if ui.button("Laisser le logiciel choisir").clicked() {
        app.doc.project.free_strong(s.id);
    }
}

/// Passe à un autre style. Une place choisie à la main est gardée.
fn turn(old: &Look, style: Style, w: u32, h: u32) -> Look {
    let (was, new) = (Look::new(old.style, w, h), Look::new(style, w, h));
    let moved = |v: f32, o: f32, n: f32| if (v - o).abs() > 1e-3 { v } else { n };
    Look { x: moved(old.x, was.x, new.x), y: moved(old.y, was.y, new.y), dodge: if old.dodge == was.dodge { new.dodge } else { old.dodge }, ..new }
}

/// Un style, montré tel qu'il sera.
fn card(app: &mut App, ui: &mut Ui, style: Style, on: bool, size: Vec2) -> bool {
    let (r, resp) = ui.allocate_exact_size(size + vec2(0.0, 18.0), Sense::click());
    let img = Rect::from_min_size(r.min, size);
    let p = ui.painter();
    p.rect_filled(img, 6, CARD);
    let px = (size.x * app.ppp).round() as u32;
    if let Some(t) = app.thumbs.get(&app.engine, &format!("sous-titre:{style:?}:{px}"), || (Arc::new(sample(style)), moment(style), px)) {
        p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    super::home::round_corners(p, img, 6.0, PANEL);
    let edge = if on { Some(LIME) } else { resp.hovered().then_some(WEAK) };
    if let Some(c) = edge {
        p.rect_stroke(img, 6, Stroke::new(2.0, c), StrokeKind::Outside);
    }
    let c = if on { TEXT } else { WEAK };
    p.text(pos2(r.center().x, r.bottom() - 7.0), Align2::CENTER_CENTER, style.label(), FontId::proportional(11.5), c);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, style.label()));
    resp.clicked()
}

/// Quand prendre l'exemple : les mots empilés se montrent tous dits.
fn moment(style: Style) -> f64 {
    if style == Style::Stack { 1.8 } else { 0.95 }
}

/// Petite image d'exemple : trois mots, dont le deuxième est en train d'être dit.
fn sample(style: Style) -> Project {
    let mut p = Project::empty("", 640, 320);
    let sky = Fill::linear(Color::hex(0x6F8FA8), Color::hex(0x2F4A3C), 90.0);
    p.scenes.push(Scene::new(1, "", 3.0, sky));
    let look = Look::new(style, 1920, 1080);
    let big = if style == Style::Single { 0.3 } else if style == Style::Stack { 0.24 } else if style.follows() { 0.2 } else { 0.14 };
    let mut t = Track::new(640, 320);
    t.look = Look { size: big, x: 0.5, y: 0.5, width: 0.94, rows: 2, ..look };
    p.captions = Some(t);
    let word = |(i, w): (usize, &str)| motion_core::listen::Heard { text: w.into(), from: i as f64 * 0.6, to: i as f64 * 0.6 + 0.6 };
    let said: Vec<_> = ["Chaque", "jour", "compte."].into_iter().enumerate().map(word).collect();
    let id = p.add_caption(0.0).expect("une place");
    let c = p.captions.as_mut().unwrap().get_mut(id).unwrap();
    (c.text, c.from, c.to) = ("Chaque jour compte.".into(), 0.0, 2.0);
    c.said = said.iter().map(|w| [w.from, w.to]).collect();
    p
}

/// Bouton des panneaux d'une vidéo ou d'un son.
pub fn button(app: &mut App, ui: &mut Ui, of: Source) {
    let busy = app.listening.as_ref().is_some_and(|l| l.now.of == of);
    let b = Button::new(if busy { "Écoute en cours…" } else { "Sous-titres automatiques" }).min_size(vec2(ui.available_width(), 30.0));
    if ui.add_enabled(!busy, b).on_hover_text("Écoute la voix et écrit ce qu'elle dit, en français ou en anglais").clicked() {
        app.caption_voice(of);
    }
    let b = ui.add_enabled(!busy, Button::new("Couper par le texte").min_size(vec2(ui.available_width(), 30.0)));
    if b.on_hover_text("Écrit tout ce qui est dit : efface une phrase, et elle quitte la vidéo").clicked() {
        app.open_words(of);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_taken_by_its_middle_or_its_edges() {
        let bars = [(3, Rangef::new(10.0, 60.0)), (4, Rangef::new(60.0, 100.0)), (5, Rangef::new(140.0, 148.0))];
        assert_eq!(grip(&bars, 30.0), Some((3, Part::Body)));
        assert_eq!(grip(&bars, 12.0), Some((3, Part::Side(Edge::Start))));
        // Entre deux blocs collés, chacun garde son bord.
        assert_eq!(grip(&bars, 58.0), Some((3, Part::Side(Edge::End))));
        assert_eq!(grip(&bars, 61.0), Some((4, Part::Side(Edge::Start))));
        assert_eq!(grip(&bars, 103.0), Some((4, Part::Side(Edge::End))));
        assert_eq!(grip(&bars, 120.0), None);
        // Un bloc minuscule se déplace ; ses bords se prennent à côté.
        assert_eq!(grip(&bars, 141.0), Some((5, Part::Body)));
        assert_eq!(grip(&bars, 150.0), Some((5, Part::Side(Edge::End))));
    }

    #[test]
    fn the_text_is_cut_where_the_cursor_is() {
        let s = "Déjà là, tôt";
        assert_eq!(word_at(s, 0), None);
        assert_eq!(word_at(s, 2), None);
        assert_eq!(word_at(s, 4), Some(1));
        assert_eq!(word_at(s, 5), Some(1));
        assert_eq!(word_at(s, 9), Some(2));
        assert_eq!(word_at(s, 12), None);
    }

    #[test]
    fn every_style_shows_itself_on_its_card() {
        use motion_core::render::{Options, render};
        let light = |s: Style| {
            let p = sample(s);
            let img = render(&p, moment(s), &Options::fit(&p, 160));
            img.pixels().iter().filter(|c| c.red() > 235 && c.green() > 200).count()
        };
        assert!(Style::ALL.iter().all(|s| light(*s) > 60), "{:?}", Style::ALL.map(light));
    }

    #[test]
    fn a_new_style_keeps_a_place_chosen_by_hand() {
        let old = Look { y: 0.1, ..Look::new(Style::Film, 1080, 1920) };
        let new = turn(&old, Style::Color, 1080, 1920);
        assert_eq!((new.y, new.x), (0.1, 0.5));
        assert_eq!(turn(&Look::new(Style::Film, 1080, 1920), Style::Color, 1080, 1920), Look::new(Style::Color, 1080, 1920));
    }
}
