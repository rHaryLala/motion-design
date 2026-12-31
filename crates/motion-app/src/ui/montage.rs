//! « Montage automatique » : des vidéos, une musique, un titre, et Hetsika monte le film sur les temps.

use super::inspector::label;
use crate::app::{App, Dialog, FileMsg, gather, is_photo, is_sound, is_video, open_image, read_media};
use crate::doc::Media;
use crate::mine;
use crate::theme::*;
use eframe::egui::*;
use motion_core::cut::{Brain, Net};
use motion_core::montage::{Film, Seen, Wish, build, look};
use motion_core::{Aspect, Audio, Color, Project};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Au-delà, un film d'une minute ne les montrerait pas toutes.
const MANY: usize = 60;
/// Vidéos regardées en même temps.
const HANDS: usize = 2;
/// Taille des vignettes, en pixels.
const TILE: [usize; 2] = [192, 128];
const PHOTO: u32 = 2400;

/// Couleurs du titre. Pas de blanc : c'est la couleur que prennent les lettres en s'allumant.
const COLORS: [(u32, &str); 7] = [
    (0xE01B24, "Rouge"),
    (0xFF7A1A, "Orange"),
    (0xFFC400, "Jaune"),
    (0x1FA85B, "Vert"),
    (0x1D4ED8, "Bleu"),
    (0x7A3FF2, "Violet"),
    (0x14161C, "Noir"),
];

pub enum Msg {
    Chosen(Vec<PathBuf>),
    Tile(u64, ColorImage),
    Seen(u64, Result<Box<Seen>, String>),
    Music(u64, Result<Arc<Audio>, String>),
    Done(u64, Option<Box<Project>>),
}

enum Step {
    Wait,
    Good(Box<Seen>),
    Bad(String),
}

struct Clip {
    key: u64,
    name: String,
    path: PathBuf,
    tex: Option<TextureHandle>,
    step: Step,
}

/// Le travail en arrière-plan. Fermer la fenêtre l'arrête.
#[derive(Default)]
struct Work {
    todo: Mutex<VecDeque<(u64, PathBuf)>>,
    hands: AtomicUsize,
    stop: AtomicBool,
}

pub struct State {
    key: u64,
    clips: Vec<Clip>,
    music: Option<Arc<Audio>>,
    /// Une musique est en train d'être lue.
    reading: bool,
    line: String,
    title: String,
    color: Color,
    secs: f64,
    brisk: bool,
    aspect: Aspect,
    /// « Créer » a été demandé : le film se monte dès que tout est vu.
    wanted: bool,
    /// Le film est en train de se monter.
    making: bool,
    notice: Option<String>,
    work: Arc<Work>,
}

impl Drop for State {
    fn drop(&mut self) {
        self.work.stop.store(true, Ordering::Relaxed);
    }
}

fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl State {
    fn new(aspect: Aspect) -> State {
        State {
            key: fresh(),
            clips: Vec::new(),
            music: None,
            reading: false,
            line: String::new(),
            title: String::new(),
            color: Color::hex(COLORS[0].0),
            secs: 15.0,
            brisk: true,
            aspect,
            wanted: false,
            making: false,
            notice: None,
            work: Arc::default(),
        }
    }

    /// Clips déjà regardés, et leur nombre total.
    fn count(&self) -> (usize, usize) {
        (self.clips.iter().filter(|c| !matches!(c.step, Step::Wait)).count(), self.clips.len())
    }

    fn ready(&self) -> bool {
        self.count().0 == self.clips.len() && !self.reading
    }

    fn wish(&self) -> Wish {
        Wish { line: self.line.trim().into(), title: self.title.trim().into(), color: self.color, secs: self.secs, brisk: self.brisk, aspect: self.aspect }
    }
}

pub fn open(app: &mut App) {
    app.player.hush();
    app.montage = Some(State::new(app.home.aspect));
    app.dialog = Dialog::Montage;
}

fn close(app: &mut App) {
    app.player.hush();
    app.montage = None;
    app.dialog = Dialog::None;
}

/// Ajoute des fichiers choisis ou lâchés : vidéos, photos, dossiers, et la musique.
pub fn add(app: &mut App, files: &[PathBuf]) {
    let Some(s) = &mut app.montage else { return };
    let (mut fresh_ones, mut full) = (Vec::new(), false);
    let mut song = None;
    for p in gather(files) {
        if is_sound(&p) {
            song = Some(p);
        } else if (is_video(&p) || is_photo(&p)) && !s.clips.iter().any(|c| c.path == p) {
            if s.clips.len() >= MANY {
                full = true;
                continue;
            }
            let key = fresh();
            let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            s.clips.push(Clip { key, name, path: p.clone(), tex: None, step: Step::Wait });
            fresh_ones.push((key, p));
        }
    }
    s.notice = full.then(|| format!("Les {MANY} premières suffisent : les autres ne sont pas prises."));
    let work = s.work.clone();
    let n = fresh_ones.len();
    work.todo.lock().unwrap_or_else(|e| e.into_inner()).extend(fresh_ones);
    if let Some(p) = song {
        s.reading = true;
        let key = s.key;
        app.in_background(move |tx| _ = tx.send(FileMsg::Montage(Msg::Music(key, mine::read(&p)))));
    }
    // Deux à la fois : une vidéo 4K occupe déjà plusieurs cœurs.
    for _ in 0..n.min(HANDS) {
        let (work, ctx) = (work.clone(), app.ctx.clone());
        app.in_background(move |tx| {
            if work.hands.fetch_add(1, Ordering::AcqRel) < HANDS {
                toil(&work, tx, &ctx);
            }
            work.hands.fetch_sub(1, Ordering::AcqRel);
        });
    }
}

/// Regarde les fichiers l'un après l'autre, tant qu'il en reste.
fn toil(work: &Work, tx: &Sender<FileMsg>, ctx: &Context) {
    let go = || !work.stop.load(Ordering::Relaxed);
    let brain = Brain::load(Net::Person).ok();
    let next = || work.todo.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
    while let Some((key, p)) = next().filter(|_| go()) {
        let say = |m| {
            _ = tx.send(FileMsg::Montage(m));
            ctx.request_repaint();
        };
        // Un fichier abîmé ne doit pas laisser la fenêtre attendre pour toujours.
        let one = std::panic::AssertUnwindSafe(|| {
            let film = read(&p)?;
            let first = match &film {
                Film::Video(v) => v.poster().cloned(),
                Film::Photo(a) => Some(a.clone()),
            };
            if let Some(a) = first {
                say(Msg::Tile(key, tile(&a.image)));
            }
            look(&film, brain.as_ref(), &go).map(Box::new).ok_or_else(|| "Cette vidéo n'a pas pu être regardée".into())
        });
        let r = std::panic::catch_unwind(one).unwrap_or_else(|_| Err("Ce fichier n'a pas pu être lu".into()));
        say(Msg::Seen(key, r));
    }
}

fn read(p: &Path) -> Result<Film, String> {
    if is_photo(p) {
        return open_image(p).map(|a| Film::Photo(Arc::new(a.lighter(PHOTO))));
    }
    read_media(p).map(|m| match m {
        Media::Video(v) => Film::Video(v),
        Media::Image(a) => Film::Photo(a),
    })
}

/// Une image réduite, recadrée pour remplir sa vignette.
fn tile(pm: &motion_core::tiny_skia::Pixmap) -> ColorImage {
    let [tw, th] = TILE;
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let k = (w / tw as f32).min(h / th as f32);
    let (x0, y0) = ((w - tw as f32 * k) / 2.0, (h - th as f32 * k) / 2.0);
    let at = |x: f32, y: f32| {
        let q = pm.pixel((x.max(0.0) as u32).min(pm.width() - 1), (y.max(0.0) as u32).min(pm.height() - 1)).unwrap();
        [q.red() as u32, q.green() as u32, q.blue() as u32]
    };
    let mut out = Vec::with_capacity(tw * th);
    for y in 0..th {
        for x in 0..tw {
            let mut sum = [0u32; 3];
            for i in 0..16 {
                let (dx, dy) = ((i % 4) as f32 / 4.0 + 0.125, (i / 4) as f32 / 4.0 + 0.125);
                let c = at(x0 + (x as f32 + dx) * k, y0 + (y as f32 + dy) * k);
                (0..3).for_each(|i| sum[i] += c[i]);
            }
            out.push(Color32::from_rgb((sum[0] / 16) as u8, (sum[1] / 16) as u8, (sum[2] / 16) as u8));
        }
    }
    ColorImage::new(TILE, out)
}

/// Ce que l'arrière-plan vient de finir. Une fenêtre refermée entre-temps n'en veut plus.
pub fn hear(app: &mut App, m: Msg) {
    if let Msg::Chosen(list) = m {
        return add(app, &list);
    }
    let ctx = app.ctx.clone();
    let Some(s) = &mut app.montage else { return };
    match m {
        Msg::Chosen(_) => {}
        Msg::Tile(key, image) => {
            if let Some(c) = s.clips.iter_mut().find(|c| c.key == key) {
                c.tex = Some(ctx.load_texture(format!("montage:{key}"), image, TextureOptions::LINEAR));
            }
        }
        Msg::Seen(key, r) => {
            if let Some(c) = s.clips.iter_mut().find(|c| c.key == key) {
                c.step = match r {
                    Ok(seen) => Step::Good(seen),
                    Err(e) => Step::Bad(e),
                };
            }
        }
        Msg::Music(key, r) if key == s.key => {
            s.reading = false;
            match r {
                Ok(a) => s.music = Some(a),
                Err(e) => s.notice = Some(e),
            }
        }
        Msg::Done(key, r) if key == s.key => {
            s.making = false;
            match r {
                Some(p) => finish(app, *p),
                None => s.notice = Some("Aucun de ces fichiers ne peut être monté.".into()),
            }
        }
        Msg::Music(..) | Msg::Done(..) => {}
    }
}

fn finish(app: &mut App, p: Project) {
    app.player.hush();
    let short = app.montage.as_ref().is_some_and(|s| p.duration() < s.secs * 0.8);
    app.start(p, None);
    app.seek(0.0);
    app.toggle_play();
    app.say(match short {
        true => format!("Ton film dure {:.0} s : avec plus de vidéos, il serait plus long. Tout se change dans la timeline.", app.doc.project.duration()),
        false => "Ton film est monté. Tout se change dans la timeline : les plans, les coupes, le titre.".into(),
    });
}

/// Monte le film, une fois tout regardé.
fn make(app: &mut App) {
    let Some(s) = &mut app.montage else { return };
    let take = |c: &mut Clip| match &c.step {
        Step::Good(seen) => Some((**seen).clone()),
        _ => None,
    };
    let seen: Vec<Seen> = s.clips.iter_mut().filter_map(take).collect();
    (s.wanted, s.making) = (false, true);
    let (key, music, wish) = (s.key, s.music.clone(), s.wish());
    app.in_background(move |tx| {
        let work = std::panic::AssertUnwindSafe(|| build(&seen, music.as_ref(), &wish).map(Box::new));
        _ = tx.send(FileMsg::Montage(Msg::Done(key, std::panic::catch_unwind(work).unwrap_or(None))));
    });
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.montage.take() else {
        app.dialog = Dialog::None;
        return;
    };
    if s.wanted && s.ready() && !s.making {
        app.montage = Some(s);
        make(app);
        let Some(back) = app.montage.take() else { return };
        s = back;
    }
    let busy = s.wanted || s.making;
    let mut done = false;
    let tall = (ctx.content_rect().height() - 120.0).max(260.0);
    Modal::new(Id::unique("montage")).frame(modal()).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.horizontal(|ui| {
            ui.label(strong("Montage automatique", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| done |= icon_button(ui, Icon::Close, "Fermer (Échap)").clicked());
        });
        ui.label(weak("Hetsika choisit un passage net dans chaque vidéo et coupe sur les temps de ta musique. Ensuite, tout se modifie."));
        ui.add_space(6.0);
        ScrollArea::vertical().max_height(tall - 130.0).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                clips(app, ui, &mut s);
                ui.add_space(8.0);
                song(app, ui, &mut s);
                ui.add_space(8.0);
                wishes(ui, &mut s);
            });
        });
        ui.add_space(8.0);
        if let Some(n) = &s.notice {
            ui.add(Label::new(RichText::new(n).color(REC)).wrap());
        }
        foot(ui, &mut s, &mut done);
    });
    // Échap ne referme pas la fenêtre pendant qu'on écrit : il quitte d'abord le champ.
    let out = ctx.input(|i| i.key_pressed(Key::Escape)) && !ctx.egui_wants_keyboard_input();
    app.montage = Some(s);
    if done || out {
        close(app);
    }
}

fn clips(app: &mut App, ui: &mut Ui, s: &mut State) {
    ui.label(strong("Tes vidéos et tes photos", 13.5));
    let size = vec2(TILE[0] as f32 / 2.0, TILE[1] as f32 / 2.0);
    let mut gone = None;
    let rows = if s.clips.len() > 17 { 3.4 } else { 3.0 };
    ScrollArea::vertical().id_salt("clips").max_height((size.y + 8.0) * rows).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for (i, c) in s.clips.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                let p = ui.painter();
                p.rect_filled(r, 6, CARD);
                if let Some(t) = &c.tex {
                    p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                match &c.step {
                    Step::Wait => {
                        p.rect_filled(r, 6, Color32::from_black_alpha(130));
                        Spinner::new().size(18.0).color(LIME).paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(18.0)));
                    }
                    Step::Bad(_) => {
                        p.rect_filled(r, 6, Color32::from_black_alpha(170));
                        p.text(r.center(), Align2::CENTER_CENTER, "Illisible", FontId::proportional(12.0), REC);
                    }
                    Step::Good(_) => {}
                }
                if resp.hovered() {
                    let b = Rect::from_min_size(pos2(r.right() - 22.0, r.top() + 2.0), Vec2::splat(20.0));
                    ui.painter().rect_filled(b, 5, Color32::from_black_alpha(190));
                    icon(ui.painter(), b.shrink(3.0), Icon::Close, Color32::WHITE);
                }
                super::home::round_corners(ui.painter(), r, 6.0, PANEL);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Retirer {}", c.name)));
                let tip = match &c.step {
                    Step::Bad(e) => format!("{e}\nClique pour la retirer"),
                    _ => format!("{}\nClique pour la retirer", c.name),
                };
                if resp.on_hover_text(tip).clicked() {
                    gone = Some(i);
                }
            }
            let wide = if s.clips.is_empty() { vec2(ui.available_width(), 92.0) } else { size };
            let (r, resp) = ui.allocate_exact_size(wide, Sense::click());
            let c = if resp.hovered() { LIME } else { WEAK };
            ui.painter().rect_stroke(r, 6, Stroke::new(1.5, if resp.hovered() { LIME } else { LINE }), StrokeKind::Inside);
            if s.clips.is_empty() {
                icon(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 16.0), Vec2::splat(24.0)), Icon::Film, LIME);
                ui.painter().text(r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "Dépose tes vidéos ici, ou clique pour les choisir", FontId::new(13.5, bold()), TEXT);
            } else {
                icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(22.0)), Icon::Plus, c);
            }
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Ajouter des vidéos et des photos"));
            if resp.on_hover_text("Ajouter des vidéos et des photos").clicked() {
                app.ask_montage(false);
            }
        });
    });
    if let Some(i) = gone {
        let c = s.clips.remove(i);
        s.work.todo.lock().unwrap_or_else(|e| e.into_inner()).retain(|t| t.0 != c.key);
    }
}

fn song(app: &mut App, ui: &mut Ui, s: &mut State) {
    ui.horizontal(|ui| {
        label(ui, "Musique", 92.0);
        if s.reading {
            ui.add(Spinner::new().size(16.0).color(LIME));
            ui.label("Lecture de la musique…");
            return;
        }
        let mut off = false;
        if let Some(a) = &s.music {
            let mins = a.duration() as u64;
            let name = format!("{}  ({}:{:02})", a.name, mins / 60, mins % 60);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                off = icon_button(ui, Icon::Close, "Retirer la musique").clicked();
                if ui.button("Changer…").clicked() {
                    app.ask_montage(true);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(name).truncate()));
            });
        } else {
            if ui.add(Button::new("Choisir une musique…").min_size(vec2(180.0, 28.0))).clicked() {
                app.ask_montage(true);
            }
            ui.label(weak("Sans musique, les plans se suivent à un rythme régulier.").size(12.0));
        }
        if off {
            s.music = None;
        }
    });
}

fn wishes(ui: &mut Ui, s: &mut State) {
    let field = |ui: &mut Ui, name: &str, v: &mut String, hint: &str| {
        ui.horizontal(|ui| {
            label(ui, name, 92.0);
            let e = TextEdit::singleline(v).hint_text(hint).char_limit(40).desired_width(ui.available_width() - 8.0);
            let r = ui.add(e);
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, name));
        });
    };
    field(ui, "Petite ligne", &mut s.line, "par exemple : Un samedi au");
    field(ui, "Titre", &mut s.title, "par exemple : Campus");
    ui.horizontal(|ui| {
        label(ui, "Couleur", 92.0);
        for (c, name) in COLORS {
            let c = Color::hex(c);
            if color_dot(ui, c, name, s.color == c) {
                s.color = c;
            }
        }
    });
    row(ui, "Format", |ui| segmented(ui, &mut s.aspect, &[(Aspect::Tall, "Vertical"), (Aspect::Square, "Carré"), (Aspect::Wide, "Horizontal")]));
    row(ui, "Durée", |ui| segmented(ui, &mut s.secs, &[(15.0, "15 s"), (30.0, "30 s"), (60.0, "60 s")]));
    row(ui, "Rythme", |ui| segmented(ui, &mut s.brisk, &[(true, "Vif"), (false, "Posé")]));
}

fn row(ui: &mut Ui, name: &str, f: impl FnOnce(&mut Ui) -> bool) {
    ui.horizontal(|ui| {
        label(ui, name, 92.0);
        ui.vertical(|ui| f(ui));
    });
}

fn foot(ui: &mut Ui, s: &mut State, done: &mut bool) {
    let (seen, all) = s.count();
    ui.horizontal(|ui| {
        let good = s.clips.iter().any(|c| !matches!(c.step, Step::Bad(_)));
        if s.wanted || s.making {
            ui.add(Spinner::new().size(18.0).color(LIME));
            ui.label(if seen < all { format!("Je regarde tes vidéos : {seen} sur {all}") } else { "Je monte ton film…".into() });
            if s.wanted && ui.button("Attendre, je change quelque chose").clicked() {
                s.wanted = false;
            }
            return;
        }
        if ui.add_enabled_ui(good, |ui| primary(ui, "Créer le montage", 36.0)).inner.clicked() {
            (s.wanted, s.notice) = (true, None);
            ui.ctx().request_repaint();
        }
        *done |= ui.add(Button::new("Annuler").min_size(vec2(0.0, 36.0))).clicked();
        if seen < all {
            ui.label(weak(format!("{seen} sur {all} déjà regardées. Tu peux écrire ton titre en attendant.")).size(12.0));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use motion_core::{Kind, Tuck};
    use std::time::{Duration, Instant};

    /// Attend que l'arrière-plan ait fini, en dessinant la fenêtre comme d'habitude.
    fn wait(m: &mut Monkey, done: impl Fn(&App) -> bool) {
        let from = Instant::now();
        while !done(&m.app) {
            assert!(from.elapsed() < Duration::from_secs(90), "trop long");
            m.show(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    #[test]
    fn dropped_files_become_a_film() {
        let mut m = Monkey::new(6);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core");
        let pictures = root.join("assets/pictures");
        let files = ["baobabs.jpg", "chemin.jpg", "eglise.jpg"].map(|n| pictures.join(n));
        open(&mut m.app);
        m.app.montage.as_mut().unwrap().aspect = Aspect::Square;
        let mut all = files.to_vec();
        all.push(root.join("tests/videos/images-b.mp4"));
        // Le même fichier deux fois ne compte qu'une, et un fichier abîmé ne bloque rien.
        all.push(files[0].clone());
        let broken = crate::app::data_dir().unwrap().join("abîmée.mp4");
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::write(&broken, b"rien").unwrap();
        all.push(broken);
        add(&mut m.app, &all);
        assert_eq!(m.app.montage.as_ref().unwrap().count(), (0, 5));
        let s = m.app.montage.as_mut().unwrap();
        (s.line, s.title, s.wanted) = ("Une sortie à".into(), "Morondava".into(), true);
        wait(&mut m, |a| a.montage.is_none());
        let p = &m.app.doc.project;
        assert!(m.app.montage.is_none() && m.app.dialog == Dialog::None && (p.width, p.height) == (1080, 1080));
        let title = p.layers().find(|l| l.text().is_some_and(|t| t.text == "MORONDAVA")).unwrap();
        assert!(title.tuck == Some(Tuck::Sky) && title.repeat.is_some());
        assert!(p.layers().filter(|l| matches!(l.kind, Kind::Image(_))).count() > 4);
        assert!((6.0..16.5).contains(&p.duration()), "{}", p.duration());
    }

    #[test]
    fn a_closed_window_forgets_what_was_being_read() {
        let mut m = Monkey::new(7);
        open(&mut m.app);
        let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/assets/pictures/campus.jpg");
        add(&mut m.app, std::slice::from_ref(&photo));
        let work = m.app.montage.as_ref().unwrap().work.clone();
        close(&mut m.app);
        assert!(work.stop.load(Ordering::Relaxed));
        let from = Instant::now();
        while work.hands.load(Ordering::Relaxed) > 0 && from.elapsed() < Duration::from_secs(60) {
            m.show(vec![], Modifiers::NONE);
        }
        (0..5).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.montage.is_none() && m.app.dialog == Dialog::None);
    }
}
