//! La vidéo sous la fenêtre de retouche : ses images, la lecture, et quand agit chaque coup de pinceau.

use motion_core::Within;
use super::film;
use super::retouch::{SIDE, State};
use crate::app::App;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Touch, Wipe};
use motion_core::cut::{Cut, CutMode, Mask, Paint, When};
use motion_core::tiny_skia::Pixmap;
use motion_core::video::{For, Reach, Video};
use motion_core::want::wanted;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Plus grand côté des images pendant la lecture.
const QUICK: u32 = 900;
/// Place à gauche et à droite de la bande.
const LEFT: f32 = 54.0;
const RIGHT: f32 = 92.0;
const FILM: f32 = 46.0;
const ROW: f32 = 18.0;
const ROWS: f32 = 5.0;
/// Hauteur de tout ce qui est sous l'image.
pub const HEIGHT: f32 = FILM + ROW * ROWS + 14.0;

pub struct Reel {
    pub video: Arc<Video>,
    /// Instants du fichier où l'on peut peindre.
    pub times: Vec<f64>,
    /// Celui qu'on regarde, et celui de l'image affichée : elle arrive un peu après.
    pub now: usize,
    pub shown: usize,
    /// Départ de la lecture : heure de l'horloge, instant du fichier.
    play: Option<(f64, f64)>,
    /// La tête de lecture est tenue.
    held: bool,
    ask: Sender<Ask>,
    ready: Receiver<Ready>,
    late: Option<Ready>,
    /// Vrai quand rien ne manque à l'image affichée : ni masque, ni trait.
    whole: bool,
    asked: f64,
    /// Trait choisi d'un clic, ou survolé : sa place se montre sur l'image.
    chosen: Option<usize>,
    hover: Option<usize>,
    glow: Option<((usize, usize, u64), TextureHandle)>,
    /// Le pinceau efface de l'image : ses traits agissent d'un bout à l'autre, et suivent autrement.
    erasing: bool,
    /// Dossier des résultats.
    dir: PathBuf,
    /// Un appui sur Espace sans rien déplacer lance la lecture.
    space: Option<bool>,
}

/// Une image demandée au fil qui les prépare.
struct Ask {
    k: usize,
    t: f64,
    touches: Vec<Touch>,
    /// Ce qu'il faut avoir effacé.
    wipe: Option<Wipe>,
    rev: u64,
    play: bool,
}

/// Une image prête à être montrée et peinte.
pub struct Ready {
    pub k: usize,
    pub photo: Pixmap,
    pub bare: Pixmap,
    pub paint: Paint,
    /// État des traits au moment de la demande.
    pub rev: u64,
    pub whole: bool,
    /// Ce que couvrent les taches à effacer, une fois suivies.
    pub veil: Option<[Mask; 2]>,
}

/// Prépare les images hors de l'interface. Seule la dernière demande compte.
fn serve(video: Arc<Video>, cut: Option<Cut>, asks: Receiver<Ask>, ready: Sender<Ready>, ctx: Context) {
    let mut next: Option<Ask> = None;
    while let Some(mut a) = next.take().or_else(|| asks.recv().ok()) {
        while let Ok(b) = asks.try_recv() {
            a = b;
        }
        // D'abord la copie légère, puis l'original si l'on s'arrête là.
        for fine in [false, true] {
            if fine {
                next = asks.try_recv().ok();
                if a.play || next.is_some() {
                    break;
                }
            }
            let side = if a.play { QUICK } else { SIDE };
            let Some(r) = make(&video, cut.as_ref(), &a, side, fine) else { continue };
            if ready.send(r).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }
}

/// Une image telle qu'il faut la montrer : découpée, ou sans ce qu'on en efface.
fn make(video: &Video, cut: Option<&Cut>, a: &Ask, side: u32, fine: bool) -> Option<Ready> {
    let Some(cut) = cut else {
        let (photo, bare, veil, whole) = video.bench_wiped(a.t, side, fine, a.wipe.as_ref())?;
        let whole = whole || a.wipe.is_none();
        return Some(Ready { k: a.k, photo, bare, paint: Paint::new(1, 1), rev: a.rev, whole, veil });
    };
    let (photo, bare, whole) = video.bench(a.t, side, fine, cut)?;
    _ = wanted();
    let mut paint = Paint::new(photo.width() as usize, photo.height() as usize);
    let whole = video.lay(&mut paint, &a.touches, a.t) && whole;
    Some(Ready { k: a.k, photo, bare, paint, rev: a.rev, whole, veil: None })
}

impl Reel {
    /// `cut` : la découpe à retoucher. Rien pour effacer de l'image.
    /// `passage` : partie de la vidéo montrée par le calque. `t` : instant qu'on regardait.
    pub fn new(video: &Arc<Video>, cut: Option<&Cut>, passage: (f64, f64), t: f64, dir: &Path, ctx: &Context) -> Option<(Reel, Ready)> {
        let all = video.instants();
        let first = all.partition_point(|x| *x <= passage.0 + 1e-3).max(1) - 1;
        let times: Vec<f64> = all.into_iter().skip(first).take_while(|x| *x <= passage.1.max(passage.0) + 1e-3).collect();
        let now = times.partition_point(|x| *x <= t + 1e-3).max(1) - 1;
        let at = *times.get(now)?;
        // Tout le passage est préparé d'avance : un nouveau trait suit alors aussitôt.
        if cut.is_some() {
            video.find_trail(For::Preview, &[(times[0], *times.last()?)], Some(at), Some(dir));
        }
        if cut.is_some_and(|c| c.mode == CutMode::Auto) {
            let ranks = times.iter().flat_map(|t| video.ranks((*t).into())).collect();
            video.find_people(For::Preview, ranks, video.ranks(at.into()).next(), Some(dir));
        }
        let first = Ask { k: now, t: at, touches: cut.map_or_else(Vec::new, |c| c.touches.clone()), wipe: None, rev: 0, play: false };
        let first = make(video, cut, &first, QUICK, false)?;
        let (ask, asks) = channel();
        let (give, ready) = channel();
        let (v, c, x) = (video.clone(), cut.map(|c| Cut { touches: Vec::new(), ..c.clone() }), ctx.clone());
        std::thread::spawn(move || serve(v, c, asks, give, x));
        let reel = Reel {
            video: video.clone(),
            times,
            now,
            shown: now,
            play: None,
            held: false,
            ask,
            ready,
            late: None,
            whole: first.whole,
            asked: f64::MIN,
            chosen: None,
            hover: None,
            glow: None,
            erasing: cut.is_none(),
            dir: dir.into(),
            space: None,
        };
        Some((reel, first))
    }

    pub fn time(&self) -> f64 {
        self.times[self.shown]
    }

    fn last(&self) -> usize {
        self.times.len() - 1
    }

    /// Durée d'une image.
    fn step(&self) -> f64 {
        if self.last() == 0 { 1.0 / 30.0 } else { (self.times[self.last()] - self.times[0]) / self.last() as f64 }
    }

    fn spot(&self, t: f64) -> usize {
        self.times.partition_point(|x| *x <= t + 1e-6).max(1) - 1
    }

    /// Vrai si ce trait a été peint sur l'image affichée.
    pub fn painted_here(&self, t: &Touch) -> bool {
        t.when.is_none_or(|w| self.spot(w.at + 1e-3) == self.shown)
    }

    /// Fait effacer tout le passage, en commençant par l'image qu'on regarde.
    pub fn erase(&self, w: &Wipe) {
        let rank = |t: f64| self.video.ranks(t.into()).next();
        let (Some(a), Some(b)) = (rank(self.times[0]), rank(self.times[self.last()])) else { return };
        self.video.find_wipes(For::Preview, vec![(w.clone(), (a, b))], rank(self.time()), Some(&self.dir));
    }

    /// Vrai si la dernière demande a eu le temps d'aboutir.
    pub fn waited(&self, clock: f64) -> bool {
        clock - self.asked > 0.3
    }

    /// Quand agit un trait.
    fn reach(&self, t: &Touch) -> Option<Reach> {
        if !self.erasing {
            return self.video.reach(t);
        }
        let w = t.when?;
        Some(Reach { from: w.from.unwrap_or(self.times[0]), to: w.to.unwrap_or(self.times[self.last()]), sure: true })
    }

    /// Prochaine image à afficher, s'il y en a une.
    pub fn receive(&mut self, painting: bool) -> Option<Ready> {
        self.late = self.ready.try_iter().last().or(self.late.take());
        // Pendant un coup de pinceau, l'image ne change pas dessous.
        if painting {
            return None;
        }
        let moving = self.play.is_some() || self.held;
        let r = self.late.take().filter(|r| moving || r.k == self.now)?;
        (self.shown, self.whole) = (r.k, r.whole);
        Some(r)
    }

    /// On peint sur ce qu'on voit : tout s'arrête là.
    pub fn stop(&mut self) {
        (self.play, self.now) = (None, self.shown);
    }

    /// Ce que le trait `i` couvre sur l'image affichée.
    pub fn glow(&mut self, ctx: &Context, touches: &[Touch], rev: u64, size: (u32, u32)) -> Option<TextureId> {
        let i = self.hover.or(self.chosen).filter(|i| *i < touches.len())?;
        let key = (i, self.shown, rev);
        if self.glow.as_ref().is_none_or(|g| g.0 != key) {
            let (w, h) = ((size.0 / 3).max(1), (size.1 / 3).max(1));
            let mut paint = Paint::new(w as usize, h as usize);
            match self.erasing {
                true if self.painted_here(&touches[i]) => paint.touch(&touches[i]),
                true => return None,
                false => _ = self.video.lay(&mut paint, &touches[i..=i], self.time()),
            }
            let c = if touches[i].keep { LIME } else { REC };
            let c = motion_core::Color { r: c.r(), g: c.g(), b: c.b(), a: 255 };
            let img = ColorImage::from_rgba_premultiplied([w as usize, h as usize], paint.tint(c, 0.55).data());
            self.glow = Some((key, ctx.load_texture("retouche-trait", img, TextureOptions::LINEAR)));
        }
        self.glow.as_ref().map(|g| g.1.id())
    }

    /// Quand agit un trait : tel que réglé, et tel qu'on le reconnaît.
    fn spans(&self, t: &Touch) -> Option<(Reach, Reach)> {
        let free = Touch { when: t.when.map(|w| When::new(w.at)), ..t.clone() };
        Some((self.reach(t)?, self.reach(&free)?))
    }
}

/// Le bord `side` d'un trait est tiré jusqu'à l'image `k`.
fn pull(t: &mut Touch, reel: &Reel, side: usize, k: usize) {
    let Some(r) = reel.reach(t) else { return };
    let Some(w) = &mut t.when else { return };
    // Il reste au moins une image.
    if side == 0 {
        w.from = Some(reel.times[k.min(reel.spot(r.to))]);
    } else {
        w.to = Some(reel.times[k.max(reel.spot(r.from + 1e-3))]);
    }
}

/// Réclame l'image où l'on est, avec les traits et le résultat du moment.
fn request(s: &mut State, clock: f64) {
    let wipe = s.rub.as_ref().and_then(|r| r.best.clone());
    let Some(f) = &mut s.reel else { return };
    let ask = Ask { k: f.now, t: f.times[f.now], touches: s.touches.clone(), wipe, rev: s.rev, play: f.play.is_some() };
    f.asked = clock;
    _ = f.ask.send(ask);
}

/// La même image, redemandée.
pub fn again(ctx: &Context, s: &mut State) {
    request(s, ctx.input(|i| i.time));
}

/// Avance la lecture, et réclame ce qui manque à l'image affichée.
pub fn run(ctx: &Context, s: &mut State) {
    let clock = ctx.input(|i| i.time);
    let Some(f) = &mut s.reel else { return };
    let mut ask = false;
    if let Some((start, from)) = f.play {
        let mut t = from + clock - start;
        if t > f.times[f.last()] + f.step() {
            // Le passage recommence.
            t = f.times[0];
            f.play = Some((clock, t));
        }
        let k = f.spot(t.min(f.times[f.last()]));
        ask = k != f.now;
        f.now = k;
        ctx.request_repaint();
    }
    let fault = f.video.people_error().or(f.video.trail_error()).is_some();
    if !f.whole && !f.erasing && !fault && s.stroke.is_none() {
        // Le détourage ou le suivi avance : l'image se complète d'elle-même.
        ask |= clock - f.asked > 0.3;
        ctx.request_repaint_after_secs(0.3);
    }
    if ask {
        request(s, clock);
    }
}

/// Va à une image.
pub fn go(ctx: &Context, s: &mut State, k: usize) {
    let clock = ctx.input(|i| i.time);
    let Some(f) = &mut s.reel else { return };
    f.play = None;
    f.now = k.min(f.last());
    request(s, clock);
}

fn toggle(ctx: &Context, s: &mut State) {
    let clock = ctx.input(|i| i.time);
    let Some(f) = &mut s.reel else { return };
    if f.play.is_some() {
        let k = f.shown;
        go(ctx, s, k);
    } else {
        let k = if f.now == f.last() { 0 } else { f.now };
        (f.now, f.play) = (k, Some((clock, f.times[k])));
        request(s, clock);
    }
}

/// Tenu, Espace déplace la vue ; un simple appui lance ou arrête la lecture. `used` : la souris a servi entre-temps.
fn tap(ctx: &Context, used: &mut Option<bool>) -> bool {
    let (down, up, mouse) = ctx.input(|i| {
        let up = i.events.iter().any(|e| matches!(e, Event::Key { key: Key::Space, pressed: false, .. }));
        (i.key_pressed(Key::Space), up, i.pointer.any_down())
    });
    if down && used.is_none() {
        *used = Some(false);
    }
    if let Some(u) = used {
        *u |= mouse;
    }
    // Un appui très bref commence et finit entre deux affichages.
    up && used.take() == Some(false)
}

pub fn keys(ctx: &Context, s: &mut State) {
    let Some(f) = &mut s.reel else { return };
    let hit = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let (now, last, chosen) = (f.now, f.last(), f.chosen);
    if tap(ctx, &mut f.space) {
        toggle(ctx, s);
    }
    if hit(Key::ArrowLeft) {
        go(ctx, s, now.saturating_sub(1));
    }
    if hit(Key::ArrowRight) {
        go(ctx, s, now + 1);
    }
    if hit(Key::Home) {
        go(ctx, s, 0);
    }
    if hit(Key::End) {
        go(ctx, s, last);
    }
    if let Some(i) = chosen.filter(|_| hit(Key::Delete) || hit(Key::Backspace)) {
        remove(s, i);
    }
}

fn remove(s: &mut State, i: usize) {
    if i < s.touches.len() {
        let mut touches = s.touches.clone();
        touches.remove(i);
        s.change(touches);
    }
    if let Some(f) = &mut s.reel {
        f.chosen = None;
    }
}

fn clock(t: f64) -> String {
    format!("{t:.1} s").replace('.', ",")
}

/// La bande de la vidéo, puis une barre par trait.
pub fn show(app: &mut App, ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    let Some(f) = &s.reel else { return };
    let (video, first, long) = (f.video.clone(), f.times[0], f.step() * f.times.len() as f64);
    let playing = f.play.is_some();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), FILM), Sense::hover());
    let strip = Rect::from_min_max(r.min + vec2(LEFT, 0.0), pos2(r.right() - RIGHT, r.bottom()));

    // Lecture.
    let b = Rect::from_center_size(pos2(r.left() + LEFT / 2.0 - 4.0, r.center().y), Vec2::splat(36.0));
    let resp = ui.interact(b, ui.scope_id().with("lecture"), Sense::click());
    ui.painter().rect_filled(b, 9, if resp.hovered() { HOVER } else { CARD });
    icon(ui.painter(), b.shrink(8.0), if playing { Icon::Pause } else { Icon::Play }, TEXT);
    let name = if playing { "Pause (Espace)" } else { "Lecture (Espace)" };
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if resp.on_hover_text(name).clicked() {
        toggle(&ctx, s);
    }

    // Bande.
    let p = ui.painter().clone();
    p.rect_filled(strip, 5, CARD);
    film::strip(app, &p, &video, strip, strip.left(), long / strip.width() as f64, |x| first + x);
    let x_of = |t: f64| strip.left() + ((t - first) / long) as f32 * strip.width();
    let t_of = |x: f32| first + ((x - strip.left()) / strip.width()) as f64 * long;
    let resp = ui.interact(strip, ui.scope_id().with("bande"), Sense::click_and_drag());
    // Un clic très bref commence et finit entre deux affichages.
    let held = resp.is_pointer_button_down_on() || resp.clicked();
    if let Some(m) = resp.interact_pointer_pos().filter(|_| held) {
        let f = s.reel.as_mut().unwrap();
        f.held = true;
        let k = f.spot(t_of(m.x));
        if k != f.now || f.play.is_some() {
            go(&ctx, s, k);
        }
    } else if std::mem::take(&mut s.reel.as_mut().unwrap().held) {
        // La dernière image demandée peut encore être en route.
        let k = s.reel.as_ref().unwrap().now;
        go(&ctx, s, k);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Position dans la vidéo"));
    resp.on_hover_cursor(CursorIcon::ResizeHorizontal);

    bars(ui, s, strip, first, long);

    let f = s.reel.as_ref().unwrap();
    let x = x_of(f.times[f.now] + f.step() / 2.0);
    let rows = (s.touches.len() as f32 * ROW).min(ROW * ROWS);
    let foot = strip.bottom() + if rows > 0.0 { 6.0 + rows } else { 2.0 };
    p.vline(x, strip.top() - 2.0..=foot, Stroke::new(3.5, Color32::from_black_alpha(110)));
    p.vline(x, strip.top() - 2.0..=foot, Stroke::new(1.6, Color32::WHITE));
    p.circle_filled(pos2(x, strip.top() - 2.0), 4.0, Color32::WHITE);
    let text = format!("{} / {}", clock(f.times[f.now] - first), clock(long));
    p.text(pos2(strip.right() + 10.0, strip.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), WEAK);
}

fn bars(ui: &mut Ui, s: &mut State, strip: Rect, first: f64, long: f64) {
    let ctx = ui.ctx().clone();
    let x_of = |t: f64| (strip.left() + ((t - first) / long) as f32 * strip.width()).within(strip.left(), strip.right());
    let (mut gone, mut goal, mut hot) = (None, None, None);
    ui.add_space(6.0);
    let list = ScrollArea::vertical().id_salt("traits").max_height(ROW * ROWS).min_scrolled_height(ROW * ROWS);
    list.auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if s.touches.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * 2.4), Sense::hover());
            let text = if s.rub.is_some() {
                "Arrête-toi sur une image où l'ombre ou l'objet se voit en entier, et peins dessus, un peu plus large que lui.\nIl disparaît de toute la vidéo. Sa barre apparaîtra ici ; tire ses bords pour choisir quand."
            } else {
                "Arrête-toi sur une image et peins : ton trait suit ce qu'il couvre, avant et après.\nSa barre apparaîtra ici ; tire ses bords pour choisir quand il agit."
            };
            let g = ui.painter().layout(text.into(), FontId::proportional(12.5), WEAK, strip.width());
            ui.painter().galley(pos2(strip.left() + 4.0, r.top() + 4.0), g, WEAK);
        }
        // Le plus récent en haut.
        for i in (0..s.touches.len()).rev() {
            let (r, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let Some(f) = &s.reel else { return };
            let t = &s.touches[i];
            let color = if t.keep { LIME } else { REC };
            let p = ui.painter().clone();
            let name = match t.keep {
                true if s.rub.is_some() => "Protéger",
                true => "Garder",
                false => "Effacer",
            };
            p.text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(11.5), color);
            let lane = Rect::from_min_max(pos2(strip.left(), r.top() + 7.0), pos2(strip.right(), r.bottom() - 7.0));
            p.rect_filled(lane, 2, Color32::from_white_alpha(10));
            // Supprimer.
            let b = Rect::from_center_size(pos2(strip.right() + 20.0, r.center().y), vec2(20.0, ROW));
            let bin = ui.interact(b, ui.scope_id().with(("corbeille", i)), Sense::click());
            icon(&p, b.shrink2(vec2(2.0, 1.0)), Icon::Trash, if bin.hovered() { Color32::WHITE } else { WEAK });
            bin.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Supprimer le trait {}", i + 1)));
            if bin.on_hover_text("Supprimer ce trait").clicked() {
                gone = Some(i);
            }
            let (Some((now, free)), Some(when)) = (f.spans(t), t.when) else { continue };
            if !now.sure {
                ctx.request_repaint_after_secs(0.05);
            }
            let step = f.step();
            let bar = Rect::from_x_y_ranges(x_of(now.from)..=x_of(now.to + step).max(x_of(now.from) + 3.0), r.top() + 3.0..=r.bottom() - 3.0);
            let on = f.chosen == Some(i);
            // Plus clair là où l'on insiste : ce qui était peint n'y est plus reconnu.
            p.rect_filled(bar, 4, color.gamma_multiply(if on || row.hovered() { 0.5 } else { 0.32 }));
            let known = bar.intersect(Rect::from_x_y_ranges(x_of(free.from)..=x_of(free.to + step), bar.y_range()));
            if known.width() > 0.0 {
                p.rect_filled(known, 4, color.gamma_multiply(if on || row.hovered() { 1.0 } else { 0.72 }));
            }
            if on {
                p.rect_stroke(bar, 4, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
            }
            // L'image peinte.
            let at = x_of(when.at + step / 2.0);
            if (first - 1e-3..first + long).contains(&when.at) {
                p.circle_filled(pos2(at, bar.center().y), 3.2, DARK);
            }
            let whole = ui.interact(bar, ui.scope_id().with(("trait", i)), Sense::click());
            whole.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Trait {} : {name}", i + 1)));
            let whole = whole.on_hover_text("Clic : montrer ce trait  •  Double-clic : aller à l'image peinte");
            if row.hovered() || whole.hovered() {
                hot = Some(i);
            }
            if whole.double_clicked() {
                goal = Some(f.spot(when.at + 1e-3));
            } else if whole.clicked() {
                let f = s.reel.as_mut().unwrap();
                f.chosen = if on { None } else { Some(i) };
            }
            for (side, x) in [bar.left(), bar.right()].into_iter().enumerate() {
                let grip = Rect::from_center_size(pos2(x, r.center().y), vec2(12.0, ROW));
                let edge = ui.interact(grip, ui.scope_id().with(("bord", i, side)), Sense::drag());
                let name = if side == 0 { "Début du trait" } else { "Fin du trait" };
                edge.widget_info(|| WidgetInfo::labeled(Role::Slider, true, format!("{name} {}", i + 1)));
                if edge.hovered() || edge.dragged() {
                    let q = Rect::from_center_size(pos2(x, bar.center().y), vec2(3.0, bar.height() + 2.0));
                    ui.painter().rect_filled(q, 1, Color32::WHITE);
                }
                if edge.drag_started() {
                    s.past.push(s.touches.clone());
                    s.future.clear();
                }
                if let Some(m) = edge.interact_pointer_pos().filter(|_| edge.dragged()) {
                    let f = s.reel.as_ref().unwrap();
                    let u = first + ((m.x - strip.left()) / strip.width()) as f64 * long;
                    // Le bord droit est à la fin de sa dernière image.
                    let k = f.spot(if side == 0 { u + step / 2.0 } else { u - step / 2.0 });
                    let mut touches = s.touches.clone();
                    pull(&mut touches[i], f, side, k);
                    if touches != s.touches {
                        s.set(touches);
                        goal = Some(k);
                    }
                }
                edge.on_hover_cursor(CursorIcon::ResizeHorizontal);
            }
        }
    });
    if let Some(f) = &mut s.reel {
        f.hover = hot;
    }
    if let Some(k) = goal {
        go(&ctx, s, k);
    }
    if let Some(i) = gone {
        remove(s, i);
    }
}

/// Ce qui se prépare encore, ou ce qui l'empêche.
pub fn status(ui: &mut Ui, s: &State) {
    let Some(f) = &s.reel else { return };
    if let Some(e) = f.video.people_error().or(f.video.trail_error()) {
        ui.label(RichText::new(e).color(REC).size(12.0));
        return;
    }
    let part = |name: &str, p: f32| format!("{name}… {:.0} %", p * 100.0);
    let cut = f.video.people_progress(For::Preview).map(|p| part("Détourage", p));
    let trail = f.video.trail_progress(For::Preview).map(|p| part("Suivi du mouvement", p));
    if let Some(text) = trail.or(cut) {
        ui.label(RichText::new(text).color(LIME).size(12.0));
        ui.ctx().request_repaint_after_secs(0.15);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::Color;
    use std::time::{Duration, Instant};

    /// Fenêtre ouverte sur la vidéo d'essai : un carré avance de deux pixels par image, à 60 images par seconde.
    fn state(name: &str) -> (Context, State) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/suivi.mp4");
        let v = Arc::new(Video::open(&path).unwrap());
        // Rien n'est vert : la vidéo reste entière.
        let cut = Cut { mode: CutMode::Key, key: Color::hex(0x00FF00), ..Cut::default() };
        let dir = std::env::temp_dir().join(format!("motion-bande-{name}-{}", std::process::id()));
        let ctx = Context::default();
        let (reel, r) = Reel::new(&v, Some(&cut), (0.0, 0.9), 0.35, &dir, &ctx).unwrap();
        let since = Instant::now();
        while v.trail_progress(For::Preview).is_some() {
            assert!(since.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(5));
        }
        _ = std::fs::remove_dir_all(dir);
        let mut s = State::of(1, r.photo, r.bare);
        s.reel = Some(reel);
        (ctx, s)
    }

    fn reel(s: &State) -> &Reel {
        s.reel.as_ref().unwrap()
    }

    /// Va à une image et attend qu'elle s'affiche.
    fn see(ctx: &Context, s: &mut State, k: usize) {
        go(ctx, s, k);
        let since = Instant::now();
        while reel(s).shown != k {
            assert!(since.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(2));
            s.receive();
        }
    }

    fn square(k: usize) -> Vec2 {
        let n = 2.0 * k as f32;
        eframe::egui::vec2((50.0 + 2.0 * n) / 240.0, (68.0 + (20.0 * (n / 10.0).sin()).round()) / 136.0)
    }

    fn alpha(s: &State, p: Vec2) -> u8 {
        let img = s.picture();
        img.pixel((p.x * img.width() as f32) as u32, (p.y * img.height() as f32) as u32).unwrap().alpha()
    }

    #[test]
    fn a_stroke_painted_on_one_picture_is_seen_on_the_others() {
        let (ctx, mut s) = state("suite");
        assert_eq!((reel(&s).shown, reel(&s).times.len()), (10, 28));
        s.draw(false, square(10));
        // Une image demandée pendant le geste n'arrive pas sous le pinceau.
        go(&ctx, &mut s, 20);
        std::thread::sleep(Duration::from_millis(60));
        s.receive();
        assert_eq!((reel(&s).shown, alpha(&s, square(10))), (10, 0));
        s.release();
        assert_eq!(s.touches[0].when, Some(When::new(reel(&s).times[10])));
        see(&ctx, &mut s, 22);
        assert_eq!((alpha(&s, square(22)), alpha(&s, square(10))), (0, 255));
        // Annuler et rétablir agissent aussi sur l'image affichée.
        s.undo();
        assert_eq!(alpha(&s, square(22)), 255);
        s.redo();
        assert_eq!(alpha(&s, square(22)), 0);
        remove(&mut s, 0);
        assert_eq!((alpha(&s, square(22)), s.touches.len()), (255, 0));
        s.undo();
        assert_eq!(alpha(&s, square(22)), 0);
    }

    #[test]
    fn the_ends_of_a_stroke_are_pulled() {
        let (ctx, mut s) = state("bords");
        s.draw(false, square(10));
        s.release();
        let ends = |s: &State| {
            let r = (0..50).map(|_| reel(s).video.reach(&s.touches[0]).unwrap()).last().unwrap();
            (reel(s).spot(r.from), reel(s).spot(r.to))
        };
        assert_eq!(ends(&s), (0, 27));
        let set = |s: &mut State, side, k| {
            let mut t = s.touches.clone();
            pull(&mut t[0], s.reel.as_ref().unwrap(), side, k);
            s.set(t);
        };
        set(&mut s, 1, 15);
        set(&mut s, 0, 12);
        assert_eq!(ends(&s), (12, 15));
        see(&ctx, &mut s, 15);
        assert_eq!(alpha(&s, square(15)), 0);
        see(&ctx, &mut s, 16);
        assert_eq!(alpha(&s, square(16)), 255);
        // Un bord ne dépasse pas l'autre : il reste une image.
        set(&mut s, 0, 25);
        assert_eq!(ends(&s), (15, 15));
        set(&mut s, 1, 0);
        assert_eq!(ends(&s), (15, 15));
        // Et il se rallonge.
        set(&mut s, 1, 20);
        see(&ctx, &mut s, 20);
        assert_eq!(alpha(&s, square(20)), 0);
    }

    #[test]
    fn space_plays_unless_it_was_held_to_move_the_view() {
        let ctx = Context::default();
        let mut used = None;
        let mut frame = |keys: &[bool], mouse: Option<bool>| {
            let key = |p: &bool| Event::Key { key: Key::Space, physical_key: None, pressed: *p, repeat: false, modifiers: Modifiers::NONE };
            let mut events: Vec<Event> = keys.iter().map(key).collect();
            if let Some(pressed) = mouse {
                events.push(Event::PointerButton { pos: pos2(5.0, 5.0), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            }
            let mut hit = false;
            _ = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| hit |= tap(ui.ctx(), &mut used));
            hit
        };
        assert!(!frame(&[], None));
        assert!(frame(&[true, false], None), "un appui très bref");
        assert!(!frame(&[true], None) && !frame(&[], None) && frame(&[false], None));
        // Tenu pour déplacer la vue, il ne lance rien.
        assert!(!frame(&[true], None) && !frame(&[], Some(true)) && !frame(&[], Some(false)) && !frame(&[false], None));
        assert!(frame(&[true, false], None));
    }

    #[test]
    fn playing_goes_round_and_stops_on_what_is_shown() {
        let (ctx, mut s) = state("lecture");
        see(&ctx, &mut s, 27);
        let at = |t: f64| {
            _ = ctx.run_ui(RawInput { time: Some(t), ..Default::default() }, |_| {});
        };
        at(100.0);
        // À la fin, elle repart du début.
        toggle(&ctx, &mut s);
        assert_eq!(reel(&s).now, 0);
        at(100.5);
        run(&ctx, &mut s);
        assert_eq!(reel(&s).now, 15);
        at(101.0);
        run(&ctx, &mut s);
        assert_eq!(reel(&s).now, 0, "le passage est fini, il recommence");
        // Peindre arrête la lecture sur l'image affichée.
        let shown = reel(&s).shown;
        s.draw(true, Vec2::splat(0.5));
        assert!(reel(&s).play.is_none() && reel(&s).now == shown);
    }
}
