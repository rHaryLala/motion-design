//! Un culte entier : Hetsika y sépare les chants, ceux qui parlent et la prédication, et on choisit la partie à monter.

use super::film;
use super::shorts::{self, Long, clock};
use crate::app::{App, Dialog, FileMsg, is_video, read_media};
use crate::doc::Media;
use crate::theme::*;
use crate::words::span;
use eframe::egui::*;
use motion_core::service::{Section, Skim, Sort, names, sections};
use motion_core::video::MAX_MINUTES;
use motion_core::{Audio, Video, Within};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Au-delà, un enregistrement contient sans doute autre chose que la prédication.
pub const LONG: f64 = 1200.0;
/// La plus longue partie qu'on puisse monter.
pub const MOST: f64 = MAX_MINUTES * 60.0;
/// La plus courte, et la durée de ce qu'on fait entendre.
const LEAST: f64 = 10.0;

/// Un long enregistrement, pas encore écouté.
pub struct Whole {
    path: PathBuf,
    name: String,
    film: Option<Arc<Video>>,
}

/// Ce qu'on fera de la partie choisie.
#[derive(Clone, Copy, PartialEq)]
pub enum Goal {
    /// Un projet neuf.
    New,
    /// La poser dans celui-ci, comme n'importe quelle vidéo.
    Add(Option<u64>, Option<motion_core::Vec2>),
}

pub enum Msg {
    Open(Whole, Goal),
    Sorted(u64, Result<(Arc<Skim>, Vec<Section>), String>),
    /// Ce qu'on a compris d'une partie.
    Named(u64, usize, &'static str),
    /// La partie choisie, et s'il faut y chercher des shorts.
    Ready(u64, bool, Result<Long, String>),
}

struct Part {
    of: Section,
    name: &'static str,
}

pub struct State {
    /// Pour reconnaître ses propres nouvelles.
    key: u64,
    whole: Whole,
    goal: Goal,
    /// Part déjà écoutée, en millièmes, et de quoi arrêter.
    told: Arc<(AtomicU32, AtomicBool)>,
    skim: Option<Arc<Skim>>,
    parts: Vec<Part>,
    wrong: Option<String>,
    sorted: bool,
    long: f64,
    from: f64,
    to: f64,
    /// Le bord qu'on tire.
    grip: Option<bool>,
    /// Les dernières images montrées au début et à la fin.
    seen: [Option<TextureHandle>; 2],
    /// Le bord qu'on fait entendre, et jusqu'à quand.
    playing: Option<(bool, Instant)>,
    /// Images à attendre avant d'amener dans la liste la partie choisie : la première ne connaît pas encore sa place.
    reveal: u8,
    /// La partie choisie se prépare.
    busy: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        self.told.1.store(true, Ordering::Relaxed);
    }
}

impl State {
    fn choose(&mut self, p: Section) {
        (self.from, self.to) = (p.from, p.to.min(p.from + MOST));
        self.reveal = 3;
    }

    /// Déplace un bord sans dépasser l'autre, ni la plus longue durée permise.
    fn push(&mut self, end: bool, t: f64) {
        if end {
            self.to = t.within(self.from + LEAST, (self.from + MOST).min(self.long));
        } else {
            self.from = t.within((self.to - MOST).max(0.0), self.to - LEAST);
        }
    }

    fn sermon(&self) -> bool {
        self.parts.iter().any(|p| p.of.sort == Sort::Sermon)
    }
}

/// Ce fichier, s'il dure plus que `least`.
pub fn whole(p: &Path, least: f64) -> Option<Whole> {
    let film = if is_video(p) { Some(Video::whole(p).ok()?) } else { None };
    let long = film.as_ref().map(|v| v.duration).or_else(|| Audio::length(p))?;
    let name = p.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    (long > least).then(|| Whole { path: p.to_path_buf(), name, film: film.map(Arc::new) })
}

/// Une photo ou une vidéo à ajouter. D'une très longue vidéo, on choisira d'abord une partie.
pub(crate) fn media(p: &Path, on: Option<u64>, at: Option<motion_core::Vec2>) -> FileMsg {
    match whole(p, MOST).filter(|w| w.film.is_some()) {
        Some(w) => FileMsg::Service(Msg::Open(w, Goal::Add(on, at))),
        None => FileMsg::Media(read_media(p), on, at),
    }
}

/// Une erreur imprévue pendant le travail devient un message.
fn safely<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("L'écoute s'est arrêtée toute seule. Réessaie.".into()))
}

fn open(app: &mut App, whole: Whole, goal: Goal) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if app.dialog != Dialog::None {
        return app.fail("Ferme d'abord cette fenêtre, puis rouvre ton enregistrement.");
    }
    app.outside();
    app.play = None;
    let (key, told) = (NEXT.fetch_add(1, Ordering::Relaxed), Arc::new((AtomicU32::new(0), AtomicBool::new(false))));
    let (film, path, own) = (whole.film.clone(), whole.path.clone(), told.clone());
    app.in_background(move |tx| {
        let on = || !own.1.load(Ordering::Relaxed);
        let mut heard = |x: f32| {
            own.0.store((x * 1000.0) as u32, Ordering::Relaxed);
            on()
        };
        let r = safely(|| {
            let s = match &film {
                Some(v) => v.skim(&mut heard)?,
                None => Skim::open(&path, &mut heard)?,
            };
            let all = sections(&s);
            Ok((Arc::new(s), all))
        });
        let next = r.as_ref().ok().cloned();
        _ = tx.send(FileMsg::Service(Msg::Sorted(key, r)));
        // Les noms viennent ensuite, un par un : on peut déjà choisir.
        if let Some((s, all)) = next.filter(|_| on()) {
            _ = safely(|| names(&s, &all, &mut |i, n| tx.send(FileMsg::Service(Msg::Named(key, i, n))).is_ok() && on()));
        }
    });
    let long = whole.film.as_ref().map_or(0.0, |v| v.duration);
    app.service = Some(State {
        key,
        whole,
        goal: if app.open { goal } else { Goal::New },
        told,
        skim: None,
        parts: vec![],
        wrong: None,
        sorted: false,
        long,
        from: 0.0,
        to: long.min(MOST),
        grip: None,
        seen: [None, None],
        playing: None,
        reveal: 3,
        busy: false,
    });
    app.dialog = Dialog::Service;
}

fn close(app: &mut App) {
    if app.service.take().is_some_and(|s| s.playing.is_some()) {
        app.player.hush();
    }
    app.dialog = Dialog::None;
}

pub fn hear(app: &mut App, m: Msg) {
    let mine = |app: &App, key: u64| app.service.as_ref().is_some_and(|s| s.key == key);
    match m {
        Msg::Open(w, goal) => open(app, w, goal),
        Msg::Sorted(key, r) if mine(app, key) => {
            let Some(s) = &mut app.service else { return };
            s.sorted = true;
            match r {
                Ok((skim, all)) => {
                    s.long = skim.duration();
                    s.skim = Some(skim);
                    let talk = all.iter().filter(|p| p.sort == Sort::Talk).max_by(|a, b| a.secs().total_cmp(&b.secs()));
                    let best = all.iter().find(|p| p.sort == Sort::Sermon).or(talk).or(all.first());
                    if let Some(b) = best.copied() {
                        s.choose(b);
                    }
                    s.parts = all.into_iter().map(|of| Part { of, name: of.sort.label() }).collect();
                }
                Err(e) => s.wrong = Some(e),
            }
        }
        Msg::Named(key, i, name) if mine(app, key) => {
            if let Some(p) = app.service.as_mut().and_then(|s| s.parts.get_mut(i)) {
                p.name = name;
            }
        }
        Msg::Ready(key, hunt, r) if mine(app, key) => match r {
            Ok(l) => {
                let Some(s) = &app.service else { return };
                let (name, goal) = (s.whole.name.clone(), s.goal);
                close(app);
                match (goal, l) {
                    (Goal::Add(on, at), Long::Film(v)) if app.open => app.add(Media::Video(v), on, at),
                    (_, l) if hunt => shorts::begin(app, name, l),
                    (_, l) => _ = shorts::lay(app, name, l),
                }
            }
            Err(e) => {
                let Some(s) = &mut app.service else { return };
                (s.busy, s.wrong) = (false, Some(e));
            }
        },
        _ => {}
    }
}

/// Prépare la partie choisie. `hunt` : y chercher des shorts ensuite.
fn take(app: &mut App, hunt: bool) {
    let Some(s) = app.service.as_mut().filter(|s| !s.busy) else { return };
    (s.busy, s.wrong) = (true, None);
    let (key, path, name, film, a, b) = (s.key, s.whole.path.clone(), s.whole.name.clone(), s.whole.film.is_some(), s.from, s.to);
    app.in_background(move |tx| {
        let r = safely(|| {
            if !film {
                return Audio::of_part(&path, [a, b], &name).map(|a| Long::Voice(Arc::new(a)));
            }
            let v = Video::part(&path, a, b)?;
            // Son son est lu dès maintenant : la suite ne l'attend pas.
            _ = v.sound();
            Ok(Long::Film(Arc::new(v)))
        });
        _ = tx.send(FileMsg::Service(Msg::Ready(key, hunt, r)));
    });
}

/// « 34 s », « 37 min 17 ».
fn lasting(t: f64) -> String {
    let t = t.round().max(1.0);
    if t < 60.0 { format!("{t:.0} s") } else { span(t) }
}

fn color(s: Sort) -> Color32 {
    match s {
        Sort::Sermon => LIME,
        Sort::Talk => CAMERA_LIGHT,
        Sort::Song => SOUND,
        Sort::Hush => Color32::from_rgb(0x55, 0x55, 0x60),
    }
}

/// Fait entendre le début ou la fin de la partie choisie, ou l'arrête.
fn play(app: &mut App, s: &mut State, end: bool) {
    let was = s.playing.take();
    app.player.hush();
    let Some(skim) = s.skim.as_ref().filter(|_| was.is_none_or(|w| w.0 != end)) else { return };
    let from = if end { (s.to - LEAST).max(s.from) } else { s.from };
    let a = skim.sample(from, (from + LEAST).min(s.to));
    s.playing = Some((end, Instant::now() + Duration::from_secs_f64(a.duration() + 0.2)));
    app.player.listen(Arc::new(a));
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.service.take() else {
        app.dialog = Dialog::None;
        return;
    };
    if let Some((_, until)) = s.playing {
        if Instant::now() > until {
            s.playing = None;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let (mut done, mut go) = (false, None);
    let tall = (ctx.content_rect().height() - 90.0).max(260.0);
    Modal::new(Id::unique("culte")).frame(modal()).show(ctx, |ui| {
        ui.set_width(760.0);
        ui.horizontal(|ui| {
            ui.label(strong("Quelle partie veux-tu ?", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| done |= icon_button(ui, Icon::Close, "Fermer (Échap)").clicked());
        });
        let what = if s.long > 0.0 { format!("{}  ·  {}", s.whole.name, lasting(s.long)) } else { s.whole.name.clone() };
        ui.add(Label::new(weak(what)).truncate());
        ui.add_space(8.0);
        if !s.sorted {
            let x = s.told.0.load(Ordering::Relaxed) as f32 / 1000.0;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            ui.painter().rect_filled(r, 8, CARD);
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * x, r.height())), 8, LIME.gamma_multiply(0.3));
            let t = if x > 0.0 { format!("J'écoute tout l'enregistrement… {:.0} %", x * 100.0) } else { "J'écoute tout l'enregistrement…".into() };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.0), TEXT);
            ui.add_space(6.0);
            ui.add(Label::new(weak("Hetsika sépare les chants, ceux qui parlent et la prédication. Cela prend quelques secondes.")).wrap());
            ctx.request_repaint_after(Duration::from_millis(80));
            return;
        }
        ScrollArea::vertical().max_height(tall - 150.0).show(ui, |ui| sorted(app, ui, &mut s));
        ui.add_space(10.0);
        foot(ui, &s, &mut go, &mut done);
    });
    let out = ctx.input(|i| i.key_pressed(Key::Escape));
    app.service = Some(s);
    if done || out {
        close(app);
    } else if let Some(hunt) = go {
        app.player.hush();
        app.service.iter_mut().for_each(|s| s.playing = None);
        take(app, hunt);
    }
}

fn sorted(app: &mut App, ui: &mut Ui, s: &mut State) {
    let text = match (s.sermon(), s.parts.is_empty()) {
        (true, _) => "La prédication est déjà choisie : vérifie son début et sa fin. Tire les bords de la bande pour les déplacer, ou clique sur une autre partie.",
        (_, false) => "Je n'ai pas reconnu de prédication. Clique sur la partie que tu veux, ou tire les bords de la bande.",
        _ => "Tire les bords de la bande pour choisir une partie.",
    };
    ui.add(Label::new(weak(text)).wrap());
    if let Some(e) = &s.wrong {
        ui.add(Label::new(RichText::new(e).color(REC)).wrap());
    }
    if s.long < LEAST {
        return;
    }
    ui.add_space(6.0);
    strip(ui, s);
    ui.add_space(10.0);
    ui.horizontal_top(|ui| {
        if !s.parts.is_empty() {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                list(ui, s);
            });
            ui.add_space(8.0);
        }
        edge(app, ui, s, false);
        ui.add_space(4.0);
        edge(app, ui, s, true);
    });
}

/// Tout l'enregistrement, ses parties en couleur, et les deux bords de celle qu'on garde.
fn strip(ui: &mut Ui, s: &mut State) {
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
    let r = Rect::from_min_max(all.min + vec2(8.0, 0.0), pos2(all.right() - 8.0, all.top() + 46.0));
    let long = s.long;
    let x = |t: f64| r.left() + (t / long) as f32 * r.width();
    let t = |x: f32| ((x - r.left()) / r.width()).clamp(0.0, 1.0) as f64 * long;
    let resp = ui.interact(r.expand2(vec2(8.0, 0.0)), ui.scope_id().with("bande du culte"), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(r, 6, CARD);
    for part in &s.parts {
        let q = Rect::from_min_max(pos2(x(part.of.from), r.top()), pos2((x(part.of.to) - 1.0).max(x(part.of.from) + 1.0), r.bottom()));
        p.rect_filled(q, 3, color(part.of.sort).gamma_multiply(0.75));
        let g = p.layout_no_wrap(part.name.into(), FontId::new(11.5, bold()), DARK);
        if g.size().x + 8.0 < q.width() {
            p.galley(q.center() - g.size() / 2.0, g, DARK);
        }
    }
    // Ce qu'on laisse s'assombrit.
    for (a, b) in [(r.left(), x(s.from)), (x(s.to), r.right())] {
        p.rect_filled(Rect::from_min_max(pos2(a, r.top()), pos2(b.max(a), r.bottom())), 0, Color32::from_black_alpha(130));
    }
    let keep = Rect::from_min_max(pos2(x(s.from), r.top()), pos2(x(s.to), r.bottom()));
    p.rect_stroke(keep, 4, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
    for c in [keep.left(), keep.right()] {
        p.rect_filled(Rect::from_center_size(pos2(c, r.center().y), vec2(8.0, 26.0)), 3, Color32::WHITE);
    }
    // Un repère tous les quarts d'heure, ou plus espacés s'ils se touchaient.
    let step = [60.0, 300.0, 600.0, 900.0, 1800.0, 3600.0].into_iter().find(|s| *s / long * r.width() as f64 > 64.0).unwrap_or(7200.0);
    let mut at = 0.0;
    while at < long {
        let a = if at == 0.0 { Align2::LEFT_TOP } else { Align2::CENTER_TOP };
        if x(at) < r.right() - 20.0 {
            p.text(pos2(x(at), r.bottom() + 5.0), a, clock(at), FontId::proportional(11.0), WEAK);
        }
        at += step;
    }
    let near = |p: Pos2| {
        let d = [(p.x - keep.left()).abs(), (p.x - keep.right()).abs()];
        (d[0].min(d[1]) < 10.0).then_some(if (d[0] - d[1]).abs() < 0.5 { p.x > keep.center().x } else { d[1] < d[0] })
    };
    if let Some(p) = resp.hover_pos()
        && (near(p).is_some() || s.grip.is_some())
    {
        ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if resp.drag_started() {
        s.grip = ui.ctx().input(|i| i.pointer.press_origin()).and_then(near);
    }
    match (s.grip, resp.interact_pointer_pos()) {
        (Some(end), Some(p)) if resp.dragged() => s.push(end, t(p.x)),
        _ if resp.drag_stopped() => s.grip = None,
        (None, Some(p)) if resp.clicked() && near(p).is_none() => {
            let at = t(p.x);
            if let Some(c) = s.parts.iter().map(|p| p.of).find(|o| at >= o.from && at < o.to) {
                s.choose(c);
            }
        }
        _ => {}
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Parties de l'enregistrement"));
}

fn list(ui: &mut Ui, s: &mut State) {
    let mut pick = None;
    ScrollArea::vertical().id_salt("parties").max_height(214.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for p in &s.parts {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 26.0), Sense::click());
            let on = (p.of.from - s.from).abs() < 0.5 && (p.of.to.min(p.of.from + MOST) - s.to).abs() < 0.5;
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 6, if on { HOVER } else { CARD });
            }
            let y = r.center().y;
            ui.painter().circle_filled(pos2(r.left() + 12.0, y), 5.0, color(p.of.sort));
            let f = FontId::new(13.0, if p.of.sort == Sort::Sermon { bold() } else { FontFamily::Proportional });
            ui.painter().text(pos2(r.left() + 26.0, y), Align2::LEFT_CENTER, p.name, f, TEXT);
            let when = format!("{}   {}", clock(p.of.from), lasting(p.of.secs()));
            ui.painter().text(pos2(r.right() - 8.0, y), Align2::RIGHT_CENTER, when, FontId::proportional(12.0), WEAK);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} à {}", p.name, clock(p.of.from))));
            if on && s.reveal == 1 {
                resp.scroll_to_me(Some(Align::Center));
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                pick = Some(p.of);
            }
        }
    });
    if s.reveal > 0 {
        s.reveal -= 1;
        ui.ctx().request_repaint();
    }
    if let Some(p) = pick {
        s.choose(p);
        s.reveal = 0;
    }
}

/// Le début ou la fin : son image, son instant, et de quoi le déplacer et l'entendre.
fn edge(app: &mut App, ui: &mut Ui, s: &mut State, end: bool) {
    ui.vertical(|ui| {
        let wide = 205.0;
        ui.set_width(wide);
        let t = if end { s.to } else { s.from };
        ui.horizontal(|ui| {
            ui.label(strong(if end { "Fin" } else { "Début" }, 13.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(clock(t)).size(13.5)));
        });
        if let Some(v) = &s.whole.film {
            let (r, _) = ui.allocate_exact_size(vec2(wide, 115.0), Sense::hover());
            ui.painter().rect_filled(r, 6, Color32::BLACK);
            // Pendant qu'on tire, l'image suit de loin en loin.
            let at = if end { (t - 0.5).max(0.0) } else { t };
            let at = if s.grip.is_some() { (at / 5.0).round() * 5.0 } else { at };
            let v = v.clone();
            match film::frame(app, &v, at.within(0.0, (v.duration - 0.1).max(0.0)), 115.0) {
                Some(tex) => s.seen[end as usize] = Some(tex),
                None => ui.ctx().request_repaint_after(Duration::from_millis(60)),
            }
            if let Some(tex) = &s.seen[end as usize] {
                let size = tex.resolution_vec2();
                let q = Rect::from_center_size(r.center(), size * (r.width() / size.x).min(r.height() / size.y));
                ui.painter().image(tex.id(), q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        ui.horizontal(|ui| {
            (ui.spacing_mut().item_spacing.x, ui.spacing_mut().button_padding.x) = (4.0, 5.0);
            for (d, name) in [(-10.0, "−10 s"), (-1.0, "−1 s"), (1.0, "+1 s"), (10.0, "+10 s")] {
                if ui.add(Button::new(name).min_size(vec2(47.0, 26.0))).clicked() {
                    s.push(end, t + d);
                }
            }
        });
        let on = s.playing.is_some_and(|p| p.0 == end);
        let name = match (on, end) {
            (true, _) => "Arrêter",
            (_, true) => "Écouter la fin",
            _ => "Écouter le début",
        };
        if ui.add_enabled(s.skim.is_some(), Button::new(name).min_size(vec2(wide - 1.0, 26.0))).clicked() {
            play(app, s, end);
        }
    });
}

fn foot(ui: &mut Ui, s: &State, go: &mut Option<bool>, done: &mut bool) {
    ui.horizontal(|ui| {
        let able = !s.busy && s.to - s.from >= LEAST;
        if let Goal::New = s.goal {
            if ui.add_enabled_ui(able, |ui| primary(ui, "Chercher les shorts", 36.0)).inner.clicked() {
                *go = Some(true);
            }
            if ui.add_enabled(able, Button::new("Monter cette partie").min_size(vec2(0.0, 36.0))).clicked() {
                *go = Some(false);
            }
        } else if ui.add_enabled_ui(able, |ui| primary(ui, "Ajouter cette partie", 36.0)).inner.clicked() {
            *go = Some(false);
        }
        *done |= ui.add(Button::new("Fermer").min_size(vec2(0.0, 36.0))).clicked();
        if s.busy {
            ui.spinner();
            ui.label(weak("Je prépare cette partie…"));
        } else {
            let most = if s.to - s.from > MOST - 1.0 { ", la plus longue durée possible" } else { "" };
            ui.label(weak(format!("Partie choisie : {}{most}", lasting(s.to - s.from))));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;

    fn wait(m: &mut Monkey, done: impl Fn(&App) -> bool) {
        let from = Instant::now();
        while !done(&m.app) {
            assert!(from.elapsed() < Duration::from_secs(400), "trop long");
            m.show(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Un culte de dix minutes : un chant tenu, quelqu'un qui parle longtemps, un chant.
    fn service() -> PathBuf {
        let at = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/voix/francais.ogg");
        let skim = Skim::open(at.as_ref(), &mut |_| true).unwrap();
        let (voice, rate) = (skim.sample(1.0, 5.0), 48_000);
        let mut said = vec![[0.0f32; 2]; (voice.duration() * rate as f64) as usize];
        motion_core::audio::Mix::solo(Arc::new(voice)).read(0, &mut said);
        let said: Vec<[i16; 2]> = motion_core::audio::to_i16(&said).collect();
        let sing = (0..rate * 90).map(|i| {
            let t = i as f64 / rate as f64;
            [([220.0, 275.0, 330.0].iter().map(|f| (t * f * std::f64::consts::TAU).sin()).sum::<f64>() * 2500.0) as i16; 2]
        });
        let all: Vec<[i16; 2]> = sing.clone().chain(said.iter().copied().cycle().take(rate * 420)).chain(sing).collect();
        let to = std::env::temp_dir().join(format!("hetsika-essai-culte-{}-{:?}.wav", std::process::id(), std::thread::current().id()));
        std::fs::write(&to, motion_core::audio::wav(&all, rate as u32)).unwrap();
        to
    }

    #[test]
    fn the_sermon_of_a_whole_service_is_ready_to_edit() {
        let mut m = Monkey::new(21);
        let f = service();
        assert!(whole(&f, LONG).is_none());
        hear(&mut m.app, Msg::Open(whole(&f, 60.0).unwrap(), Goal::New));
        assert!(m.app.dialog == Dialog::Service);
        wait(&mut m, |a| a.service.as_ref().unwrap().sorted);
        let s = m.app.service.as_ref().unwrap();
        assert!(s.sermon() && (s.from - 90.0).abs() < 5.0 && (s.to - 510.0).abs() < 5.0, "{} {}", s.from, s.to);

        // Les bords se déplacent sans se croiser, et on écoute sans rien casser.
        let s = m.app.service.as_mut().unwrap();
        s.push(false, 9999.0);
        assert!((s.to - s.from - LEAST).abs() < 1e-6);
        s.push(false, 100.0);
        s.push(true, 130.0);
        let mut s = m.app.service.take().unwrap();
        play(&mut m.app, &mut s, true);
        assert!(s.playing.is_some_and(|p| p.0));
        play(&mut m.app, &mut s, true);
        assert!(s.playing.is_none());
        m.app.service = Some(s);

        take(&mut m.app, false);
        wait(&mut m, |a| a.service.is_none());
        let p = &m.app.doc.project;
        assert!(m.app.dialog == Dialog::None && p.sounds.len() == 1 && (p.duration() - 30.0).abs() < 0.1, "{}", p.duration());
        _ = std::fs::remove_file(&f);
    }

    #[test]
    fn a_part_of_a_film_joins_the_open_project() {
        let mut m = Monkey::new(22);
        m.app.start(motion_core::Project::fresh(motion_core::Aspect::Wide), None);
        let f = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/images-b.mp4"));
        assert!(matches!(media(f, None, None), FileMsg::Media(Ok(_), ..)));
        hear(&mut m.app, Msg::Open(whole(f, 1.0).unwrap(), Goal::Add(None, None)));
        wait(&mut m, |a| a.service.as_ref().unwrap().sorted);
        let s = m.app.service.as_mut().unwrap();
        (s.from, s.to) = (0.5, 1.5);
        take(&mut m.app, false);
        wait(&mut m, |a| a.service.is_none());
        let v = m.app.doc.project.videos.values().next().unwrap();
        assert!(v.from == Some(0.5) && (v.duration - 1.0).abs() < 1e-6);
    }

    #[test]
    fn leaving_stops_the_listening() {
        let mut m = Monkey::new(23);
        let f = service();
        hear(&mut m.app, Msg::Open(whole(&f, 60.0).unwrap(), Goal::New));
        let told = m.app.service.as_ref().unwrap().told.clone();
        m.show(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], Modifiers::NONE);
        m.show(vec![], Modifiers::NONE);
        assert!(m.app.service.is_none() && m.app.dialog == Dialog::None && told.1.load(Ordering::Relaxed));
        (0..20).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.service.is_none());
        _ = std::fs::remove_file(&f);
    }
}
