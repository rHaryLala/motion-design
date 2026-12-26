//! « Ma voix » : on choisit son enregistrement et on écrit sa phrase. Le logiciel écoute et place chaque mot au moment
//! où il est dit. On peut aussi appuyer soi-même sur une touche à chaque mot.

use crate::app::{App, Dialog};
use crate::hear::{Hearing, Voice};
use crate::mine::Shape;
use crate::sound::Player;
use crate::theme::*;
use eframe::egui::*;
use motion_core::captions::follow;
use motion_core::listen::Heard;
use motion_core::text::words;
use motion_core::{Audio, voice};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Le temps de poser le doigt sur la touche.
const COUNT: Duration = Duration::from_millis(1800);
/// Attente de la carte son avant de se passer d'elle.
const DEAF: f64 = 1.5;
/// Au-delà, une ligne remplit trop une scène.
const LONG: usize = 10;
const WIDTH: f32 = 640.0;

#[derive(Default)]
pub struct State {
    text: String,
    audio: Option<(Arc<Audio>, Shape)>,
    /// Son du projet à employer, ou à remplacer par le nouvel enregistrement.
    on: Option<u64>,
    run: Option<Run>,
    /// Écoute simple, avant de commencer.
    ear: Option<Instant>,
    notice: Option<String>,
    /// Ce que dit l'enregistrement, une fois écouté par le logiciel.
    heard: Option<Vec<Heard>>,
    job: Option<(Hearing, Then)>,
    ready: Option<Then>,
}

/// Ce qu'on fait des mots entendus.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Write,
    Place,
}

/// La phrase en train d'être tapée.
struct Run {
    lines: Vec<Vec<String>>,
    /// Instant de chaque appui, dans l'enregistrement.
    taps: Vec<f64>,
    /// Quand la voix doit partir, et quand on l'a vraiment lancée. Sans voix : le premier appui.
    go: Option<Instant>,
    called: Option<Instant>,
}

/// Où en est la voix.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    /// Compte à rebours, en secondes.
    Soon(f64),
    At(f64),
}

impl Run {
    fn new(text: &str, go: Option<Instant>) -> Run {
        let lines = voice::lines(text).iter().map(|l| words(l).into_iter().map(String::from).collect()).collect();
        Run { lines, taps: Vec::new(), go, called: None }
    }

    fn total(&self) -> usize {
        self.lines.iter().map(Vec::len).sum()
    }

    fn done(&self) -> bool {
        self.taps.len() >= self.total()
    }

    /// Ligne et rang du mot attendu.
    fn word(&self) -> Option<(usize, usize)> {
        let mut n = self.taps.len();
        for (i, l) in self.lines.iter().enumerate() {
            if n < l.len() {
                return Some((i, n));
            }
            n -= l.len();
        }
        None
    }

    /// `heard` : instant où le début de la voix est vraiment sorti des haut-parleurs.
    fn now(&self, heard: Option<Instant>, at: Instant) -> Now {
        let since = |t: Instant| at.saturating_duration_since(t).as_secs_f64();
        let Some(go) = self.go else {
            return Now::At(self.called.map_or(0.0, since));
        };
        match (self.called, heard) {
            (Some(_), Some(h)) => Now::At(since(h)),
            // Pas de carte son : le compte tourne quand même.
            (Some(c), None) if since(c) > DEAF => Now::At(since(c)),
            (Some(_), None) => Now::Soon(0.0),
            (None, _) => Now::Soon(go.saturating_duration_since(at).as_secs_f64()),
        }
    }

    fn tap(&mut self, now: Now, at: Instant) {
        if self.done() {
            return;
        }
        if self.go.is_none() && self.called.is_none() {
            // Sans enregistrement, le premier mot donne le départ.
            self.called = Some(at);
            self.taps.push(0.0);
        } else if let Now::At(t) = now {
            self.taps.push(t);
        }
    }
}

impl State {
    /// `on` : son du projet d'où l'on vient. Sinon, la voix déjà en place, ou le seul enregistrement du projet.
    pub fn new(app: &App, on: Option<u64>) -> State {
        let p = &app.doc.project;
        let mut free = p.sounds.iter().filter(|s| s.cue.is_none());
        let alone = || match (free.next(), free.next()) {
            // Une musique, reconnaissable à son rythme, n'est pas une voix.
            (Some(s), None) if p.beat_of(s).is_none() => Some(s.id),
            _ => None,
        };
        let mut s = State { text: p.script(), ..State::default() };
        if let Some(id) = on.or(p.voice().map(|s| s.id)).or_else(alone) {
            s.choose(app, id);
        }
        s
    }

    fn choose(&mut self, app: &App, id: u64) {
        let p = &app.doc.project;
        let Some(a) = p.sounds.iter().find(|s| s.id == id).and_then(|s| p.audios.get(&s.audio)) else { return };
        self.take(a.clone());
        self.on = Some(id);
    }

    /// Un nouvel enregistrement. Il remplacera la voix d'avant.
    pub fn take(&mut self, a: Arc<Audio>) {
        let shape = Shape::of(&a);
        (self.audio, self.ear, self.notice, self.run) = (Some((a, shape)), None, None, None);
        (self.heard, self.job) = (None, None);
    }

    /// Écoute l'enregistrement, une seule fois.
    fn hear(&mut self, then: Then, ctx: &Context) {
        let Some((a, _)) = &self.audio else { return };
        self.notice = None;
        self.job = Some((Hearing::start(Voice::Sound(a.clone()), (0.0, a.duration()), ctx), then));
    }

    /// Des mots déjà entendus servent tout de suite, à l'image suivante.
    fn ask(&mut self, then: Then, ctx: &Context) {
        match self.heard.is_some() {
            true => self.ready = Some(then),
            false => self.hear(then, ctx),
        }
    }

    /// Emploie les mots entendus. Donne l'instant de chaque mot de la phrase quand il faut les placer.
    fn heard(&mut self, then: Then) -> Option<Vec<f64>> {
        let words = self.heard.as_ref()?;
        if words.is_empty() {
            self.notice = Some("Je n'entends personne parler dans cet enregistrement.".into());
            return None;
        }
        if then == Then::Write {
            let all: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            self.text = voice::cut(&all.join(" "));
            return None;
        }
        let taps = follow(&self.text, words);
        if taps.is_none() {
            self.notice = Some("Ta voix ne dit pas cette phrase. Corrige-la, ou laisse le logiciel l'écrire.".into());
        }
        taps
    }

    fn start(&mut self, player: &mut Player) {
        player.hush();
        (self.ear, self.notice) = (None, None);
        let go = self.audio.as_ref().map(|_| Instant::now() + COUNT);
        if go.is_some() {
            player.wake();
        }
        self.run = Some(Run::new(&self.text, go));
    }
}

/// Ce que la phrase changera au nombre de scènes.
fn plan(lines: usize, scenes: usize) -> String {
    let s = |n: usize| if n > 1 { "s" } else { "" };
    let many = |n: usize, one: &str, all: &str| if n > 1 { format!("{n} scènes seront {all}.") } else { format!("Une scène sera {one}.") };
    let head = format!("{lines} ligne{}", s(lines));
    match lines {
        0 => "Une ligne par scène.".into(),
        n if n > scenes => format!("{head}. {}", many(n - scenes, "ajoutée", "ajoutées")),
        n if n < scenes => format!("{head}. {}", many(scenes - n, "retirée", "retirées")),
        _ => format!("{head}, une par scène."),
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.voice.take() else {
        app.dialog = Dialog::None;
        return;
    };
    let mut close = false;
    Modal::new(Id::unique("voix")).frame(modal()).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        ui.horizontal(|ui| {
            ui.label(strong("Caler les mots sur ma voix", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close |= icon_button(ui, Icon::Close, "Fermer (Échap)").clicked();
            });
        });
        if s.run.is_some() { listen(app, ui, &mut s) } else { prepare(app, ui, &mut s) }
    });
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        // Échap quitte d'abord l'écoute, puis la fenêtre.
        if s.job.take().is_some() {
            s.notice = None;
        } else if s.run.take().is_some() || s.ear.take().is_some() {
            app.player.hush();
        } else {
            close = true;
        }
    }
    let mut taps = None;
    if let Some((words, then)) = s.job.as_ref().and_then(|(h, then)| Some((h.done()?, *then))) {
        s.job = None;
        match words {
            Ok(w) => {
                s.heard = Some(w);
                taps = s.heard(then);
            }
            Err(e) => s.notice = Some(e),
        }
    }
    if let Some(then) = s.ready.take() {
        s.notice = None;
        taps = s.heard(then);
    }
    if s.run.as_ref().is_some_and(Run::done) {
        taps = s.run.take().map(|r| r.taps);
    }
    if let Some(taps) = taps {
        finish(app, s, taps);
    } else if close {
        app.player.hush();
        app.dialog = Dialog::None;
    } else {
        app.voice = Some(s);
    }
}

/// Un numéro et le nom d'une étape.
fn step(ui: &mut Ui, n: u32, name: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 11.0, LIME);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, n.to_string(), FontId::new(13.0, bold()), DARK);
        ui.label(strong(name, 14.5));
    });
}

fn prepare(app: &mut App, ui: &mut Ui, s: &mut State) {
    step(ui, 1, "Ton enregistrement");
    recording(app, ui, s);
    ui.add_space(4.0);
    step(ui, 2, "Ta phrase, une ligne par scène");
    let room = (ui.ctx().content_rect().height() - 480.0).clamp(90.0, 220.0);
    ScrollArea::vertical().max_height(room).show(ui, |ui| {
        let e = TextEdit::multiline(&mut s.text).desired_rows(5).desired_width(f32::INFINITY).font(FontId::proportional(15.0));
        ui.add(e.hint_text("Écris exactement ce que dit ta voix"));
    });
    let lines = voice::lines(&s.text);
    ui.horizontal(|ui| {
        ui.label(weak(plan(lines.len(), app.doc.project.spoken_scenes())));
        if s.audio.is_some() && !lines.is_empty() && s.job.is_none() {
            let b = ui.button("Réécrire d'après ma voix");
            if b.on_hover_text("Remplace le texte par ce que dit l'enregistrement").clicked() {
                s.ask(Then::Write, ui.ctx());
            }
        }
        if lines.iter().any(|l| words(l).len() > LONG) {
            let b = ui.button("Couper en lignes courtes");
            if b.on_hover_text("Une ligne trop longue ne se lit pas en une scène").clicked() {
                s.text = voice::cut(&s.text);
            }
        }
    });
    ui.add_space(4.0);
    step(ui, 3, if s.audio.is_some() { "Place les mots" } else { "Appuie à chaque mot" });
    ui.label(weak(if s.audio.is_some() && lines.is_empty() {
        "Le logiciel écoute ta voix et écrit la phrase, en français ou en anglais. Tu relis, puis il place les mots."
    } else if s.audio.is_some() {
        "Le logiciel écoute ta voix et place chaque mot quand il est dit. Tu peux aussi appuyer toi-même sur Espace à chaque mot."
    } else {
        "Sans enregistrement, dis ta phrase à voix haute et appuie sur Espace à chaque mot : la vidéo prend ton rythme."
    }));
    if let Some(n) = &s.notice {
        ui.label(RichText::new(n).color(REC));
    }
    if let Some((h, _)) = &s.job {
        let x = h.progress();
        let mut stop = false;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 90.0, 36.0), Sense::hover());
            ui.painter().rect_filled(r, 8, CARD);
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * x, r.height())), 8, LIME.gamma_multiply(0.3));
            let name = if x > 0.0 { format!("J'écoute ta voix… {:.0} %", x * 100.0) } else { "Je prépare l'écoute…".into() };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, name, FontId::new(13.5, bold()), TEXT);
            stop = ui.add(Button::new("Annuler").min_size(vec2(82.0, 36.0))).clicked();
        });
        ui.ctx().request_repaint_after(Duration::from_millis(60));
        if stop {
            s.job = None;
        }
        return;
    }
    ui.horizontal(|ui| {
        if s.audio.is_some() {
            let (name, then) = if lines.is_empty() { ("Écrire ce que dit ma voix", Then::Write) } else { ("Placer les mots automatiquement", Then::Place) };
            if primary(ui, name, 36.0).clicked() {
                app.player.hush();
                s.ear = None;
                s.ask(then, ui.ctx());
            }
            let b = ui.add_enabled(!lines.is_empty(), Button::new("Appuyer à chaque mot").min_size(vec2(0.0, 36.0)));
            if b.clicked() {
                s.start(&mut app.player);
            }
            return;
        }
        let name = "Commencer sans enregistrement";
        if ui.add_enabled_ui(!lines.is_empty(), |ui| primary(ui, name, 36.0)).inner.clicked() {
            s.start(&mut app.player);
        }
    });
}

fn recording(app: &mut App, ui: &mut Ui, s: &mut State) {
    if let Some((a, shape)) = &s.audio {
        let part = s.ear.map(|t| t.elapsed().as_secs_f64() / a.duration().max(0.01)).filter(|k| *k < 1.0);
        if part.is_none() {
            s.ear = None;
        } else {
            ui.ctx().request_repaint();
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        ui.painter().rect_filled(r, 8, CARD);
        wave(ui.painter(), Rect::from_min_size(r.min + vec2(12.0, 8.0), vec2(190.0, 36.0)), shape, part.unwrap_or(0.0) as f32);
        let mut row = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 10.0)).with_min_x(r.left() + 214.0)).layout(Layout::right_to_left(Align::Center)));
        let (mut change, mut hear) = (false, false);
        change |= row.button("Changer…").clicked();
        hear |= row.button(if part.is_some() { "Arrêter" } else { "Écouter" }).clicked();
        let name = format!("{} — {:.1} s", a.name, a.duration()).replace('.', ",");
        row.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(name).truncate()));
        if hear && s.ear.take().is_some() {
            app.player.hush();
        } else if hear {
            app.player.listen(a.clone());
            s.ear = Some(Instant::now());
        }
        if change {
            app.player.hush();
            s.ear = None;
            app.ask_voice();
        }
        return;
    }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let c = if resp.hovered() { LIME } else { TEXT };
    ui.painter().rect_filled(r, 8, if resp.hovered() { HOVER } else { CARD });
    ui.painter().rect_stroke(r, 8, Stroke::new(1.0, if resp.hovered() { LIME } else { LINE }), StrokeKind::Inside);
    let g = ui.painter().layout_no_wrap("Choisir mon enregistrement…".into(), FontId::new(14.0, bold()), c);
    let x = r.center().x - g.size().x / 2.0;
    icon(ui.painter(), Rect::from_center_size(pos2(x - 14.0, r.center().y), Vec2::splat(20.0)), Icon::Note, c);
    ui.painter().galley(pos2(x + 4.0, r.center().y - g.size().y / 2.0), g, c);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Choisir mon enregistrement"));
    if resp.clicked() {
        app.ask_voice();
    }
    ui.label(weak("Enregistre-toi avec ton téléphone, puis copie le fichier sur l'ordinateur. Tu peux aussi le glisser ici."));
    let list: Vec<(u64, String)> =
        app.doc.project.sounds.iter().filter(|s| s.cue.is_none()).map(|s| (s.id, s.name.clone())).collect();
    if !list.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(weak("Déjà dans ce projet :"));
            for (id, name) in list {
                if ui.button(name).clicked() {
                    s.choose(app, id);
                }
            }
        });
    }
}

fn wave(p: &Painter, r: Rect, s: &Shape, part: f32) {
    let step = r.width() / s.bars.len() as f32;
    for (i, v) in s.bars.iter().enumerate() {
        let h = (v.powf(0.7) * r.height() / 2.0).max(1.0);
        let c = if part > 0.0 && i as f32 / s.bars.len() as f32 <= part { LIME } else { SOUND };
        let x = r.left() + (i as f32 + 0.5) * step;
        p.vline(x, Rangef::new(r.center().y - h, r.center().y + h), Stroke::new((step * 0.55).max(1.0), c));
    }
}

/// Appuis sur Espace ou Entrée depuis la dernière image. Une touche gardée enfoncée ne compte qu'une fois.
fn presses(events: &mut Vec<Event>) -> usize {
    let ours = |e: &Event| matches!(e, Event::Key { key: Key::Space | Key::Enter, .. });
    let n = events.iter().filter(|e| ours(e) && matches!(e, Event::Key { pressed: true, repeat: false, .. })).count();
    // Personne d'autre ne doit les voir : un bouton choisi réagirait.
    events.retain(|e| !ours(e) && !matches!(e, Event::Text(_)));
    n
}

fn listen(app: &mut App, ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    ctx.request_repaint();
    ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
    let at = Instant::now();
    let run = s.run.as_mut().unwrap();
    if let (Some(go), None, Some((a, _))) = (run.go, run.called, &s.audio)
        && at >= go
    {
        app.player.listen(a.clone());
        run.called = Some(at);
    }
    let now = run.now(app.player.heard(), at);

    let tall = (ctx.content_rect().height() - 260.0).clamp(230.0, 340.0);
    let (r, zone) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
    // L'appui compte, pas le relâchement, même si les deux tombent dans la même image.
    let inside = |e: &&Event| matches!(e, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if zone.interact_rect.contains(*pos));
    let taps = ui.input_mut(|i| i.events.iter().filter(inside).count() + presses(&mut i.events));
    (0..taps).for_each(|_| run.tap(now, at));

    let p = ui.painter_at(r);
    p.rect_filled(r, 12, BG);
    // Un éclair au bord confirme chaque appui.
    let age = match (now, run.taps.last()) {
        (Now::At(t), Some(l)) => (t - l) as f32,
        _ => 1.0,
    };
    p.rect_stroke(r, 12, Stroke::new(2.0, LIME.gamma_multiply((1.0 - age / 0.25).clamp(0.0, 1.0))), StrokeKind::Inside);
    let long = s.audio.as_ref().map_or(0.0, |a| a.0.duration());
    if let (Some((_, shape)), Now::At(t)) = (&s.audio, now) {
        wave(&p, Rect::from_min_size(r.min + vec2(24.0, 16.0), vec2(r.width() - 48.0, 30.0)), shape, (t / long.max(0.01)) as f32);
    }
    if let Some((line, k)) = run.word() {
        // Un mot n'est jamais coupé : on répartit les mots entiers sur des rangées égales.
        let (font, gap, step) = (FontId::new(34.0, bold()), 11.0, 44.0);
        let words = run.lines[line].iter().enumerate().map(|(i, w)| {
            let c = if i < k { TEXT } else if i == k { LIME } else { WEAK.gamma_multiply(0.55) };
            p.layout_no_wrap(w.to_string(), font.clone(), c)
        });
        let words: Vec<_> = words.collect();
        let wide: Vec<f32> = words.iter().map(|g| g.size().x).collect();
        let rows = motion_core::voice::spread(&wide, gap, r.width() - 60.0);
        let mut y = r.center().y - step * rows.len() as f32 / 2.0;
        let mut i = 0;
        for n in rows {
            let long = wide[i..i + n].iter().sum::<f32>() + gap * (n - 1) as f32;
            let mut x = r.center().x - long / 2.0;
            for (g, w) in words[i..i + n].iter().zip(&wide[i..]) {
                p.galley(pos2(x, y), g.clone(), TEXT);
                x += w + gap;
            }
            (i, y) = (i + n, y + step);
        }
        let next = run.lines.get(line + 1).map(|l| l.join(" ")).unwrap_or_default();
        p.text(r.center_bottom() - vec2(0.0, 24.0), Align2::CENTER_CENTER, next, FontId::proportional(15.0), WEAK);
        if let Now::Soon(left) = now {
            let n = (left / COUNT.as_secs_f64() * 3.0).ceil().max(1.0);
            p.text(r.center_top() + vec2(0.0, 34.0), Align2::CENTER_CENTER, format!("{n:.0}"), FontId::new(30.0, bold()), LIME);
        }
    }
    let count = format!("{} / {}", run.taps.len(), run.total());
    ui.horizontal(|ui| {
        ui.label(strong("Espace, ou un clic dans le cadre, à chaque mot", 13.5));
        ui.label(weak(count));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let back = ui.button("Changer ma phrase").clicked();
            if ui.button("Recommencer").clicked() {
                s.start(&mut app.player);
            } else if back {
                app.player.hush();
                s.run = None;
            }
        });
    });

    // La voix est finie : les mots qui manquent se placent à la suite.
    let Some(run) = &mut s.run else { return };
    if let (Some(_), Now::At(t)) = (run.go, run.now(app.player.heard(), at))
        && t > long + 0.8
    {
        app.player.hush();
        if run.taps.is_empty() {
            s.run = None;
            s.notice = Some("Aucun mot n'a été tapé. Relance, et appuie sur Espace à chaque mot.".into());
        } else {
            finish_early(run);
        }
    }
}

/// Coupe la phrase tapée en route : `speak` devine le reste.
fn finish_early(run: &mut Run) {
    let n = run.total();
    run.taps.resize(n, f64::NAN);
}

fn finish(app: &mut App, mut s: State, taps: Vec<f64>) {
    let missing = taps.iter().filter(|t| t.is_nan()).count();
    match app.doc.speak(&s.text, &taps, s.audio.as_ref().map(|a| a.0.clone()), s.on) {
        Ok(()) => {
            app.player.hush();
            app.dialog = Dialog::None;
            app.seek(0.0);
            app.toggle_play();
            let d = format!("{:.1} s", app.doc.project.duration()).replace('.', ",");
            app.say(match missing {
                0 => format!("Chaque mot tombe à sa place. La vidéo dure {d}."),
                1 => format!("Il manquait un mot : il est placé à la suite. La vidéo dure {d}."),
                n => format!("Il manquait {n} mots : ils sont placés à la suite. La vidéo dure {d}."),
            });
        }
        Err(e) => {
            s.notice = Some(e);
            app.voice = Some(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn each_tap_moves_to_the_next_word_and_line() {
        let t = Instant::now();
        let mut r = Run::new("  ce n'est\n\njamais fini !", Some(t));
        assert_eq!((r.total(), r.word()), (4, Some((0, 0))));
        // Pendant le compte à rebours, un appui ne compte pas.
        r.tap(Now::Soon(0.4), t);
        assert!(r.taps.is_empty());
        for (i, at) in [0.5, 0.9, 1.6].into_iter().enumerate() {
            r.tap(Now::At(at), t);
            assert_eq!(r.word(), Some([(0, 1), (1, 0), (1, 1)][i]));
        }
        assert!(!r.done());
        r.tap(Now::At(2.0), t);
        r.tap(Now::At(2.1), t);
        assert!(r.done() && r.word().is_none());
        assert_eq!(r.taps, [0.5, 0.9, 1.6, 2.0]);
    }

    #[test]
    fn time_is_counted_from_the_moment_the_voice_is_really_heard() {
        let t = Instant::now();
        let mut r = Run::new("un deux", Some(t + ms(1000)));
        assert_eq!(r.now(None, t), Now::Soon(1.0));
        r.called = Some(t + ms(1000));
        // La carte son met 300 ms à s'ouvrir.
        assert_eq!(r.now(None, t + ms(1200)), Now::Soon(0.0));
        assert_eq!(r.now(Some(t + ms(1300)), t + ms(1800)), Now::At(0.5));
        // Sans carte son, on continue quand même.
        assert_eq!(r.now(None, t + ms(4000)), Now::At(3.0));
    }

    #[test]
    fn without_a_recording_the_first_word_starts_the_clock() {
        let t = Instant::now();
        let mut r = Run::new("un deux trois", None);
        assert_eq!(r.now(None, t + ms(5000)), Now::At(0.0));
        r.tap(r.now(None, t + ms(5000)), t + ms(5000));
        let at = t + ms(5400);
        r.tap(r.now(None, at), at);
        assert!((r.taps[1] - 0.4).abs() < 1e-6 && r.taps[0] == 0.0);
        finish_early(&mut r);
        assert!(r.done() && r.taps[2].is_nan());
    }

    #[test]
    fn heard_words_write_the_phrase_then_find_their_place() {
        let said = ["Chaque", "jour", "compte.", "Avance", "encore."];
        let one = |(i, w): (usize, &&str)| Heard { text: w.to_string(), from: i as f64, to: i as f64 + 0.5 };
        let mut s = State { heard: Some(said.iter().enumerate().map(one).collect()), ..State::default() };
        assert!(s.heard(Then::Write).is_none() && s.notice.is_none());
        assert_eq!(s.text, "Chaque jour compte.\nAvance encore.");
        assert_eq!(s.heard(Then::Place), Some(vec![0.0, 1.0, 2.0, 3.0, 4.0]));
        // Une petite correction ne gêne pas ; une autre phrase, si.
        s.text = "Chaque jour compte !\nAvance toujours.".into();
        assert_eq!(s.heard(Then::Place).map(|t| t.len()), Some(5));
        s.text = "Rien à voir avec cela du tout".into();
        assert!(s.heard(Then::Place).is_none() && s.notice.is_some());
        s.heard = Some(Vec::new());
        s.notice = None;
        assert!(s.heard(Then::Write).is_none() && s.notice.is_some());
    }

    #[test]
    fn a_key_held_down_counts_once() {
        let key = |key, pressed, repeat| Event::Key { key, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE };
        let mut e = vec![
            key(Key::Space, true, false),
            Event::Text(" ".into()),
            key(Key::Space, true, true),
            key(Key::Space, false, false),
            key(Key::Enter, true, false),
            key(Key::Escape, true, false),
        ];
        assert_eq!(presses(&mut e), 2);
        assert_eq!(e, [key(Key::Escape, true, false)]);
    }

    #[test]
    fn the_hint_tells_what_will_happen_to_the_scenes() {
        assert_eq!(plan(0, 6), "Une ligne par scène.");
        assert_eq!(plan(6, 6), "6 lignes, une par scène.");
        assert_eq!(plan(1, 1), "1 ligne, une par scène.");
        assert_eq!(plan(8, 6), "8 lignes. 2 scènes seront ajoutées.");
        assert_eq!(plan(5, 6), "5 lignes. Une scène sera retirée.");
    }
}
