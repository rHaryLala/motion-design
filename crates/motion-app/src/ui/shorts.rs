//! « Shorts automatiques » : Hetsika cherche les passages forts d'une longue vidéo, et chacun devient une vidéo
//! verticale à ouvrir ou à exporter.

use super::ai::{Go, Trip, steps};
use super::captions::progress;
use crate::app::{App, Dialog, FileMsg, file_name, is_sound, read_media};
use crate::doc::Media;
use crate::keep::folder;
use crate::mine;
use crate::theme::*;
use crate::ui::export::free_path;
use crate::words::span;
use eframe::egui::*;
use motion_core::dress::title_of;
use motion_core::shorts::{self, Clip, LENGTHS};
use motion_core::video::EXTENSIONS;
use motion_core::{Aspect, Audio, Project, Script, Sound, Source, Video};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Une longue prise de parole choisie depuis l'accueil.
pub enum Long {
    Film(Arc<Video>),
    Voice(Arc<Audio>),
}

pub enum Msg {
    Long(String, Result<Long, String>),
    Found(u64, Result<Vec<Item>, String>),
    /// Le logo de l'habillage.
    Logo(Result<Arc<motion_core::Asset>, String>),
}

/// Un short proposé.
pub struct Item {
    pub clip: Clip,
    /// Sans habillage.
    bare: Arc<Project>,
    /// Tel qu'il se publiera.
    pub project: Arc<Project>,
    title: String,
    /// Le réglage de l'habillage et le titre qu'il porte déjà. Rien : il est encore nu.
    worn: Option<(u64, String)>,
    /// Change avec son image.
    look: u64,
    /// L'instant à montrer sur sa vignette.
    pose: f64,
    on: bool,
}

/// Ce qu'on a demandé. Une autre demande fait chercher de nouveau.
#[derive(Clone)]
struct Query {
    of: Source,
    length: usize,
    /// À la voix seule, pour une langue que l'écoute n'écrit pas.
    ear: bool,
    /// Ce qu'une IA a répondu, quand c'est elle qui choisit.
    said: Option<Arc<str>>,
    script: Option<Arc<Script>>,
    parts: Vec<[f64; 2]>,
}

impl Query {
    fn same(&self, o: &Query) -> bool {
        let known = match (&self.script, &o.script) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        known && (self.of, self.length, self.ear, &self.said) == (o.of, o.length, o.ear, &o.said) && self.parts == o.parts
    }
}

enum Step {
    Wait,
    /// Le numéro de la recherche en cours.
    Search(u64),
    Done(u64, Vec<Item>),
    Bad(String),
}

pub struct State {
    of: Option<Source>,
    length: usize,
    ear: bool,
    /// Une IA en ligne choisit, et ce qu'elle a répondu.
    ai: bool,
    said: Option<Arc<str>>,
    trip: Trip,
    /// Écouter et chercher sans attendre un clic.
    go: bool,
    asked: Option<Query>,
    step: Step,
    /// Celui qu'on fait entendre.
    playing: Option<usize>,
    /// Les réglages de l'habillage, à la place de la liste.
    dressing: bool,
}

impl Item {
    /// Prend les derniers réglages et le dernier titre.
    fn wear(&mut self, d: &super::dress::State, n: usize) {
        let want = (d.turn, self.title.clone());
        if self.worn.as_ref() == Some(&want) {
            return;
        }
        self.project = d.on(&self.bare, &self.title);
        // Le fichier porte le titre qu'on a écrit.
        if d.on && self.title != title_of(&self.clip.hook) {
            let named = Clip { hook: self.title.clone(), ..self.clip.clone() };
            Arc::make_mut(&mut self.project).name = shorts::name_of(&named, n);
        }
        (self.worn, self.look) = (Some(want), fresh());
        let all = self.project.subtitles();
        // Quand le bandeau est en place, et que les premiers mots sont tous là.
        let s = all.iter().find(|s| !d.on || s.start > 3.4).or(all.first());
        self.pose = s.map_or(if d.on { 4.5 } else { 0.5 }, |s| s.start + (s.end - s.start) * 0.8).min(self.bare.duration() * 0.9);
    }
}

const TILE: Vec2 = vec2(63.0, 112.0);

fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Ouvre la fenêtre sur cette voix, ou sur la première du projet.
pub fn open(app: &mut App, of: Option<Source>, go: bool) {
    app.outside();
    app.play = None;
    app.shorts = Some(State { of, length: 1, ear: false, ai: false, said: None, trip: Trip::default(), go, asked: None, step: Step::Wait, playing: None, dressing: false });
    app.dialog = Dialog::Shorts;
}

fn close(app: &mut App) {
    hush(app);
    app.dress.keep();
    app.shorts = None;
    app.dialog = Dialog::None;
}

fn hush(app: &mut App) {
    if app.shorts.as_mut().and_then(|s| s.playing.take()).is_some()
        && let Some(back) = app.play.take().and_then(|p| p.back)
    {
        app.seek(back);
    }
}

/// Choisit la longue vidéo, depuis l'accueil.
pub fn choose(app: &mut App) {
    app.ask(|d, tx| {
        let sounds = ["mp3", "wav", "m4a", "aac", "ogg", "flac"];
        let d = d.set_title("Choisir une longue vidéo, ou un enregistrement").add_filter("Vidéos et sons", &[&EXTENSIONS[..], &sounds[..]].concat());
        if let Some(p) = d.pick_file() {
            let name = p.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            _ = tx.send(FileMsg::Shorts(Msg::Long(name, read(&p))));
        }
    });
}

fn read(p: &std::path::Path) -> Result<Long, String> {
    if is_sound(p) {
        return mine::read(p).map(Long::Voice);
    }
    match read_media(p)? {
        Media::Video(v) => Ok(Long::Film(v)),
        Media::Image(_) => Err("C'est une image : choisis une vidéo où quelqu'un parle".into()),
    }
}

pub fn hear(app: &mut App, m: Msg) {
    match m {
        Msg::Long(_, Err(e)) | Msg::Logo(Err(e)) => app.fail(e),
        Msg::Logo(Ok(a)) => app.dress.set_logo(a),
        Msg::Long(name, Ok(l)) => begin(app, name, l),
        Msg::Found(key, r) => {
            let Some(s) = app.shorts.as_mut().filter(|s| matches!(s.step, Step::Search(k) if k == key)) else { return };
            s.step = match r {
                Ok(list) => Step::Done(key, list),
                // On peut recoller tout de suite une autre réponse.
                Err(e) if s.ai => {
                    (s.said, s.asked, s.trip.wrong) = (None, None, Some(e));
                    Step::Wait
                }
                Err(e) => Step::Bad(e),
            };
        }
    }
}

/// Un projet neuf avec cette vidéo, et la recherche commence.
fn begin(app: &mut App, name: String, l: Long) {
    if app.unsettled() && !app.write_now() {
        return;
    }
    let shape = match &l {
        Long::Film(v) if v.height as f32 > v.width as f32 * 1.1 => Aspect::Tall,
        Long::Film(v) if v.width as f32 <= v.height as f32 * 1.1 => Aspect::Square,
        _ => Aspect::Wide,
    };
    let mut p = Project::fresh(shape);
    p.name = name;
    if let Long::Voice(a) = &l {
        let asset = p.keep_audio(a.clone());
        let id = p.new_id();
        let mut s = Sound::new(id, asset, a, 0.0);
        s.voice = true;
        p.sounds.push(s);
        p.fit_length();
    }
    app.start(p, None);
    if let Long::Film(v) = l {
        app.add(Media::Video(v), None, None);
    }
    app.doc.sel = None;
    app.library.tab = super::library::Tab::Words;
    open(app, None, true);
}

fn search(app: &mut App, q: Query) {
    let key = fresh();
    let p = app.doc.project.clone();
    if let Some(s) = &mut app.shorts {
        (s.step, s.asked, s.playing) = (Step::Search(key), Some(q.clone()), None);
    }
    app.in_background(move |tx| {
        let work = std::panic::AssertUnwindSafe(|| find(&p, &q));
        let r = std::panic::catch_unwind(work).unwrap_or_else(|_| Err("La recherche s'est arrêtée toute seule. Réessaie.".into()));
        _ = tx.send(FileMsg::Shorts(Msg::Found(key, r)));
    });
}

fn find(whole: &Project, q: &Query) -> Result<Vec<Item>, String> {
    let mut p = whole;
    let mut mended;
    let sound = match q.of {
        Source::Sound(id) => p.audios.get(&id).cloned(),
        Source::Video(id) => p.videos.get(&id).and_then(|v| v.sound().cloned()),
    };
    let a = sound.ok_or("Le son de cette vidéo ne se lit pas")?;
    let secs = LENGTHS[q.length].0;
    let list = match &q.script {
        Some(s) if !q.ear => {
            let here = p.script_times(q.of, s);
            let keep = |i: usize| here[i].is_some();
            match &q.said {
                Some(said) => {
                    let (list, fixes) = shorts::answer(q.of, s, &a, said, &keep)?;
                    // Les shorts prennent les bons mots ; la vidéo d'origine reste comme elle est.
                    mended = p.clone();
                    mended.correct(&fixes);
                    p = &mended;
                    list
                }
                None => shorts::find(s, &a, secs, &keep),
            }
        }
        _ => shorts::find_by_ear(&a, secs, &q.parts),
    };
    let item = |(i, clip): (usize, Clip)| {
        let made = p.short(q.of, &clip, &shorts::name_of(&clip, i + 1))?;
        let (bare, title) = (Arc::new(made), title_of(&clip.hook));
        Some(Item { clip, project: bare.clone(), bare, title, worn: None, look: fresh(), pose: 0.5, on: true })
    };
    Ok(list.into_iter().enumerate().filter_map(item).collect())
}

/// « 12:35 ».
fn clock(t: f64) -> String {
    let t = t.max(0.0) as u32;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

enum Act {
    Play(usize),
    Open(usize),
    Export,
    Listen,
    Ask,
    Again,
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.shorts.take().filter(|_| app.open) else {
        app.dialog = Dialog::None;
        return;
    };
    let voices = app.speakers();
    let of = s.of.filter(|of| voices.iter().any(|v| v.of == *of)).or(voices.first().map(|v| v.of));
    s.of = of;
    if app.play.is_none() {
        s.playing = None;
    }
    let script = of.and_then(|of| app.doc.project.whole_script(of)).cloned();
    let query = of.map(|of| Query { of, length: s.length, ear: s.ear, said: s.said.clone().filter(|_| s.ai && !s.ear), script: script.clone().filter(|_| !s.ear), parts: app.doc.project.heard_parts(of) });
    let able = s.ear || script.is_some();
    let by_ai = s.ai && !s.ear;
    let listening = app.listening.is_some();
    let stale = query.as_ref().is_some_and(|q| !s.asked.as_ref().is_some_and(|a| a.same(q)));
    app.shorts = Some(s);
    if let Some(q) = query.filter(|q| able && stale && (!by_ai || q.said.is_some())) {
        hush(app);
        search(app, q);
    }
    let Some(mut s) = app.shorts.take() else { return };
    // Pendant qu'on écrit, l'habillage attend la fin du geste.
    let typing = ctx.egui_wants_keyboard_input();
    let still = ctx.input(|i| !i.pointer.any_down() && !i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Key { .. } | Event::Paste(_))));
    let now = ctx.input(|i| i.time);
    let rest = Id::unique("habillage en attente");
    if !still {
        ctx.data_mut(|d| d.insert_temp(rest, now));
        ctx.request_repaint_after(std::time::Duration::from_millis(350));
    }
    let calm = ctx.data(|d| d.get_temp::<f64>(rest)).is_none_or(|t| now - t > 0.3);
    if let Step::Done(_, list) = &mut s.step
        && (calm || !typing)
    {
        list.iter_mut().enumerate().for_each(|(n, i)| i.wear(&app.dress, n + 1));
    }
    let (mut act, mut done, mut stop) = (None, false, false);
    let length = s.length;
    if s.go && !able && !listening {
        act = Some(Act::Listen);
    }
    s.go = false;
    let tall = (ctx.content_rect().height() - 120.0).max(260.0);
    let name = of.and_then(|of| voices.iter().find(|v| v.of == of)).map_or(String::new(), |v| v.name.clone());
    Modal::new(Id::unique("shorts")).frame(modal()).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.horizontal(|ui| {
            ui.label(strong("Shorts automatiques", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| done |= icon_button(ui, Icon::Close, "Fermer (Échap)").clicked());
        });
        if voices.is_empty() {
            ui.label(weak("Pose d'abord une vidéo où quelqu'un parle."));
            return;
        }
        ui.add(Label::new(weak("Hetsika cherche les passages qui marquent, et chacun devient une vidéo verticale : cadrée sur la personne, sans longs silences, avec ses sous-titres.")).wrap());
        ui.add_space(6.0);
        if voices.len() > 1 {
            ComboBox::from_id_salt("voix des shorts").width(ui.available_width() - 8.0).truncate().selected_text(name.clone()).show_ui(ui, |ui| {
                voices.iter().for_each(|v| _ = ui.selectable_value(&mut s.of, Some(v.of), &v.name));
            });
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ui.label(weak("Durée de chaque short"));
                let names: Vec<(usize, &str)> = LENGTHS.iter().enumerate().map(|(i, l)| (i, l.1)).collect();
                segmented(ui, &mut s.length, &names);
            });
            ui.vertical(|ui| {
                ui.label(weak("Langue parlée"));
                segmented(ui, &mut s.ear, &[(false, "Français, anglais"), (true, "Malgache, autre")]);
            });
        });
        ui.add_space(6.0);
        if !s.ear {
            let who = [(false, "Hetsika choisit, hors ligne"), (true, "Une IA en ligne choisit, d'après le sens")];
            if segmented(ui, &mut s.ai, &who) {
                (s.said, s.trip, s.asked, s.step) = (None, Trip::default(), None, Step::Wait);
                stop = true;
            }
            ui.add_space(6.0);
        } else {
            ui.add(Label::new(weak("Hetsika ne sait pas encore écrire cette langue : il choisit d'après la voix et les silences. Écoute chaque passage avant de publier ; ces shorts n'ont pas de sous-titres.").size(12.0)).wrap());
        }
        ui.horizontal(|ui| {
            let mut on = app.dress.on;
            if tick(ui, &mut on, "Habillage").on_hover_text("Un grand titre au début, un bandeau avec le logo et les noms, et une fin. Réglé une fois pour tous tes shorts.").changed() {
                app.dress.switch(on);
            }
            if on && !s.dressing && ui.button("Régler…").clicked() {
                s.dressing = true;
            }
            s.dressing &= on;
            if on {
                let names = [app.dress.dress.house.trim(), app.dress.dress.speaker.trim()].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join("  ·  ");
                ui.add(Label::new(weak(names).size(12.0)).truncate());
            }
        });
        ui.add_space(6.0);
        // Toujours la même hauteur : la fenêtre ne saute pas quand la liste change.
        let high = (tall - 260.0).clamp(150.0, 430.0);
        ui.allocate_ui(vec2(ui.available_width(), high), |ui| {
            ui.set_min_height(high);
            if s.dressing {
                let sample = match &s.step {
                    Step::Done(_, l) => l.iter().find(|i| i.on).or(l.first()).map(|i| (i.project.clone(), i.look)),
                    _ => None,
                };
                ScrollArea::vertical().max_height(high).auto_shrink([false, false]).show(ui, |ui| super::dress::panel(app, ui, sample.as_ref().map(|s| (&s.0, s.1))));
            } else {
                body(app, ui, &mut s, able, high, &mut act);
            }
        });
        ui.add_space(8.0);
        if s.dressing {
            if primary(ui, "Terminé", 36.0).clicked() {
                s.dressing = false;
                app.dress.keep();
            }
        } else {
            foot(ui, &s, &mut act, &mut done);
        }
    });
    // L'IA a répondu pour une autre durée ou une autre voix : on lui redemande.
    if s.said.is_some() && (s.length != length || s.of != of) {
        (s.said, s.asked, s.trip, s.step) = (None, None, Trip::default(), Step::Wait);
        stop = true;
    }
    app.shorts = Some(s);
    if stop {
        hush(app);
    }
    match act {
        Some(Act::Play(i)) => play(app, i),
        Some(Act::Open(i)) => return edit(app, i),
        Some(Act::Export) => return export(app),
        Some(Act::Listen) => {
            if let Some(of) = app.shorts.as_ref().and_then(|s| s.of) {
                app.write_words(of);
            }
        }
        Some(Act::Ask) => {
            if let Some(q) = ask(app) {
                ctx.copy_text(q);
            }
        }
        Some(Act::Again) => {
            hush(app);
            if let Some(s) = &mut app.shorts {
                (s.said, s.asked, s.step) = (None, None, Step::Wait);
            }
        }
        None => {}
    }
    let esc = ctx.input(|i| i.key_pressed(Key::Escape)) && !typing;
    if esc && let Some(s) = app.shorts.as_mut().filter(|s| s.dressing) {
        s.dressing = false;
        app.dress.keep();
    } else if done || esc {
        close(app);
    }
}

fn body(app: &mut App, ui: &mut Ui, s: &mut State, able: bool, high: f32, act: &mut Option<Act>) {
    if !able {
        if app.listening.is_some() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            progress(app, ui, r);
            ui.label(weak("Il écrit d'abord tout ce qui est dit. Tu peux fermer cette fenêtre et travailler : reviens par l'onglet « Paroles ».").size(12.0));
        } else if primary(ui, "Écouter et chercher", 36.0).clicked() {
            *act = Some(Act::Listen);
        }
        return;
    }
    if s.ai && !s.ear && s.said.is_none() {
        match steps(ui, &mut s.trip, "Copie le texte de la vidéo. La demande pour l'IA est déjà écrite dedans.", "Reviens ici et colle sa réponse : tes shorts se préparent.") {
            Some(Go::Copy) => *act = Some(Act::Ask),
            Some(Go::Paste(t)) => (s.said, s.asked, s.step) = (Some(t.into()), None, Step::Wait),
            None => {}
        }
        return;
    }
    match &mut s.step {
        Step::Wait | Step::Search(_) => {
            ui.horizontal(|ui| {
                ui.add(Spinner::new().size(18.0).color(LIME));
                ui.label("Je cherche les passages qui marquent…");
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        }
        Step::Bad(e) => _ = ui.add(Label::new(RichText::new(e.as_str()).color(REC)).wrap()),
        Step::Done(_, list) if list.is_empty() => {
            ui.add(Label::new("Aucun passage ne se détache. Essaie une autre durée, ou vérifie que quelqu'un parle assez longtemps.").wrap());
        }
        Step::Done(key, list) => {
            ScrollArea::vertical().max_height(high).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                for (i, item) in list.iter_mut().enumerate() {
                    row(app, ui, &format!("short:{key}:{i}"), i, item, s.playing == Some(i), act);
                }
            });
        }
    }
}

/// La demande pour l'IA, avec ce qui est encore dans la vidéo.
fn ask(app: &mut App) -> Option<String> {
    let s = app.shorts.as_mut()?;
    let p = &app.doc.project;
    let script = p.whole_script(s.of?)?;
    let here = p.script_times(s.of?, script);
    s.trip = Trip { copied: true, wrong: None };
    Some(shorts::question(script, LENGTHS[s.length].0, &|i| here[i].is_some()))
}

fn row(app: &mut App, ui: &mut Ui, slot: &str, i: usize, item: &mut Item, playing: bool, act: &mut Option<Act>) {
    let wide = ui.available_width() - 20.0;
    Frame::new().fill(CARD).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.set_width(wide);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (r, tile) = ui.allocate_exact_size(TILE, Sense::click());
            let shade = if item.on { Color32::WHITE } else { Color32::from_gray(120) };
            super::dress::picture(app, ui, r, slot, item.look, &item.project, item.pose, shade);
            if tile.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Ouvrir ce short").clicked() {
                *act = Some(Act::Open(i));
            }
            ui.vertical(|ui| {
                ui.set_height(TILE.y);
                let c = &item.clip;
                let title = if c.hook.is_empty() { format!("Passage à {}", clock(c.from)) } else { c.hook.clone() };
                if app.dress.on {
                    // Le titre qu'on lira dans la vidéo.
                    let ink = if item.on { TEXT } else { WEAK };
                    let e = TextEdit::singleline(&mut item.title).font(FontId::new(14.5, bold())).text_color(ink).hint_text("Titre du short").char_limit(110);
                    ui.add(e.desired_width(ui.available_width() - 8.0)).on_hover_text("Le titre qu'on lira dans la vidéo. Clique pour le changer.");
                } else {
                    let mut job = text::LayoutJob::single_section(title.clone(), TextFormat::simple(FontId::new(14.5, bold()), if item.on { TEXT } else { WEAK }));
                    job.wrap.max_width = ui.available_width();
                    job.wrap.max_rows = 2;
                    let all = if c.text.is_empty() { title.clone() } else { c.text.clone() };
                    ui.add(Label::new(job)).on_hover_text(all);
                }
                let why = c.why.iter().map(|w| w.label()).collect::<Vec<_>>().join(", ");
                let dot = if why.is_empty() { "" } else { "  ·  " };
                let fixed = match c.mended.len() {
                    0 => String::new(),
                    1 => "  ·  1 phrase corrigée".into(),
                    n => format!("  ·  {n} phrases corrigées"),
                };
                let line = ui.add(Label::new(weak(format!("{}  ·  à {}{dot}{why}{fixed}", span(c.secs()), clock(c.from))).size(12.0)).truncate());
                if !c.mended.is_empty() {
                    line.on_hover_text(c.mended.iter().map(|[a, b]| format!("{a}\n→ {b}")).collect::<Vec<_>>().join("\n\n"));
                }
                // La suite, pour juger sans écouter.
                let rest = c.text.strip_prefix(c.hook.as_str()).unwrap_or(&c.text).trim();
                if !rest.is_empty() {
                    let mut job = text::LayoutJob::single_section(rest.into(), TextFormat::simple(FontId::proportional(12.5), TEXT.gamma_multiply(0.75)));
                    (job.wrap.max_width, job.wrap.max_rows) = (ui.available_width(), if app.dress.on { 1 } else { 2 });
                    ui.add(Label::new(job)).on_hover_text(rest);
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        let button = |ui: &mut Ui, s: &str| ui.add(Button::new(s).fill(HOVER).min_size(vec2(74.0, 26.0)));
                        if button(ui, if playing { "Arrêter" } else { "Écouter" }).clicked() {
                            *act = Some(Act::Play(i));
                        }
                        if button(ui, "Retoucher").on_hover_text("Dans un projet à part, pour tout retoucher").clicked() {
                            *act = Some(Act::Open(i));
                        }
                        tick(ui, &mut item.on, "Exporter");
                    });
                });
            });
        });
    });
}

fn foot(ui: &mut Ui, s: &State, act: &mut Option<Act>, done: &mut bool) {
    ui.horizontal(|ui| {
        if let Step::Done(_, list) = &s.step
            && !list.is_empty()
        {
            let n = list.iter().filter(|i| i.on).count();
            let name = if n > 1 { format!("Exporter les {n} shorts") } else { "Exporter le short".into() };
            if ui.add_enabled_ui(n > 0, |ui| primary(ui, &name, 36.0)).inner.clicked() {
                *act = Some(Act::Export);
            }
        }
        if s.ai && !s.ear && s.said.is_some() && ui.add(Button::new("Redemander").min_size(vec2(0.0, 36.0))).on_hover_text("Revenir aux trois étapes, pour coller une autre réponse").clicked() {
            *act = Some(Act::Again);
        }
        *done |= ui.add(Button::new("Fermer").min_size(vec2(0.0, 36.0))).clicked();
        if let Step::Done(..) = &s.step {
            ui.label(weak("Écoute-les en entier avant de publier.").size(12.0));
        }
    });
}

/// Fait entendre ce passage dans la vidéo d'origine, ou l'arrête.
fn play(app: &mut App, i: usize) {
    let now = app.shorts.as_ref().and_then(|s| s.playing);
    hush(app);
    let Some(s) = app.shorts.as_mut().filter(|_| now != Some(i)) else { return };
    let (Some(of), Step::Done(_, list)) = (s.of, &s.step) else { return };
    let Some(c) = list.get(i).map(|i| &i.clip) else { return };
    let all = app.doc.project.where_said(of, &[[c.from, c.to]]);
    if let (Some(a), Some(b)) = (all.first(), all.last()) {
        s.playing = Some(i);
        app.preview_span(a[0], b[1]);
    }
}

/// Ce qui vient d'être écrit compte, même si l'image n'a pas encore suivi.
fn settle(app: &mut App) {
    if let Some(Step::Done(_, list)) = app.shorts.as_mut().map(|s| &mut s.step) {
        list.iter_mut().enumerate().for_each(|(n, i)| i.wear(&app.dress, n + 1));
    }
}

/// Ouvre un short dans son propre projet, déjà rangé avec les autres.
fn edit(app: &mut App, i: usize) {
    hush(app);
    settle(app);
    let Some(Step::Done(_, list)) = app.shorts.as_ref().map(|s| &s.step) else { return };
    let Some(p) = list.get(i).map(|i| (*i.project).clone()) else { return };
    if app.unsettled() && !app.write_now() {
        return;
    }
    let path: Option<PathBuf> = folder().map(|d| free_path(&d, &file_name(&p.name), "motion")).filter(|f| p.save(f).is_ok());
    if let Some(f) = &path {
        app.home.remember(f, None);
    }
    app.shorts = None;
    app.start(p, path);
    app.seek(0.0);
    app.say("Ton short est un projet à part. La vidéo d'origine n'a pas changé : tu la retrouves à l'accueil.");
}

fn export(app: &mut App) {
    hush(app);
    settle(app);
    let Some(Step::Done(_, list)) = app.shorts.as_ref().map(|s| &s.step) else { return };
    let list: Vec<_> = list.iter().filter(|i| i.on).map(|i| (i.project.clone(), i.pose)).collect();
    app.export.shorts(list);
    app.dialog = Dialog::Export;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use std::time::{Duration, Instant};

    fn wait(m: &mut Monkey, done: impl Fn(&App) -> bool) {
        let from = Instant::now();
        while !done(&m.app) {
            assert!(from.elapsed() < Duration::from_secs(90), "trop long");
            m.show(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Quelqu'un qui parle pendant une bonne minute.
    fn talk() -> Arc<Audio> {
        let at = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/voix/francais.ogg");
        let a = Arc::new(Audio::decode("voix", std::fs::read(at).unwrap()).unwrap());
        let mut p = Project::fresh(Aspect::Wide);
        let asset = p.keep_audio(a.clone());
        while p.duration() < 60.0 || p.sounds.is_empty() {
            let (id, t) = (p.new_id(), p.sounds.iter().map(|s| s.end() + 1.0).fold(0.0, f64::max));
            p.sounds.push(Sound::new(id, asset, &a, t));
            p.fit_length();
        }
        let rate = motion_core::audio::RATE;
        let mut all = vec![[0.0f32; 2]; (p.duration() * rate as f64) as usize];
        motion_core::audio::Mix::new(&p).read(0, &mut all);
        let pcm: Vec<_> = motion_core::audio::to_i16(&all).collect();
        Arc::new(Audio::decode("voix", motion_core::audio::wav(&pcm, rate)).unwrap())
    }

    fn found(a: &App) -> usize {
        match a.shorts.as_ref().map(|s| &s.step) {
            Some(Step::Done(_, l)) => l.len(),
            _ => 0,
        }
    }

    #[test]
    fn from_a_long_voice_to_a_short_of_its_own() {
        let mut m = Monkey::new(6);
        begin(&mut m.app, "Culte".into(), Long::Voice(talk()));
        assert!(m.app.dialog == Dialog::Shorts && m.app.doc.project.name == "Culte");
        // L'écoute part toute seule, puis la recherche.
        wait(&mut m, |a| found(a) > 0);
        let before = m.app.doc.project.clone();

        play(&mut m.app, 0);
        assert!(m.app.play.is_some() && m.app.shorts.as_ref().unwrap().playing == Some(0));
        play(&mut m.app, 0);
        assert!(m.app.play.is_none() && m.app.shorts.as_ref().unwrap().playing.is_none());

        // Une autre durée fait chercher de nouveau.
        m.app.shorts.as_mut().unwrap().length = 0;
        m.show(vec![], Modifiers::NONE);
        wait(&mut m, |a| found(a) > 0);

        m.app.export.settings.side = 2160;
        let side = 2160;
        export(&mut m.app);
        assert!(m.app.dialog == Dialog::Export && !m.app.export.shapes.picked().is_empty());
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.export.path.as_ref().unwrap().parent().unwrap().ends_with("Culte - shorts"));
        assert_eq!(m.app.doc.project, before);
        // Fermer l'export ramène à la liste, et la taille habituelle revient.
        assert_eq!(m.app.export.settings.side, 1080);
        m.app.dialog = Dialog::None;
        crate::ui::export::leave(&mut m.app);
        assert!(m.app.dialog == Dialog::Shorts && m.app.export.settings.side == side && found(&m.app) > 0);
        edit(&mut m.app, 0);
        let p = &m.app.doc.project;
        assert!(m.app.shorts.is_none() && m.app.dialog == Dialog::None);
        assert!((p.width, p.height) == (1080, 1920) && p.name.starts_with("Short 1") && p.captions.is_some());
        assert!(m.app.doc.path.as_ref().is_some_and(|f| f.exists()));
    }

    #[test]
    fn another_language_needs_no_listening() {
        let mut m = Monkey::new(7);
        begin(&mut m.app, "Toriteny".into(), Long::Voice(talk()));
        m.app.shorts.as_mut().unwrap().go = false;
        m.app.shorts.as_mut().unwrap().ear = true;
        m.app.shorts.as_mut().unwrap().length = 0;
        wait(&mut m, |a| found(a) > 0);
        assert!(m.app.listening.is_none());
        let Step::Done(_, l) = &m.app.shorts.as_ref().unwrap().step else { panic!() };
        assert!(l.iter().all(|i| i.project.captions.is_none() && i.clip.hook.is_empty()));
    }

    #[test]
    fn without_a_voice_it_says_so() {
        let mut m = Monkey::new(8);
        m.app.start(Project::fresh(Aspect::Wide), None);
        open(&mut m.app, None, true);
        (0..4).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.listening.is_none() && m.app.dialog == Dialog::Shorts);
        close(&mut m.app);
        assert!(m.app.shorts.is_none());
    }

    #[test]
    fn an_ai_can_choose_instead() {
        let mut m = Monkey::new(9);
        begin(&mut m.app, "Culte".into(), Long::Voice(talk()));
        wait(&mut m, |a| found(a) > 0);
        m.app.shorts.as_mut().unwrap().ai = true;
        m.app.shorts.as_mut().unwrap().step = Step::Wait;
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        // L'habillage se règle une fois, et chaque short garde son titre.
        m.app.shorts.as_mut().unwrap().dressing = true;
        m.app.dress.dress.speaker = "Hery".into();
        (0..3).for_each(|_| m.show(vec![Event::Text("a".into())], Modifiers::NONE));
        m.app.shorts.as_mut().unwrap().dressing = false;
        // Rien ne se cherche tant qu'elle n'a pas répondu.
        assert!(found(&m.app) == 0 && matches!(m.app.shorts.as_ref().unwrap().step, Step::Wait));
        let q = ask(&mut m.app).unwrap();
        let n: Vec<&str> = q.lines().filter_map(|l| Some(l.strip_prefix('[')?.split_once(']')?.0)).collect();
        assert!(n.len() > 3, "{q}");
        // Une mauvaise réponse se dit, et on peut recoller.
        let before = m.app.doc.project.clone();
        for bad in [q.as_str(), "Désolé, je ne peux pas."] {
            m.show(vec![Event::Paste(bad.into())], Modifiers::NONE);
            wait(&mut m, |a| a.shorts.as_ref().unwrap().trip.wrong.is_some());
            assert!(m.app.shorts.as_ref().unwrap().said.is_none());
        }
        m.show(vec![Event::Paste(format!("1. **{}-{}** | Le plus beau passage", n[1], n[2]))], Modifiers::NONE);
        wait(&mut m, |a| found(a) > 0);
        assert_eq!(m.app.doc.project, before);
        let Step::Done(_, l) = &m.app.shorts.as_ref().unwrap().step else { panic!() };
        assert!(l.len() == 1 && l[0].clip.hook == "Le plus beau passage" && l[0].project.captions.is_some());
        assert_eq!(l[0].project.name, "Short 1 - Le plus beau passage");
        let said = |a: &mut App, s: &str| {
            settle(a);
            let Step::Done(_, l) = &a.shorts.as_ref().unwrap().step else { panic!() };
            l[0].project.scenes[0].layers.iter().any(|l| matches!(&l.kind, motion_core::Kind::Text(t) if t.text.replace(['\n', '\u{a0}'], " ") == s))
        };
        assert!(said(&mut m.app, "Le plus beau passage") && said(&mut m.app, "Hery"));
        if let Step::Done(_, l) = &mut m.app.shorts.as_mut().unwrap().step {
            l[0].title = "Un autre titre".into();
        }
        assert!(said(&mut m.app, "Un autre titre") && !said(&mut m.app, "Le plus beau passage"));
        let Step::Done(_, l) = &m.app.shorts.as_ref().unwrap().step else { panic!() };
        assert_eq!(l[0].project.name, "Short 1 - Un autre titre");
        m.app.dress.switch(false);
        assert!(!said(&mut m.app, "Hery"));
    }

    #[test]
    fn a_moment_reads_like_a_clock() {
        assert_eq!([clock(5.0), clock(755.2), clock(3725.0)], ["0:05", "12:35", "1:02:05"]);
    }
}
