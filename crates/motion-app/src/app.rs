//! État de l'application et enchaînement des écrans.

use motion_core::Within;
use crate::alone::Place;
use crate::doc::{Doc, Drag, Effect, Element, Media};
use crate::keep;
use crate::engine::{Engine, preview_fps};
use crate::hear::Listening;
use crate::keys::say;
use crate::mine;
use crate::own;
use crate::sound::Player;
use crate::theme::*;
use crate::ui::timeline::Spot;
use crate::ui::{mend, captions, check, color, export, help, home, inspector, library, montage, power, retouch, service, shorts, sounds, stage, timeline, update, voice, words};
use eframe::egui::{self, *};
use motion_core::audio::EXTENSIONS;
use motion_core::video::{self, For};
use motion_core::{Aspect, Asset, Audio, CutMode, Hook, ImageProps, Kind, Layer, Move, Pose, Project, Scene, Sfx, Take, TransitionKind, Video, cue};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Lecture en cours, entre deux instants du projet.
pub struct Play {
    since: Instant,
    from: f64,
    range: (f64, f64),
    /// Simple aperçu d'une animation : on revient ensuite où l'on était.
    pub(crate) back: Option<f64>,
    /// L'aperçu d'un bruitage s'entend, celui d'une animation non.
    loud: bool,
}

/// Pourquoi une transition n'a nulle part où aller.
pub const NO_CUT: &str = "Il faut deux clips à relier : mets-en deux l'un après l'autre, ou coupe ta vidéo en deux";

/// Où va une transition, en toutes lettres.
pub fn joint_name(t: f64) -> String {
    format!("sur la coupe à {t:.1} s").replace('.', ",")
}

/// Ce qu'on fait d'un bruitage une fois lu.
#[derive(Clone, Copy)]
pub enum Then {
    Listen(Drag),
    /// Le poser : attaché, ou libre à cet instant de la vidéo.
    Put(Option<Hook>, f64),
    /// Le mettre à la place d'un autre.
    Swap(u64),
}

/// Réponse d'une boîte de dialogue du système ou d'un chargement en tâche de fond.
/// Un clip dont on prend le son : ce qu'il était à ce moment, et ce qu'on en fait.
#[derive(Clone)]
pub(crate) struct Apart {
    id: u64,
    take: Take,
    len: f64,
    keep: bool,
    at: Option<f64>,
}

pub(crate) enum FileMsg {
    /// La boîte de dialogue est refermée, avec ou sans choix.
    Closed,
    /// Un style de couleurs lu.
    Cube(PathBuf, Result<motion_core::grade::Cube, String>),
    /// Des styles ajoutés à « Mes styles », et ceux qui ne se lisent pas.
    Cubes(Vec<(PathBuf, motion_core::grade::Cube)>, Vec<String>),
    /// Ce qui s'est passé, à dire.
    Told(Result<String, String>),
    /// Un modèle à montrer dans « Mes modèles », et ce qu'on en dit.
    Model(PathBuf, Project, Option<&'static str>),
    /// Des modèles reçus, à ajouter.
    Models(Vec<PathBuf>),
    /// Un modèle relu, prêt à être posé.
    Laid(Result<Box<Project>, String>, own::To),
    Open(PathBuf),
    Save(PathBuf),
    /// Image ou vidéo, calque à remplacer, et sinon endroit où la poser.
    Media(Result<Media, String>, Option<u64>, Option<motion_core::Vec2>),
    /// Photos et vidéos lâchées sur la timeline, dans l'ordre.
    Placed(Vec<Result<Media, String>>, Spot),
    /// Photos et vidéos à verser dans la traversée, ce qui n'a pas pu être lu, et combien étaient de trop.
    Cards(Vec<Media>, Vec<String>, usize),
    /// Vidéo choisie à la place de celle qu'on ne trouvait plus.
    Found(Result<Media, String>, Arc<Video>),
    /// Un son, celui qu'il remplace, et sinon son instant dans la vidéo.
    Sound(Result<Arc<Audio>, String>, Option<u64>, Option<f64>),
    /// Le son d'un clip vidéo, pris à part.
    Apart(Apart, Result<(Arc<Audio>, f64), String>),
    /// Des nouvelles du montage automatique.
    Montage(montage::Msg),
    /// Des nouvelles des shorts automatiques.
    Shorts(shorts::Msg),
    /// Des nouvelles d'un culte entier, dont on choisit une partie.
    Service(service::Msg),
    /// Enregistrement choisi dans « Ma voix ».
    Voice(Result<Arc<Audio>, String>),
    /// Bruitage lu, et son moment fort.
    Cue(Result<(Arc<Audio>, f64), String>, Then),
    /// Fichiers à garder dans « Mes sons ».
    Keep(Vec<PathBuf>),
    Kept(PathBuf, mine::Shape),
    /// Fin d'un rangement : nombre de sons gardés, et ce qui n'a pas pu l'être.
    KeptAll(usize, Vec<String>),
    Shape(Drag, Result<mine::Shape, String>),
    ExportTo(PathBuf),
    /// Décor rebouché d'une photo : le calque, la photo, et s'il faut un titre.
    Split(u64, Arc<Asset>, bool, Result<Arc<Asset>, String>),
    /// Décor d'une photo mise à la place d'une autre.
    Backed(u64, Arc<Asset>, Result<Arc<Asset>, String>),
}

/// Fichiers proposés dans la boîte de dialogue.
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Photo,
    Video,
    Both,
}

/// Ce qu'on fera une fois la question « enregistrer ? » réglée.
#[derive(Clone, PartialEq)]
pub enum Next {
    Home,
    Open(PathBuf),
    Quit,
    /// Quitter, puis revenir au même projet avec la nouvelle version.
    Restart,
}

#[derive(PartialEq)]
pub enum Dialog {
    None,
    Export,
    /// Ce qui mérite un dernier regard avant de publier.
    Check,
    Unsaved(Next),
    Shortcuts,
    Retouch,
    Voice,
    /// Monter des vidéos sur une musique.
    Montage,
    /// Tirer des vidéos verticales d'une longue prise de parole.
    Shorts,
    /// Choisir une partie d'un long enregistrement.
    Service,
    /// Corriger les mots mal entendus avec une IA.
    Mend,
    /// Donner un nom à un modèle qu'on garde.
    Model,
    /// Des vidéos du projet ne sont plus là où elles étaient.
    Lost,
    /// Carte graphique ou processeur. Se referme sur la fenêtre d'où l'on vient.
    Power(Box<Dialog>),
}

struct Toast {
    text: String,
    until: Instant,
    error: bool,
}

impl Toast {
    /// Reste le temps d'être lu. Un guillemet ne se sépare jamais de son mot en fin de ligne.
    fn new(text: String, error: bool) -> Toast {
        let least = if error { 6.0 } else { 3.0 };
        let read = (text.chars().count() as f32 * 0.06).max(least);
        let text = text.replace("« ", "«\u{a0}").replace(" »", "\u{a0}»").replace(" :", "\u{a0}:");
        Toast { text, until: Instant::now() + Duration::from_secs_f32(read), error }
    }
}

/// Petites images calculées en arrière-plan, rangées par nom.
#[derive(Default)]
pub struct Thumbs {
    all: HashMap<String, Thumb>,
    now: u64,
}

struct Thumb {
    tex: Option<TextureHandle>,
    /// Dernière image de l'interface où elle a servi.
    used: std::cell::Cell<u64>,
}

/// Mémoire des vignettes. Au-delà, celles qu'on ne regarde plus depuis longtemps s'en vont.
const THUMBS: usize = 256 << 20;

impl Thumbs {
    /// Renvoie l'image si elle est prête, sinon la demande.
    pub fn has(&self, key: &str) -> bool {
        self.all.contains_key(key)
    }

    pub fn get(
        &mut self,
        engine: &Engine,
        key: &str,
        make: impl FnOnce() -> (Arc<Project>, f64, u32),
    ) -> Option<TextureHandle> {
        if let Some(t) = self.all.get(key) {
            t.used.set(self.now);
            return t.tex.clone();
        }
        let (p, t, w) = make();
        engine.thumb(key.into(), p, t, w);
        self.all.insert(key.into(), Thumb { tex: None, used: self.now.into() });
        None
    }

    fn put(&mut self, key: String, tex: TextureHandle) {
        self.all.insert(key, Thumb { tex: Some(tex), used: self.now.into() });
    }

    /// Une image de plus : fait de la place s'il en faut.
    fn turn(&mut self) {
        self.now += 1;
        let size = |t: &Thumb| t.tex.as_ref().map_or(0, |t| t.byte_size());
        let mut sum: usize = self.all.values().map(size).sum();
        if sum <= THUMBS {
            return;
        }
        let mut old: Vec<(u64, usize, String)> = self.all.iter().map(|(k, t)| (t.used.get(), size(t), k.clone())).collect();
        old.retain(|o| o.1 > 0 && o.0 + 2 < self.now);
        old.sort();
        for (_, n, k) in old {
            if sum <= THUMBS * 3 / 4 {
                break;
            }
            sum -= n;
            self.all.remove(&k);
        }
    }

    /// Oublie les images des fichiers du projet précédent.
    fn forget_files(&mut self) {
        self.all.retain(|k, _| !k.starts_with("film:") && !k.starts_with("photo:"));
    }

    pub fn peek(&self, key: &str) -> Option<&TextureHandle> {
        let t = self.all.get(key)?;
        t.used.set(self.now);
        t.tex.as_ref()
    }
}

pub struct App {
    pub doc: Doc,
    /// Vrai dans l'éditeur, faux sur l'écran d'accueil.
    pub open: bool,
    pub time: f64,
    pub play: Option<Play>,
    pub looping: bool,
    /// Toute modification pose une image clé.
    pub rec: bool,
    pub engine: Engine,
    pub player: Player,
    pub thumbs: Thumbs,
    pub stage: stage::State,
    pub color: color::State,
    /// Zone d'étalonnage à peindre, ou forme qui doit suivre, demandées par les outils.
    pub brush_zone: Option<(u64, usize)>,
    pub follow_zone: Option<(u64, usize, usize)>,
    pub library: library::State,
    pub timeline: timeline::State,
    pub tap: sounds::Tap,
    pub help: help::Page,
    pub power: power::State,
    /// Réglage à montrer à droite, demandé au clavier.
    pub show: Option<&'static [&'static str]>,
    pub captions: captions::State,
    pub words: words::State,
    /// Voix qu'on est en train d'écouter pour la sous-titrer.
    pub listening: Option<Listening>,
    /// Fichier dont on écoute l'original, pour comparer avec la voix améliorée.
    pub raw: Option<u64>,
    pub mine: mine::State,
    /// Ses personnages et ses actions.
    pub folk: crate::folk::State,
    pub own: own::State,
    pub export: export::State,
    pub check: check::State,
    pub home: home::State,
    pub update: update::State,
    pub dialog: Dialog,
    pub retouch: Option<retouch::State>,
    pub voice: Option<voice::State>,
    pub montage: Option<montage::State>,
    pub shorts: Option<shorts::State>,
    pub service: Option<service::State>,
    pub mend: Option<mend::State>,
    pub dress: crate::ui::dress::State,
    /// Projet dont les détourages de vidéo ont été demandés.
    cut_for: Option<Project>,
    /// Demande de placer le curseur dans le champ de texte du calque choisi.
    pub focus_text: bool,
    /// La ligne de la liste à écrire.
    pub focus_row: Option<usize>,
    pub ppp: f32,
    toast: Option<Toast>,
    /// Champ de texte dont le menu est ouvert.
    pub field: Option<crate::ui::field::Aimed>,
    /// La timeline de ce qu'on a quitté en ouvrant un bloc.
    pub views: Vec<timeline::State>,
    /// Calque dont le décor se rebouche.
    pub splitting: Option<u64>,
    files: (Sender<FileMsg>, Receiver<FileMsg>),
    /// Boîte de dialogue rattachée à notre fenêtre : elle reste devant.
    picker: rfd::FileDialog,
    asking: bool,
    pub ctx: Context,
    pub(crate) after_save: Option<Next>,
    typed: Option<Instant>,
    /// La dernière touche décalait un clip ou un calque.
    pub sliding: bool,
    pub(crate) keep: keep::State,
    /// Erreurs de suite, et la dernière.
    falls: (u32, Option<Instant>),
    /// Dans un essai : combien d'images de suite se passent mal.
    #[cfg(test)]
    pub(crate) traps: u32,
    quit: bool,
    /// Ce que demandent les autres lancements du logiciel.
    calls: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
}

fn item_suits(l: &Layer) -> bool {
    Effect::Behind.suits(&l.kind)
}

/// Dossier où le logiciel garde ses réglages, les sons de « Mes sons » et ses copies de travail.
pub fn data_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let at = |name| Some(directories::ProjectDirs::from("", "", name)?.data_local_dir().to_path_buf());
    // Avant la version 1.0, le logiciel s'appelait « Motion Design ».
    let find = || {
        // Un essai n'écrit jamais dans les vrais réglages.
        if cfg!(test) {
            return Some(std::env::temp_dir().join(format!("hetsika-essai-{}", std::process::id())));
        }
        settle_in(&at("Motion Design")?, &at("Hetsika")?)
    };
    DIR.get_or_init(find).clone()
}

/// Le dossier `new`, prêt à servir, avec tout ce que contenait `old`.
fn settle_in(old: &Path, new: &Path) -> Option<PathBuf> {
    if !new.exists() && old.is_dir() {
        std::fs::create_dir_all(new.parent()?).ok()?;
        // Un ancien logiciel encore ouvert peut l'empêcher : on continue alors à l'ancienne place, sans rien perdre.
        if std::fs::rename(old, new).is_err() {
            return Some(old.into());
        }
        // Sous Windows, il reste un dossier vide autour.
        _ = old.parent().map(std::fs::remove_dir);
    }
    std::fs::create_dir_all(new).ok()?;
    Some(new.into())
}

/// Copies légères des vidéos. Elles se refont toutes seules si on les efface.
pub fn light_dir() -> PathBuf {
    data_dir().unwrap_or_else(std::env::temp_dir).join("apercus")
}

pub fn recovery_file() -> Option<PathBuf> {
    Some(data_dir()?.join("recuperation.motion"))
}

/// Le projet mis de côté pendant un redémarrage, et de quoi le rouvrir comme il était.
const ASIDE: &str = "reprise.motion";
const AGAIN: &str = "reprise.json";

/// Son fichier, l'instant affiché, et vrai si ce qui est de côté est plus récent que ce fichier, ou n'en a pas.
type Again = (Option<PathBuf>, f64, bool);

/// Tout est enregistré ou abandonné : il n'y a plus rien à récupérer.
pub fn forget_recovery() {
    if let Some(f) = recovery_file() {
        _ = std::fs::remove_file(f);
    }
}

/// Copie ces styles, et ceux de ces dossiers, dans « Mes styles ».
fn keep_styles(from: &[PathBuf], tx: &Sender<FileMsg>) {
    let home = crate::grade::styles_dir();
    let (mut new, mut bad) = (Vec::new(), Vec::new());
    for p in crate::grade::cubes(from).iter().take(1000) {
        match crate::grade::keep_style(&home, p) {
            Ok(x) => new.push(x),
            Err(e) => bad.push(e),
        }
    }
    _ = tx.send(FileMsg::Cubes(new, bad));
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, arg: Option<PathBuf>, place: Option<&Place>) -> App {
        setup(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        // Ctrl+Q quitte d'un coup, et sur un clavier français Q est juste sous A : un « tout sélectionner » raté
        // fermait le logiciel. Sur un Mac, c'est la touche du système, on la garde.
        if !cfg!(target_os = "macos") {
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        }
        let mut app = App {
            doc: Doc::new(Project::fresh(Aspect::Tall), None),
            open: false,
            time: 0.0,
            play: None,
            looping: true,
            rec: false,
            engine: Engine::new(&cc.egui_ctx),
            player: Player::new(),
            thumbs: Default::default(),
            stage: Default::default(),
            color: Default::default(),
            brush_zone: None,
            follow_zone: None,
            library: Default::default(),
            timeline: Default::default(),
            tap: Default::default(),
            help: Default::default(),
            show: None,
            captions: Default::default(),
            words: Default::default(),
            listening: None,
            raw: None,
            mine: Default::default(),
            folk: Default::default(),
            own: Default::default(),
            export: Default::default(),
            check: Default::default(),
            home: home::State::new(),
            update: update::State::new(&cc.egui_ctx),
            power: power::State::start(),
            dialog: Dialog::None,
            retouch: None,
            voice: None,
            montage: None,
            shorts: None,
            service: None,
            mend: None,
            dress: crate::ui::dress::State::open(),
            cut_for: None,
            focus_text: false,
            focus_row: None,
            ppp: 1.0,
            toast: None,
            field: None,
            views: Vec::new(),
            splitting: None,
            files: channel(),
            picker: rfd::FileDialog::new().set_parent(cc),
            asking: false,
            ctx: cc.egui_ctx.clone(),
            after_save: None,
            typed: None,
            sliding: false,
            keep: keep::State::new(),
            falls: (0, None),
            #[cfg(test)]
            traps: 0,
            quit: false,
            calls: place.map(|p| p.calls(move || ctx.request_repaint())),
        };
        if let Some(p) = arg {
            app.load(&p);
        } else {
            app.resume();
        }
        app
    }

    // ------------------------------------------------------------ messages

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast::new(text.into(), false));
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast::new(text.into(), true));
    }

    // ------------------------------------------------------------ documents

    pub fn start(&mut self, p: Project, path: Option<PathBuf>) {
        (self.color.open, self.brush_zone, self.follow_zone) = (false, None, None);
        self.settle_keep();
        self.keep = keep::State::of(&p, path.as_deref());
        self.engine.close();
        (self.listening, self.captions, self.words) = (None, Default::default(), Default::default());
        self.doc = Doc::new(p, path);
        self.doc.tidy();
        self.thumbs.forget_files();
        self.open = true;
        self.play = None;
        self.rec = false;
        (self.focus_text, self.focus_row) = (false, None);
        self.stage = Default::default();
        self.timeline = Default::default();
        self.views.clear();
        self.export.path = None;
        self.check = Default::default();
        self.dialog = Dialog::None;
        (self.retouch, self.voice, self.montage, self.shorts, self.mend, self.cut_for) = (None, None, None, None, None, None);
        self.time = 0.0;
        self.seek(look(&self.doc.project));
        self.prepare_videos();
        if !self.doc.project.lost_videos().is_empty() {
            self.dialog = Dialog::Lost;
        }
    }

    /// Oublie ce qu'on sait de l'image affichée : elle vient de changer du tout au tout.
    pub fn forget_seen(&mut self) {
        self.cut_for = None;
    }

    /// Lance les copies légères et la lecture des sons qui ne le sont pas encore.
    pub(crate) fn prepare_videos(&self) {
        let dir = light_dir();
        self.doc.project.videos.values().for_each(|v| v.prepare(&dir));
    }

    /// Lance les détourages qui manquent. Vrai tant qu'il en reste.
    fn prepare_cuts(&mut self) -> bool {
        let p = &*self.doc.project.flat();
        let photos = p.subjects();
        photos.iter().for_each(|a| a.seek_mask());
        // Pendant un geste, les images à faire changent à chaque instant.
        let down = self.ctx.input(|i| i.pointer.any_down());
        let smudged = p.smudged();
        if !down && self.retouch.is_none() {
            smudged.iter().for_each(|(a, w)| a.seek_wipe(w));
        }
        // Une couleur unie ne demande rien d'avance, sauf si des coups de pinceau doivent suivre.
        let slow = |c: &motion_core::Cut| c.mode == CutMode::Auto || matches!(c.mode, CutMode::Key | CutMode::Paint) && !c.touches.is_empty();
        let lit = |i: &ImageProps| i.cut.is_none() && i.flash.is_some_and(|f| f.on == motion_core::FlashOn::Subject);
        let slow = |l: &Layer| matches!(&l.kind, Kind::Image(i) if i.video.is_some() && (i.cuts().any(slow) || lit(i)));
        let tucked = |l: &Layer| l.tuck == Some(motion_core::Tuck::Subject);
        let films = p.layers().any(|l| slow(l) || tucked(l));
        // La fenêtre de retouche demande elle-même tout le passage qu'elle montre.
        let free = !down && self.retouch.is_none();
        let film = |l: &Layer, f: fn(&ImageProps) -> bool| matches!(&l.kind, Kind::Image(i) if i.video.is_some() && f(i));
        let ties = p.layers().any(|l| l.follow.is_some() || film(l, |i| i.center.is_some() || i.grade.as_ref().is_some_and(|g| g.marks().next().is_some())));
        let shaky = p.layers().any(|l| film(l, |i| i.steady.is_some()));
        let wipes = p.layers().any(|l| film(l, |i| i.wipe.as_ref().is_some_and(|w| !w.is_idle())));
        if free && (films || ties || wipes || shaky || self.cut_for.is_some()) && self.cut_for.as_ref() != Some(p) {
            let fps = preview_fps(p);
            let times = (0..p.frame_count(fps)).map(|i| i as f64 / fps as f64);
            for (id, ranks) in p.people(times.clone()) {
                p.videos[&id].find_people(For::Preview, ranks, None, Some(&light_dir()));
            }
            for (id, spans) in p.brushed(times.clone()) {
                p.videos[&id].find_trail(For::Preview, &spans, None, Some(&light_dir()));
            }
            for (id, quests) in p.quests(times.clone()) {
                p.videos[&id].find_paths(For::Preview, quests, Some(&light_dir()));
            }
            for (id, spans) in p.shaken(times.clone()) {
                p.videos[&id].find_sway(For::Preview, &spans, None, Some(&light_dir()));
            }
            let watched = p.wiped(std::iter::once(self.time));
            for (id, list) in p.wiped(times) {
                let start = watched[&id].first().map(|w| w.1.0);
                p.videos[&id].find_wipes(For::Preview, list, start, Some(&light_dir()));
            }
            self.cut_for = (films || ties || wipes || shaky).then(|| p.clone());
        }
        let late = |v: &Arc<Video>| v.people_progress(For::Preview).or(v.trail_progress(For::Preview)).is_some();
        let busy = (films || ties) && p.videos.values().any(late)
            || ties && p.videos.values().any(|v| v.paths_progress(For::Preview).is_some())
            || wipes && p.videos.values().any(|v| v.wipe_progress(For::Preview).is_some())
            || shaky && p.videos.values().any(|v| v.sway_progress(For::Preview).is_some());
        if busy && self.play.is_none() && self.retouch.is_none() {
            // Ce qu'on regarde passe en premier.
            for (id, ranks) in p.people(std::iter::once(self.time)) {
                ranks.first().into_iter().for_each(|n| p.videos[&id].people_first(*n));
            }
        }
        busy || photos.iter().any(|a| !a.mask_done()) || smudged.iter().any(|(a, w)| !a.wipe_done(w))
    }

    /// Ouvre la retouche au pinceau d'une photo ou d'une vidéo.
    pub fn open_retouch(&mut self, id: u64) {
        self.play = None;
        self.doc.commit();
        self.retouch = retouch::State::new(self, id);
        self.cut_for = None;
        if self.retouch.is_some() {
            self.dialog = Dialog::Retouch;
        }
    }

    /// Ouvre le pinceau qui efface une ombre ou un objet d'une photo ou d'une vidéo.
    pub fn open_wipe(&mut self, id: u64) {
        self.play = None;
        self.doc.commit();
        match retouch::State::erasing(self, id) {
            Err(why) => self.fail(why),
            Ok(s) => (self.retouch, self.cut_for, self.dialog) = (Some(s), None, Dialog::Retouch),
        }
    }

    /// Ouvre « Ma voix », pour caler les mots de la vidéo sur un enregistrement.
    pub fn open_voice(&mut self, on: Option<u64>) {
        self.play = None;
        self.player.hush();
        self.mine.ear = None;
        self.doc.commit();
        self.voice = Some(voice::State::new(self, on));
        self.dialog = Dialog::Voice;
    }

    pub fn ask_voice(&mut self) {
        self.ask(|d, tx| {
            let d = d.set_title("Choisir l'enregistrement de ta voix").add_filter("Sons et vidéos", &heard());
            if let Some(p) = d.pick_file() {
                _ = tx.send(FileMsg::Voice(mine::read(&p)));
            }
        });
    }

    /// Prépare les voix améliorées et le son des vidéos ralenties ou accélérées, une fois la souris relâchée :
    /// pendant qu'on tire un curseur, le réglage change à chaque instant.
    fn tend_sounds(&mut self) {
        // Comparer avec l'original ne dure que le temps du panneau.
        if self.raw.is_some() && self.raw != self.voice_at_hand() {
            self.raw = None;
        }
        if self.ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let p = &self.doc.project;
        for (id, v) in &p.videos {
            let all = p.every();
            let takes = all.iter().filter_map(|l| match &l.kind {
                Kind::Image(i) if i.asset == *id => i.video.clone(),
                _ => None,
            });
            v.tune(&takes.map(|t| t.pace()).collect::<Vec<_>>(), p.care_of(*id));
        }
        for (id, a) in &p.audios {
            a.tend(p.care_of(*id));
        }
        if p.care.keys().filter_map(|id| p.sound_of(*id)).any(|a| a.tending().is_some()) {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    /// Fichier dont le panneau de droite montre la voix : le son choisi, ou la vidéo choisie.
    fn voice_at_hand(&self) -> Option<u64> {
        let film = || match &self.doc.layer()?.kind {
            Kind::Image(i) if i.video.is_some() => Some(i.asset),
            _ => None,
        };
        self.doc.sound().map(|s| s.audio).or_else(film)
    }

    pub fn load(&mut self, path: &Path) {
        if own::is_model(path) {
            return self.import_models(vec![path.into()]);
        }
        match Project::load(path) {
            Ok(p) => {
                self.start(p, Some(path.into()));
                self.home.remember(path, None);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Range tout ce qui est ouvert, enregistré ou non, pour le retrouver après un redémarrage.
    pub(crate) fn set_aside(&self) -> Result<(), String> {
        let dir = data_dir().ok_or("aucun dossier où ranger le projet")?;
        if self.doc.dirty() || self.doc.path.is_none() {
            let mut p = self.doc.full().into_owned();
            p.drop_unused_assets();
            p.save(&dir.join(ASIDE))?;
        }
        let again: Again = (self.doc.path.clone(), self.time, self.doc.dirty() || self.doc.path.is_none());
        let text = serde_json::to_vec(&again).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(AGAIN), text).map_err(|e| e.to_string())
    }

    /// Rouvre ce qu'un redémarrage avait mis de côté.
    fn resume(&mut self) {
        let Some(dir) = data_dir() else { return };
        let Ok(text) = std::fs::read(dir.join(AGAIN)) else { return };
        _ = std::fs::remove_file(dir.join(AGAIN));
        let Ok((path, time, newer)) = serde_json::from_slice::<Again>(&text) else { return };
        if newer {
            let aside = dir.join(ASIDE);
            match Project::load(&aside) {
                Ok(p) => {
                    self.start(p, path);
                    self.doc.mark_unsaved();
                }
                Err(e) => return self.fail(e),
            }
            // Pas encore enregistré : il devient la copie de secours, jusqu'à ce qu'il le soit.
            if let Some(f) = recovery_file() {
                _ = std::fs::rename(aside, f);
            }
            self.home.recovery = false;
        } else if let Some(p) = path {
            self.load(&p);
        }
        if self.open {
            self.seek(time);
        }
    }

    /// Un autre lancement du logiciel : la fenêtre revient devant, avec le projet demandé.
    fn answer(&mut self, ctx: &Context) {
        let Some(asked) = self.calls.as_ref().and_then(|c| c.try_iter().last()) else { return };
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        if let Some(p) = asked.filter(|p| !self.open || self.doc.path.as_ref() != Some(p)) {
            if self.export.busy() {
                self.say("Un export est en cours : attends qu'il finisse, puis ouvre l'autre projet.");
            } else {
                self.leave(Next::Open(p));
            }
        }
    }

    pub fn recover(&mut self) {
        let Some(f) = recovery_file() else { return };
        match Project::load(&f) {
            Ok(p) => {
                self.start(p, None);
                self.doc.mark_unsaved();
                self.say("Travail récupéré.");
            }
            Err(e) => self.fail(e),
        }
        self.home.recovery = false;
    }

    /// Ouvre une boîte de dialogue hors de l'interface, qui ne doit pas se figer. Une seule à la fois.
    pub(crate) fn ask(&mut self, f: impl FnOnce(rfd::FileDialog, &Sender<FileMsg>) + Send + 'static) {
        if std::mem::replace(&mut self.asking, true) {
            return;
        }
        let picker = self.picker.clone();
        let run = move |tx: &Sender<FileMsg>| {
            f(picker, tx);
            _ = tx.send(FileMsg::Closed);
        };
        // macOS n'accepte ses fenêtres que sur le fil principal.
        if cfg!(target_os = "macos") {
            run(&self.files.0);
            self.ctx.request_repaint();
        } else {
            self.in_background(run);
        }
    }

    pub(crate) fn in_background(&self, f: impl FnOnce(&Sender<FileMsg>) + Send + 'static) {
        let (tx, ctx) = (self.files.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            f(&tx);
            ctx.request_repaint();
        });
    }

    pub fn ask_open(&mut self) {
        self.ask(|d, tx| {
            let d = d.set_title("Ouvrir un projet").add_filter("Projet Hetsika", &["motion"]);
            if let Some(p) = d.pick_file() {
                _ = tx.send(FileMsg::Open(p));
            }
        });
    }

    /// Choisit une photo ou une vidéo à ajouter, ou à mettre à la place du calque `on`.
    pub fn ask_media(&mut self, on: Option<u64>, pick: Pick) {
        self.ask(move |d, tx| {
            let d = match pick {
                Pick::Photo => d.set_title("Choisir une photo").add_filter("Photos", &PHOTOS),
                Pick::Video => d.set_title("Choisir une vidéo").add_filter("Vidéos", &video::EXTENSIONS),
                Pick::Both => d
                    .set_title("Choisir une photo ou une vidéo")
                    .add_filter("Photos et vidéos", &[&PHOTOS[..], &video::EXTENSIONS[..]].concat()),
            };
            if let Some(p) = d.pick_file() {
                _ = tx.send(service::media(&p, on, None));
            }
        });
    }

    /// Choisit les photos et les vidéos d'une traversée, toutes à la fois.
    pub fn ask_cards(&mut self) {
        self.ask(|d, tx| {
            let d = d
                .set_title("Choisir des photos et des vidéos")
                .add_filter("Photos et vidéos", &[&PHOTOS[..], &video::EXTENSIONS[..]].concat());
            if let Some(list) = d.pick_files() {
                _ = tx.send(read_cards(&list));
            }
        });
    }

    /// Choisit les vidéos et les photos d'un montage, ou sa musique.
    pub fn ask_montage(&mut self, music: bool) {
        self.ask(move |d, tx| {
            let d = match music {
                true => d.set_title("Choisir une musique").add_filter("Sons et vidéos", &heard()),
                false => d.set_title("Choisir des vidéos et des photos").add_filter("Vidéos et photos", &[&video::EXTENSIONS[..], &PHOTOS[..]].concat()),
            };
            let list = if music { d.pick_file().map(|p| vec![p]) } else { d.pick_files() };
            _ = list.map(|l| tx.send(FileMsg::Montage(montage::Msg::Chosen(l))));
        });
    }

    /// Verse des photos et des vidéos dans la traversée.
    fn pour(&mut self, list: Vec<Media>, bad: Vec<String>, extra: usize) {
        if !list.is_empty() {
            self.seek(self.time);
            let new = self.doc.pour(list, self.time);
            self.prepare_videos();
            match new[..] {
                // Une seule : on va la voir de près.
                [id] => {
                    let s = self.doc.scene();
                    let l = s.layer(id);
                    let t = l.and_then(|l| Some(s.camera_over(l, l.start)?.filming()?.reached(l.depth?))).unwrap_or(self.time);
                    self.seek(t);
                    self.say("Ajoutée à la traversée, sans déplacer les autres");
                }
                _ => {
                    self.seek(self.doc.reel().0);
                    self.say(match extra {
                        0 => format!("{} cartes placées. Lance la lecture pour les traverser.", new.len()),
                        _ => format!("Les {} premières sont placées : au-delà, elles se cacheraient.", new.len()),
                    });
                }
            }
        }
        match bad.len() {
            0 => {}
            1 => self.fail(bad[0].clone()),
            n => self.fail(format!("{n} fichiers illisibles, laissés de côté")),
        }
    }

    /// Demande où se trouve maintenant une vidéo déplacée.
    pub fn ask_lost(&mut self, lost: Arc<Video>) {
        self.ask(move |d, tx| {
            let d = d.set_title(format!("Où est « {} » ?", lost.name)).add_filter("Vidéos", &video::EXTENSIONS);
            if let Some(p) = d.pick_file() {
                let r = if lost.from.is_some() { lost.again(&p).map(|v| Media::Video(Arc::new(v))) } else { read_media(&p) };
                _ = tx.send(FileMsg::Found(r, lost));
            }
        });
    }

    /// Remet une vidéo retrouvée à sa place, puis cherche les autres dans le même dossier.
    fn found(&mut self, lost: &Arc<Video>, v: Arc<Video>) {
        let dir = v.path.parent().map(Path::to_path_buf);
        self.doc.relink(lost, v);
        for (_, l) in self.doc.project.lost_videos() {
            if let Some(v) = l.find(dir.as_deref()) {
                self.doc.relink(&l, Arc::new(v));
            }
        }
        self.prepare_videos();
        match self.doc.project.lost_videos().len() {
            0 => {
                self.say("Tout est retrouvé.");
                if self.dialog == Dialog::Lost {
                    self.dialog = Dialog::None;
                }
            }
            1 => self.say("Vidéo retrouvée. Il en reste une à chercher."),
            n => self.say(format!("Vidéo retrouvée. Il en reste {n} à chercher.")),
        }
    }

    /// Instant où se pose ce qu'on ajoute d'un clic : la tête de lecture, ou la suite du film quand elle est au bout.
    fn drop_time(&self) -> f64 {
        let end = self.doc.project.duration();
        if self.doc.bare() {
            0.0
        } else if self.time >= end - self.frame_len() * 1.5 {
            end
        } else {
            self.time
        }
    }

    /// Pose une image ou une vidéo, ou la met à la place de celle du calque `on`.
    pub(crate) fn add(&mut self, m: Media, on: Option<u64>, at: Option<motion_core::Vec2>) {
        if on.is_some() {
            self.doc.choose(on);
        }
        let film = matches!(m, Media::Video(_));
        if on.is_none() && at.is_none() && film && self.doc.chain(&m).is_some() {
            // Une vidéo après l'autre : la nouvelle se met à la suite de la dernière.
            self.prepare_videos();
            let start = self.doc.extent().map_or(self.time, |e| e.0);
            self.doc.tidy();
            self.seek(start);
            self.say("Ajoutée à la suite. Pour la voir par-dessus une autre, glisse-la sur une piste plus haute.");
            return;
        }
        let t = self.drop_time();
        let id = self.doc.import(m, on, at, if on.is_some() { self.time } else { 0.0 });
        if on.is_none() {
            self.doc.settle_new(id, t);
            if at.is_some() {
                self.doc.keep_seen(id, self.time);
            }
            self.doc.tidy();
            self.show_at(t);
        }
        if self.doc.fits.iter().any(|f| f.of(id)) {
            self.say("Ta photo se détoure toute seule. Encore un instant…");
        }
        let light = |l: &Layer| matches!(&l.kind, Kind::Image(i) if i.light);
        if on.is_some() && self.doc.scene().layer(id).is_some_and(light) {
            self.say("Ce fond est sombre : les parties noires de ton logo sont passées en blanc. « Logo en clair » les remet comme avant.");
        }
        self.prepare_videos();
    }

    /// Range des photos et des vidéos là où on les a lâchées dans la timeline, l'une après l'autre.
    fn place(&mut self, list: Vec<Result<Media, String>>, spot: Spot) {
        let mut bad = Vec::new();
        let (mut t, mut row) = match spot {
            Spot::Track(t, row) => (t, row),
            Spot::Sound(t) => (t, None),
        };
        // Les premières images du film en sont le début.
        if self.doc.bare() {
            t = 0.0;
        }
        let mut seen = None;
        for m in list {
            match m {
                Ok(m) => {
                    let id = self.doc.import(m, None, None, 0.0);
                    self.doc.fit_frame(id);
                    self.doc.lay_clip(id, t, row);
                    self.doc.tidy();
                    let (a, b) = self.doc.extent().unwrap_or((t, t));
                    seen = seen.or(Some(a));
                    // La suivante se range à la suite, sur la même piste.
                    t = b;
                    row = crate::track::places(&self.doc.project).iter().find(|p| p.id == id).map(|p| p.row);
                }
                Err(e) => bad.push(e),
            }
        }
        self.prepare_videos();
        if let Some(t) = seen {
            self.show_at(t);
        }
        match bad.len() {
            0 => {}
            1 => self.fail(bad[0].clone()),
            n => self.fail(format!("{n} fichiers illisibles, laissés de côté")),
        }
    }

    /// Amène la tête de lecture au début de ce qu'on vient de poser, si on ne le voit pas déjà.
    fn show_at(&mut self, t: f64) {
        let inside = self.doc.extent().is_some_and(|(a, b)| (a..b).contains(&self.time));
        if self.play.is_none() && !inside {
            self.seek(t);
        }
    }

    /// Pose un élément à un instant de la vidéo, sur une piste.
    pub fn insert_at(&mut self, e: Element, t: f64, row: Option<usize>) {
        let id = self.doc.insert(e, None, t);
        self.doc.lay_clip(id, t, row);
        self.caption_of(e, id, t);
        self.doc.tidy();
        self.show_at(t);
        self.write_name(id);
        if e == Element::Label {
            self.ask_object(id);
        }
    }

    /// Pose un modèle à cet instant : ses calques vont sur les pistes, au-dessus de ce qui s'y trouve déjà.
    pub fn template_at(&mut self, i: usize, t: f64) {
        let t = t + self.outside();
        let first = self.doc.bare();
        let from = if first { 0.0 } else { t.max(0.0) };
        let on_film = motion_core::templates::ALL[i].group == motion_core::templates::ON_FILM;
        let over = on_film && self.doc.project.on_film(from);
        let to = self.doc.lay_template(i, from);
        self.doc.tidy();
        self.seek(from + look_of(&self.doc.project, from, to));
        if !first {
            self.preview_span(from, to);
        }
        self.say(match (over, on_film) {
            (true, _) => "Posé sur ta vidéo, qui continue dessous. Double-clique sur un texte pour le changer.",
            (_, true) => "Posé sur les pistes. Il n'y a pas ici de vidéo qui remplit l'image : glisse la tienne sur la photo.",
            _ => "Posé sur les pistes. Ses calques bougent ensemble ; clic droit dessus, « Délier », pour les séparer.",
        });
    }

    /// Le système n'annonce « coller » que si son presse-papiers est rempli : on y met le nom.
    pub fn copy(&mut self, ctx: &egui::Context) {
        if let Some(name) = self.doc.copy(self.time) {
            ctx.copy_text(if name.is_empty() { "Hetsika".into() } else { name });
        }
    }

    /// Colle à la tête de lecture.
    pub fn paste(&mut self) {
        self.doc.paste(self.time);
    }

    /// Choisit un son à ajouter, ou à mettre à la place du son `on`.
    pub fn ask_sound(&mut self, on: Option<u64>) {
        self.ask(move |d, tx| {
            let d = d.set_title("Choisir une musique, un son, ou une vidéo dont on prend le son").add_filter("Sons et vidéos", &heard());
            if let Some(p) = d.pick_file() {
                _ = tx.send(FileMsg::Sound(mine::read(&p), on, None));
            }
        });
    }

    /// Prend le son d'un clip vidéo pour en faire un son à part. `keep` : le clip reste, muet. Sinon il s'en va,
    /// et son son se pose à l'instant `at`.
    pub fn take_sound(&mut self, id: u64, keep: bool, at: Option<f64>) {
        let l = self.doc.project.layer(id);
        let Some((l, v)) = l.and_then(|l| Some((l, self.doc.video_of(l)?.clone()))) else { return };
        let Some(take) = l.take().cloned() else { return };
        if !v.has_sound() {
            return self.fail(if v.is_lost() { "Retrouve d'abord le fichier de cette vidéo." } else { "Cette vidéo n'a pas de son." });
        }
        let (job, name) = (Apart { id, take, len: l.len(), keep, at }, l.name.clone());
        self.say("Je prends le son de la vidéo…");
        self.in_background(move |tx| {
            let work = std::panic::AssertUnwindSafe(|| Audio::of_take(&v, &job.take, job.len, &name));
            let r = std::panic::catch_unwind(work).unwrap_or_else(|_| Err("Le son de cette vidéo ne se lit pas.".into()));
            _ = tx.send(FileMsg::Apart(job, r.map(|(a, from)| (Arc::new(a), from))));
        });
    }

    fn sound_apart(&mut self, job: Apart, r: Result<(Arc<Audio>, f64), String>) {
        let (a, from) = match r {
            Ok(r) => r,
            Err(e) => return self.fail(e),
        };
        let Some(now) = self.doc.project.layer(job.id).and_then(|l| Some((l.take()?.clone(), l.len()))) else { return };
        // Réglé entre-temps : ce qu'on a pris n'est plus ce qu'on entend.
        if now != (job.take, job.len) {
            return self.take_sound(job.id, job.keep, job.at);
        }
        if self.doc.detach(job.id, a, from, job.keep, job.at).is_some() {
            self.say(if job.keep { "Le son est en bas, à part : la vidéo ne garde que ses images." } else { "Il ne reste que le son, en bas." });
        }
    }

    pub fn ask_export_path(&mut self, current: PathBuf, png: bool) {
        self.ask(move |d, tx| {
            let mut d = d.set_title("Où enregistrer ?");
            if let Some(dir) = current.parent() {
                d = d.set_directory(dir);
            }
            if let Some(n) = current.file_name() {
                d = d.set_file_name(n.to_string_lossy());
            }
            d = if png { d.add_filter("Image PNG", &["png"]) } else { d.add_filter("Vidéo MP4", &["mp4"]) };
            if let Some(p) = d.save_file() {
                _ = tx.send(FileMsg::ExportTo(p.with_extension(if png { "png" } else { "mp4" })));
            }
        });
    }

    pub(crate) fn ask_save(&mut self, name: String, dir: Option<PathBuf>) {
        self.ask(move |d, tx| {
            let mut d = d.set_title("Enregistrer le projet").add_filter("Projet Hetsika", &["motion"]).set_file_name(name);
            if let Some(dir) = dir {
                d = d.set_directory(dir);
            }
            if let Some(p) = d.save_file() {
                _ = tx.send(FileMsg::Save(p.with_extension("motion")));
            }
        });
    }

    pub(crate) fn proceed(&mut self, next: Next) {
        self.dialog = Dialog::None;
        // Redémarrer depuis l'accueil ne règle rien : un travail retrouvé doit l'être encore après.
        if self.open || next != Next::Restart {
            forget_recovery();
        }
        match next {
            Next::Home => {
                self.open = false;
                self.play = None;
                self.engine.close();
            }
            Next::Open(p) => self.load(&p),
            Next::Quit => self.quit = true,
            Next::Restart => {
                let aside = data_dir().is_some_and(|d| d.join(AGAIN).exists());
                update::again(self.doc.path.clone().filter(|_| self.open && !aside));
                self.quit = true;
            }
        }
    }

    // ------------------------------------------------------------ temps

    pub fn frame_len(&self) -> f64 {
        1.0 / preview_fps(&self.doc.project) as f64
    }

    /// Place la tête de lecture, calée sur une image.
    pub fn seek(&mut self, t: f64) {
        self.play = None;
        let f = self.frame_len();
        let last = (self.doc.project.duration() - f).max(0.0);
        self.time = ((t / f).round() * f).within(0.0, last);
        self.follow();
    }

    /// Ce qu'on règle concerne l'instant affiché.
    fn follow(&mut self) {
        self.doc.now = self.time;
    }

    /// Vrai pendant la lecture de la vidéo, faux pendant un court extrait.
    pub fn reading(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.back.is_none())
    }

    pub fn toggle_play(&mut self) {
        // Lancer la vidéo fait taire le son qu'on écoutait ; pendant qu'elle joue, on peut en écouter un autre.
        self.player.hush();
        self.mine.ear = None;
        if self.play.take().is_none() {
            let d = self.doc.project.duration();
            let from = if self.time >= d - self.frame_len() * 1.5 { 0.0 } else { self.time };
            self.play = Some(Play { since: Instant::now(), from, range: (0.0, d), back: None, loud: true });
        } else {
            self.seek(self.time);
        }
    }

    /// Cale la vidéo sur les temps de la musique `id`.
    pub fn sync(&mut self, id: u64) {
        let Some(b) = self.doc.sound_mut(id).cloned().and_then(|s| self.doc.project.beat_of(&s)) else { return };
        let before = self.doc.project.duration();
        match self.doc.project.sync(id) {
            Ok(true) => {
                self.play = None;
                self.seek(self.time);
                let (bpm, after) = (sounds::tempo(b), self.doc.project.duration());
                self.say(format!("Vidéo calée sur {bpm} temps par minute : {before:.1} s → {after:.1} s"));
            }
            Ok(false) => self.say("Tout est déjà sur le rythme"),
            Err(e) => self.fail(e),
        }
    }

    /// Joue un extrait, sans le son, puis revient à l'image de départ.
    pub fn preview(&mut self, a: f64, b: f64) {
        let d = self.doc.project.duration();
        let (a, b) = (a.within(0.0, d), b.within(0.0, d - 0.001));
        let back = self.play.as_ref().and_then(|p| p.back).unwrap_or(self.time);
        self.play = Some(Play { since: Instant::now(), from: a, range: (a, b), back: Some(back), loud: false });
    }

    /// Fait entendre le passage de la vidéo qui entoure un mot, puis revient à l'image de départ.
    pub fn preview_word(&mut self, t: f64) {
        self.preview_span((t - 0.7).max(0.0), t + 0.6);
    }

    /// Joue un passage de la vidéo avec le son, puis revient à l'image de départ.
    pub fn preview_span(&mut self, a: f64, b: f64) {
        let b = b.min(self.doc.project.duration() - 0.001);
        self.player.hush();
        self.mine.ear = None;
        self.play = Some(Play { since: Instant::now(), from: a, range: (a, b), back: Some(self.time), loud: true });
    }

    /// Joue une transition avec le son, et un peu de ce qu'elle relie, puis revient à l'image de départ.
    pub fn show_join(&mut self, on: Hook) {
        let Hook::Enter(id) = on else { return };
        let Some((a, b)) = self.doc.span_of(id).map(|(a, b)| ((a - 0.4).max(0.0), b + 0.4)) else { return };
        let back = self.play.as_ref().and_then(|p| p.back).unwrap_or(self.time);
        self.preview_span(a, b);
        self.play.iter_mut().for_each(|p| p.back = Some(back));
    }

    /// Pose une transition et la montre.
    pub fn join(&mut self, kind: TransitionKind, at: f64) {
        let on = self.doc.join(kind, at, self.library.noisy);
        self.say(format!("« {} » : {}", kind.label(), joint_name(at)));
        self.show_join(on);
    }

    /// Joue le moment où tombe un bruitage, avec le son.
    pub fn preview_sound(&mut self, id: u64) {
        // Pendant la lecture, il s'entendra à son tour.
        if self.reading() {
            return;
        }
        let Some((s, t)) = self.doc.sound_mut(id).cloned().and_then(|s| Some((s.clone(), s.struck()?))) else { return };
        let end = self.doc.sound_end(&s);
        let a = s.start.max(t - 1.6);
        let b = end.min(t + 1.8).max(a + 0.4).min(self.doc.project.duration() - 0.001);
        let back = self.play.as_ref().and_then(|p| p.back).unwrap_or(self.time);
        self.player.hush();
        self.mine.ear = None;
        self.play = Some(Play { since: Instant::now(), from: a, range: (a, b), back: Some(back), loud: true });
    }

    /// Après un changement d'animation : montre tout de suite ce que ça donne.
    pub fn preview_drag(&mut self, item: Drag) {
        let Some(l) = self.doc.layer() else { return };
        let (start, end, rest) = (l.start, l.end, l.rest_time());
        match item {
            Drag::Enter(_) => self.preview(start, rest + 0.35),
            Drag::Exit(_) => {
                let d = l.exit.as_ref().map_or(0.5, |m| m.dur as f64);
                self.preview(end - d - 0.3, end);
            }
            Drag::Loop(_) => self.preview(rest, rest + 2.0),
            Drag::Act(_) | Drag::Mood(_) | Drag::Own(_) => {
                let from = self.time.within(start, end);
                self.preview(from, (from + 2.5).min(end));
            }
            Drag::Effect(Effect::Shine) => self.preview(rest, rest + 2.0),
            Drag::Effect(Effect::Marker) => {
                let Some(m) = &l.marker else { return };
                let from = start + m.delay as f64;
                self.preview(from - 0.2, from + m.dur as f64 + 0.8);
            }
            Drag::Effect(Effect::Ramp(_)) => {
                let Some((t, total)) = l.take().cloned().zip(self.doc.video().map(|v| v.duration)) else { return };
                let Some(r) = t.ramp else { return };
                let at = start + t.when(r.at, total);
                self.show_film(r.at);
                let (a, b) = (at - t.between(r.at - r.size, r.at) - 0.3, at + t.between(r.at, r.at + r.size) + 0.3);
                self.preview(a.max(start), b.min(end));
            }
            Drag::Effect(e) if e.speed().is_some() => self.preview(rest, rest + 2.5),
            Drag::Effect(Effect::Steady) => {
                self.show = Some(&["Stabiliser"]);
                self.say("La vidéo tremble moins. La force se règle à droite.");
            }
            Drag::Effect(Effect::Neat) => {
                self.show = Some(&["Enlever le grain"]);
                self.say("Le grain s'en va, les détails restent. La force se règle à droite.");
            }
            Drag::Effect(Effect::Fine) => {
                self.show = Some(&["Agrandir en qualité"]);
                self.say("Les contours restent nets en grand. La netteté se règle à droite.");
            }
            Drag::Effect(Effect::Center) => {
                self.show = Some(&["Garder au centre"]);
                self.say("Les personnes restent au milieu. Pour un autre sujet\u{a0}: « Choisir le sujet… » à droite.");
            }
            _ => {}
        }
    }

    /// Affiche l'instant `u` de la vidéo choisie, ou l'image la plus proche que son clip montre.
    pub fn show_film(&mut self, u: f64) {
        let Some((l, v)) = self.doc.layer().zip(self.doc.video()) else { return };
        let Some(t) = l.take() else { return };
        let x = l.start + t.when(u, v.duration).within(0.0, (l.len() - self.frame_len()).max(0.0));
        self.seek(x);
    }

    fn advance(&mut self) {
        let Some(p) = &self.play else { return };
        let t = p.from + p.since.elapsed().as_secs_f64();
        if t < p.range.1 {
            self.time = t;
        } else if let Some(b) = p.back {
            self.seek(b);
            return;
        } else if self.looping {
            self.play = Some(Play { since: Instant::now(), from: p.range.0, range: p.range, back: None, loud: true });
            self.time = 0.0;
        } else {
            self.seek(p.range.1);
            return;
        }
        self.follow();
    }

    // ------------------------------------------------------------ dépôts

    /// Applique à un calque ce qui vient d'être déposé dessus (ou cliqué).
    pub fn drop_on(&mut self, id: u64, item: Drag) {
        // Ces trois-là ouvrent leur propre travail, sur un seul calque.
        let one = matches!(item, Drag::Effect(Effect::Depth | Effect::Behind | Effect::Wipe));
        let common = matches!(item, Drag::Effect(_) | Drag::Enter(_) | Drag::Exit(_) | Drag::Loop(_));
        if self.doc.crowd() && self.doc.has(id) && common && !one {
            return self.drop_on_all(item);
        }
        self.doc.choose(Some(id));
        let still = |k: &Kind| matches!(k, Kind::Image(i) if i.video.is_none());
        if item == Drag::Effect(Effect::Behind) && self.doc.layer().is_some_and(|l| item_suits(l) && !still(&l.kind)) {
            return self.slip(id);
        }
        if let Drag::Effect(e @ (Effect::Depth | Effect::Behind)) = item {
            return self.deepen(id, e == Effect::Behind);
        }
        if item == Drag::Effect(Effect::Wipe) {
            return self.open_wipe(id);
        }
        let own = if let Drag::Own(own) = item { self.folk.act(own).cloned() } else { None };
        let r = match own {
            Some(a) => self.doc.act_out(id, self.time, a.poses, a.again),
            None => self.doc.apply(id, item, self.time),
        };
        match r {
            None => self.preview_drag(item),
            Some(why) => self.fail(why),
        }
    }

    /// Glisse un titre dans la vidéo : derrière les immeubles et les arbres, ou derrière une personne.
    fn slip(&mut self, id: u64) {
        let film = matches!(self.doc.scene().layer(id).map(|l| &l.kind), Some(Kind::Image(_)));
        let r = match film {
            true => self.doc.title_in(id, self.time).ok_or("Ce titre n'a pas pu se glisser dans la vidéo"),
            false => self.doc.tuck(id, self.time).map(|t| (id, t)),
        };
        match r {
            Err(why) => self.fail(why),
            Ok((title, tuck)) => {
                let behind = if tuck == motion_core::Tuck::Sky { "le décor" } else { "la personne" };
                self.say(match film {
                    true => format!("Écris ton titre à droite : il passe derrière {behind}."),
                    false => format!("Il passe derrière {behind}. Tu peux changer à droite."),
                });
                if let Some(l) = self.doc.scene().layer(title) {
                    let (from, to) = (l.start, l.end.min(l.start + 4.0));
                    self.preview(from, to);
                }
            }
        }
    }

    /// Donne un effet à tous les calques choisis. Ceux à qui il ne va pas restent comme ils sont.
    fn drop_on_all(&mut self, item: Drag) {
        let (now, mut done, mut why) = (self.time, 0, None);
        self.doc.each(&self.doc.flock(), |d| {
            let Some(id) = d.sel else { return };
            match d.apply(id, item, now) {
                None => done += 1,
                bad => why = bad,
            }
        });
        match why {
            Some(why) if done == 0 => self.fail(why),
            _ => self.preview_drag(item),
        }
    }

    /// Sépare le sujet d'une photo de son décor. Le trou se rebouche hors de l'interface, en quelques secondes.
    fn deepen(&mut self, id: u64, title: bool) {
        let a = match self.doc.splittable(id) {
            Ok(a) => a,
            Err(why) => return self.fail(why),
        };
        if let Some(back) = self.doc.backing(id) {
            // Déjà fait : il ne manque que le titre, ou la caméra.
            let Some(Kind::Image(i)) = self.doc.scene().layer(back).map(|l| &l.kind) else { return };
            let ready = self.doc.project.assets[&i.asset].clone();
            return self.deepened(id, ready, title);
        }
        if self.splitting.is_some() {
            return self.fail("Une photo est déjà en préparation : encore un instant.");
        }
        self.splitting = Some(id);
        self.in_background(move |tx| {
            let work = std::panic::AssertUnwindSafe(|| a.backdrop().map(Arc::new));
            let r = std::panic::catch_unwind(work).unwrap_or_else(|_| Err("Cette photo n'a pas pu être séparée".into()));
            _ = tx.send(FileMsg::Split(id, a, title, r));
        });
    }

    /// Rebouche le décor d'une photo qu'on vient de remplacer. Une seule à la fois.
    fn refresh_backdrop(&mut self) {
        if self.splitting.is_some() || self.ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let Some((back, a)) = self.doc.stale() else { return };
        self.splitting = Some(back);
        self.in_background(move |tx| {
            let work = std::panic::AssertUnwindSafe(|| a.backdrop().map(Arc::new));
            let r = std::panic::catch_unwind(work).unwrap_or_else(|_| Err("Cette photo n'a pas pu être séparée de son décor".into()));
            _ = tx.send(FileMsg::Backed(back, a, r));
        });
    }

    fn deepened(&mut self, id: u64, back: Arc<Asset>, title: bool) {
        self.doc.deepen(id, back, title);
        match title {
            true => self.say("Écris ton titre à droite : il passe derrière le sujet."),
            false => self.say("Le sujet est devant, le décor derrière : choisis un autre mouvement de caméra à droite si tu veux."),
        }
        let (from, long) = self.doc.reel();
        self.preview(from, from + long.min(6.0));
    }

    /// Lit un bruitage hors de l'interface, puis l'écoute, le pose ou le met à la place d'un autre.
    pub fn sound_item(&mut self, item: Drag, then: Then) {
        let path = match item {
            Drag::Sfx(_) => None,
            Drag::Mine(id) => match self.mine.get(id) {
                Some(m) => Some(m.path.clone()),
                None => return self.fail("Ce son n'est plus dans « Mes sons »"),
            },
            _ => return,
        };
        self.in_background(move |tx| {
            let read = |p: PathBuf| mine::read(&p).map(|a| (a.clone(), a.strong(0.0, a.duration())));
            let r = match (item, path) {
                (Drag::Sfx(s), _) => Ok(cue::ready(s)),
                (_, Some(p)) => read(p),
                _ => return,
            };
            _ = tx.send(FileMsg::Cue(r, then));
        });
    }

    fn cue_ready(&mut self, a: Arc<Audio>, hit: f64, then: Then) {
        match then {
            Then::Listen(d) => {
                // Un extrait en cours s'arrête : on ne veut entendre que ce son.
                if self.play.as_ref().is_some_and(|p| p.back.is_some()) {
                    self.seek(self.play.as_ref().and_then(|p| p.back).unwrap_or(self.time));
                }
                self.mine.ear = Some((d, Instant::now(), a.duration()));
                self.player.listen(a);
            }
            Then::Put(on, at) if self.open => {
                let on = on.filter(|h| self.doc.project.moment(*h).is_some());
                if on.is_none() && a.duration() > motion_core::audio::MUSIC {
                    // Un long fichier posé librement est une musique, avec sa ligne et son rythme.
                    self.doc.add_sound(a, None, at);
                    return;
                }
                let name = a.name.clone();
                let id = self.doc.add_cue(a, hit, on, at);
                if let Some(h) = on {
                    let what = self.hook_name(h);
                    self.say(format!("« {name} » : {what}"));
                }
                self.preview_sound(id);
            }
            Then::Swap(id) if self.open => {
                self.doc.swap_cue(id, a, hit);
                self.preview_sound(id);
            }
            _ => {}
        }
    }

    /// Ce qu'accompagne un bruitage, en toutes lettres.
    pub fn hook_name(&self, h: Hook) -> String {
        let layer = |id: u64| {
            let l = self.doc.project.find(id);
            let name = l.map_or("ce calque", |l| l.name.lines().next().unwrap_or_default());
            let short: String = name.chars().take(28).collect();
            if short.len() < name.len() { format!("{short}…") } else { short }
        };
        match h {
            Hook::Enter(id) if self.doc.project.find(id).is_some_and(|l| matches!(l.kind, Kind::Pass(_))) => {
                format!("avec la transition « {} »", layer(id))
            }
            Hook::Enter(id) => format!("à l'arrivée de « {} »", layer(id)),
            Hook::Exit(id) => format!("au départ de « {} »", layer(id)),
            Hook::Scene(_) => "avec la transition".into(),
        }
    }

    /// Choisit des fichiers à garder dans « Mes sons ».
    pub fn ask_mine(&mut self) {
        self.ask(|d, tx| {
            let d = d.set_title("Choisir un ou plusieurs sons à garder").add_filter("Sons et vidéos", &heard());
            if let Some(list) = d.pick_files() {
                _ = tx.send(FileMsg::Keep(list));
            }
        });
    }

    /// Range des fichiers, ou tous les sons d'un dossier, dans « Mes sons ».
    fn keep_sounds(&mut self, from: Vec<PathBuf>) {
        self.library.own = true;
        self.say("Copie dans « Mes sons »…");
        self.in_background(move |tx| {
            let (home, mut n, mut bad) = (mine::dir(), 0, Vec::new());
            for f in mine::gather(&from) {
                match mine::keep(&home, &f) {
                    Ok((p, shape)) => {
                        n += 1;
                        _ = tx.send(FileMsg::Kept(p, shape));
                    }
                    Err(e) => bad.push(e),
                }
            }
            _ = tx.send(FileMsg::KeptAll(n, bad));
        });
    }

    /// Au premier passage dans l'onglet : liste « Mes sons », et dessine toutes les ondes en tâche de fond.
    pub fn open_mine(&mut self) {
        if std::mem::replace(&mut self.mine.seen, true) {
            return;
        }
        let mut list: Vec<(Drag, Option<PathBuf>)> = Sfx::all().map(|s| (Drag::Sfx(s), None)).collect();
        list.extend(mine::files(&mine::dir()).into_iter().map(|p| (self.mine.insert(p.clone()), Some(p))));
        let ctx = self.ctx.clone();
        self.in_background(move |tx| {
            for (d, p) in list {
                let a = match (d, p) {
                    (Drag::Sfx(s), _) => Ok(cue::ready(s).0),
                    (_, Some(p)) => mine::read(&p),
                    _ => continue,
                };
                _ = tx.send(FileMsg::Shape(d, a.map(|a| mine::Shape::of(&a))));
                ctx.request_repaint();
            }
        });
    }

    /// Retire un son de « Mes sons ». Le fichier d'origine et les projets qui s'en servent n'en savent rien.
    pub fn forget_mine(&mut self, id: u64) {
        let Some(i) = self.mine.list.iter().position(|m| m.id == id) else { return };
        let gone = std::fs::remove_file(&self.mine.list[i].path);
        if gone.is_err() && self.mine.list[i].path.exists() {
            return self.fail("L'ordinateur ne laisse pas retirer ce son pour le moment");
        }
        let m = self.mine.list.remove(i);
        self.mine.shapes.remove(&Drag::Mine(id));
        self.say(format!("« {} » est retiré de « Mes sons »", m.name));
    }

    /// Vrai quand un fichier tenu à la souris serait gardé dans « Mes sons ».
    pub fn over_mine(&self, ctx: &Context) -> bool {
        self.open
            && self.library.tab == library::Tab::Sounds
            && file_pos(ctx).is_some_and(|p| self.library.area.is_some_and(|a| a.contains(p)))
    }

    /// Clic dans la bibliothèque : agit sur la sélection, ou ajoute au centre.
    /// Pose un élément. Une étiquette lâchée sur une vidéo suit aussitôt ce qui est sous elle ;
    /// posée d'un clic, elle demande quoi suivre.
    pub fn insert(&mut self, e: Element, at: Option<motion_core::Vec2>) {
        if let Element::Decor(d) = e
            && let Some(id) = self.doc.move_to(d, self.time)
        {
            self.doc.choose(Some(id));
            return;
        }
        let t = if matches!(e, Element::Label | Element::Ground | Element::Banner(_) | Element::Decor(_)) { self.time } else { self.drop_time() };
        let id = self.doc.insert(e, at, t);
        self.doc.settle_new(id, t);
        if at.is_some() {
            self.doc.keep_seen(id, self.time);
        }
        self.caption_of(e, id, t);
        self.doc.tidy();
        self.show_at(t);
        self.write_name(id);
        if e == Element::List {
            crate::ui::listing::write(self, id, None);
        }
        if e == Element::Label {
            let now = self.time;
            match at {
                Some(p) if self.doc.ground(id, (p.x, p.y), now).is_some() => self.tie(id, (p.x, p.y)),
                Some(_) => {}
                None => self.ask_object(id),
            }
        }
    }

    /// Montre un bandeau de nom une fois entré, et attend qu'on écrive le nom.
    pub fn write_name(&mut self, id: u64) {
        let Some(l) = self.doc.scene().layer(id).filter(|l| matches!(l.kind, Kind::Banner(_))) else { return };
        let (from, rest) = (l.start, l.rest_time());
        if self.play.is_none() && (from - 0.05..rest).contains(&self.time) {
            self.seek(rest);
        }
        self.focus_text = true;
    }

    /// Demande de cliquer sur l'objet qu'un calque doit suivre.
    pub fn ask_object(&mut self, id: u64) {
        if !self.doc.has_ground(id) {
            return;
        }
        if self.play.is_some() {
            self.seek(self.time);
        }
        self.stage.aim = Some(id);
    }

    /// Demande de cliquer sur ce qu'un calque doit garder au milieu.
    pub fn ask_subject(&mut self, id: u64, fix: bool) {
        if self.play.is_some() {
            self.seek(self.time);
        }
        let Some((from, to)) = self.doc.scene().layer(id).map(|l| (l.start, l.end)) else { return };
        if !(from..to).contains(&self.time) {
            self.seek(from);
        }
        self.stage.star = Some((id, fix));
    }

    /// Garde au milieu ce qui vient d'être montré.
    pub fn star(&mut self, id: u64, m: video::Mark, fix: bool) {
        if let Err(why) = self.doc.center_on(id, m, fix) {
            self.fail(why);
        }
    }

    /// Accroche un calque à l'objet qui est sous ce point, et commence à le suivre.
    pub fn tie(&mut self, id: u64, at: (f32, f32)) {
        let now = self.time;
        if let Err(why) = self.doc.attach(id, at, now) {
            return self.fail(why);
        }
        // Encore en train de se dessiner, l'étiquette ne se verrait pas : on avance jusqu'à la voir entière.
        if let Some(rest) = self.doc.scene().layer(id).map(|l| l.rest_time()).filter(|t| *t > now) {
            self.seek(rest);
        }
    }

    /// Pose une caméra à la tête de lecture, ou change le mouvement de celle qui y est, et le montre.
    pub fn film(&mut self, kind: Option<Move>) {
        self.outside();
        let r = self.doc.film(kind);
        self.filmed(r, kind);
    }

    /// La même, à l'instant `t` et sur cette piste.
    pub fn film_at(&mut self, kind: Option<Move>, t: f64, row: Option<usize>) {
        let t = t + self.outside();
        let r = self.doc.film_at(t, row).and_then(|id| self.doc.film_with(id, kind));
        if r.is_ok() {
            self.doc.tidy();
            self.show_at(self.doc.reel().0);
        }
        self.filmed(r, kind);
    }

    fn filmed(&mut self, r: Result<(), &'static str>, kind: Option<Move>) {
        let (from, long) = self.doc.reel();
        match r {
            Err(why) => self.fail(why),
            Ok(()) if kind.is_some() => self.preview(from, from + long.min(6.0)),
            Ok(()) => self.say("Place la tête de lecture, puis déplace la caméra sur l'image : une image clé se pose toute seule."),
        }
    }

    /// Met la caméra dans cette pose, à l'instant affiché.
    pub fn steer(&mut self, to: Pose) {
        let ready = self.doc.camera().and_then(|c| c.make);
        self.doc.put_pose(self.time, to);
        // Une suite de crans de molette compte pour une seule étape d'annulation.
        self.typed = Some(Instant::now());
        if let Some(m) = ready {
            self.say(format!("« {} » devient libre : ses images clés sont dans la timeline.", m.kind.label()));
        }
    }

    pub fn use_item(&mut self, item: Drag) {
        // Un modèle et une caméra vont dans la vidéo, pas dans un bloc.
        if matches!(item, Drag::Template(_) | Drag::Model(_) | Drag::Camera(_)) {
            self.outside();
        }
        match item {
            Drag::Camera(m) => self.film(m),
            Drag::Pass(k) => match self.doc.near_cut(self.time) {
                Some(at) => self.join(k, at),
                None => self.fail(NO_CUT),
            },
            // Un second clic arrête un son long ; un bruitage repart du début.
            Drag::Sfx(_) | Drag::Mine(_) => match self.mine.ear.take() {
                Some((d, since, secs)) if d == item && secs > 4.0 && since.elapsed().as_secs_f64() < secs => self.player.hush(),
                _ => self.sound_item(item, Then::Listen(item)),
            },
            Drag::Element(e) => {
                self.insert(e, None);
            }
            Drag::Template(i) => self.template_at(i, self.drop_time()),
            Drag::Model(id) => self.use_model(id, own::To::Here(self.drop_time())),
            Drag::Folk(id) => self.add_person(id, None),
            Drag::Act(_) | Drag::Mood(_) | Drag::Own(_) => match self.doc.actor(self.time) {
                Some(id) => self.drop_on(id, item),
                None => self.fail(crate::folk::NONE),
            },
            _ => match self.doc.sel.filter(|_| self.doc.layer().is_some()) {
                Some(id) => self.drop_on(id, item),
                None => self.fail("Choisis d'abord un calque, ou glisse l'effet dessus"),
            },
        }
    }

    // ------------------------------------------------------------ clavier

    /// Passe à un autre format, avec sa mise en page.
    pub fn reshape(&mut self, a: Aspect) {
        let (w, h) = a.size();
        self.outside();
        self.doc.project.turn(w, h);
        self.seek(self.time);
    }

    pub fn open_export(&mut self) {
        if self.open {
            self.outside();
            self.play = None;
            self.doc.commit();
            // Un film où rien ne remplit l'image est fait pour être posé sur autre chose.
            let p = &self.doc.project;
            self.export.settings.transparent = !p.scenes[0].layers.iter().any(|l| l.visible && crate::track::fills(p, l));
            self.export.shapes = export::Shapes::of(p, self.doc.aspect());
            self.dialog = Dialog::Export;
        }
    }

    // ------------------------------------------------------------ fichiers reçus

    fn receive(&mut self, ctx: &Context) {
        while let Ok(m) = self.files.1.try_recv() {
            match m {
                FileMsg::Closed => {
                    self.asking = false;
                    // Dialogue annulé : on oublie l'action qui attendait l'enregistrement.
                    self.after_save = None;
                }
                FileMsg::Cube(p, c) => self.style_read(p, c),
                FileMsg::Cubes(new, bad) => self.styles_kept(new, bad),
                FileMsg::Model(p, light, said) => self.model_kept(p, light, said),
                FileMsg::Models(list) => self.import_models(list),
                FileMsg::Laid(Ok(p), to) => self.model_ready(*p, to),
                FileMsg::Laid(Err(e), _) => self.fail(e),
                FileMsg::Told(Err(e)) => self.fail(e),
                FileMsg::Told(Ok(s)) => self.say(s),
                FileMsg::Open(p) => self.leave(Next::Open(p)),
                FileMsg::Save(p) => self.save_to(p),
                FileMsg::ExportTo(p) => self.export.path = Some(p),
                FileMsg::Media(Ok(m), on, at) if self.open => self.add(m, on, at),
                FileMsg::Media(Ok(_), ..) => {}
                FileMsg::Placed(list, spot) => {
                    if self.open {
                        self.place(list, spot);
                    }
                }
                FileMsg::Cards(list, bad, extra) => {
                    if self.open {
                        self.pour(list, bad, extra);
                    }
                }
                FileMsg::Found(Ok(Media::Video(v)), lost) if self.open => self.found(&lost, v),
                FileMsg::Found(Ok(_), _) => {}
                FileMsg::Cue(Ok((a, hit)), then) => self.cue_ready(a, hit, then),
                FileMsg::Cue(Err(e), _) => self.fail(e),
                FileMsg::Backed(back, a, r) => {
                    self.splitting = None;
                    if self.open {
                        self.doc.backed(back, &a, r.as_ref().ok().cloned());
                        if let Err(e) = r {
                            self.fail(format!("{e} : elle reste entière."));
                        }
                    }
                }
                FileMsg::Split(id, a, title, r) => {
                    self.splitting = None;
                    // Entre-temps, le calque a pu partir, ou changer de photo.
                    let same = self.open && self.doc.splittable(id).is_ok_and(|x| Arc::ptr_eq(&x, &a));
                    match r {
                        Ok(back) if same => self.deepened(id, back, title),
                        Err(e) if same => self.fail(e),
                        _ => {}
                    }
                }
                FileMsg::Keep(list) => self.keep_sounds(list),
                FileMsg::Kept(p, shape) => {
                    let d = self.mine.insert(p);
                    self.mine.shapes.insert(d, Ok(shape));
                }
                FileMsg::KeptAll(n, bad) => match (n, bad.first()) {
                    (0, None) => self.fail("Aucun son dans ce dossier"),
                    (_, Some(e)) if bad.len() == 1 => self.fail(e.clone()),
                    (_, Some(_)) => self.fail(format!("{n} sons gardés, {} illisibles", bad.len())),
                    (1, _) => self.say("Gardé dans « Mes sons »"),
                    _ => self.say(format!("{n} sons gardés dans « Mes sons »")),
                },
                FileMsg::Shape(d, s) => _ = self.mine.shapes.insert(d, s),
                FileMsg::Sound(Ok(a), on, at) if self.open => {
                    let cue = on.filter(|id| self.doc.sound_mut(*id).is_some_and(|s| s.cue.is_some()));
                    if let Some(id) = cue {
                        self.doc.add_sound(a, on, 0.0);
                        self.preview_sound(id);
                        continue;
                    }
                    let beat = a.rhythm.beat.map(|b| format!("Rythme trouvé : {} temps par minute. ", sounds::tempo(b)));
                    let id = self.doc.add_sound(a, on, at.unwrap_or(self.time));
                    if let Some(t) = at {
                        self.doc.lay_sound(id, t);
                    }
                    self.doc.tidy();
                    let text = beat.unwrap_or_default();
                    if !text.is_empty() {
                        self.say(text.trim_end().trim_end_matches('.').to_string());
                    }
                }
                FileMsg::Apart(job, r) => {
                    if self.open {
                        self.sound_apart(job, r);
                    }
                }
                FileMsg::Sound(Ok(_), ..) => {}
                FileMsg::Montage(m) => montage::hear(self, m),
                FileMsg::Shorts(m) => shorts::hear(self, m),
                FileMsg::Service(m) => service::hear(self, m),
                FileMsg::Voice(Ok(a)) => self.voice.iter_mut().for_each(|s| s.take(a.clone())),
                FileMsg::Voice(Err(e)) => self.fail(e),
                FileMsg::Sound(Err(e), ..) => self.fail(e),
                FileMsg::Media(Err(e), ..) | FileMsg::Found(Err(e), _) => self.fail(e),
            }
        }
        // Fichiers glissés depuis l'Explorateur.
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        // Un modèle reçu va dans « Mes modèles », où qu'on le lâche.
        let (own, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| own::is_model(f.path()));
        if !own.is_empty() {
            self.import_models(own.iter().map(|f| f.path().to_path_buf()).collect());
        }
        if files.is_empty() {
            return;
        }
        if self.dialog == Dialog::Montage {
            let list: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
            return montage::add(self, &list);
        }
        if self.dialog == Dialog::Voice {
            // Un enregistrement lâché sur la fenêtre « Ma voix » est cette voix.
            let list = files.iter().map(|f| f.path().to_path_buf());
            if let Some(p) = list.into_iter().find(|p| is_sound(p) || is_video(p)) {
                self.in_background(move |tx| _ = tx.send(FileMsg::Voice(mine::read(&p))));
            }
            return;
        }
        if self.color.open {
            // Ni timeline ni bibliothèque ici : on ne lâche que des styles.
            let list: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
            if list.iter().any(|p| p.is_dir() || crate::grade::is_cube(p)) {
                self.in_background(move |tx| keep_styles(&list, &tx));
            } else {
                self.fail("Reviens à « Montage » pour ajouter ce fichier. Ici, on peut lâcher des styles .cube, ou leur dossier.");
            }
            return;
        }
        if self.over_mine(ctx) {
            let list: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
            let list: Vec<PathBuf> = list.into_iter().filter(|p| p.is_dir() || is_sound(p) || is_video(p)).collect();
            if !list.is_empty() {
                return self.keep_sounds(list);
            }
        }
        let spot = file_pos(ctx);
        if let Some(on) = spot.filter(|_| self.open).and_then(|m| self.timeline.spot(m)) {
            let list: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).collect();
            if !list.iter().any(|p| is_project(p)) {
                return self.drop_files(list, on);
            }
        }
        let at = spot.and_then(|p| self.stage.to_project(p));
        // Seule la première vidéo prend la place de la photo visée.
        let mut on = spot.filter(|_| self.open).and_then(|p| stage::photo_at(self, p));
        // Dans une traversée, tout le lot rejoint le nuage ; un fichier seul prend la place de la carte visée.
        let lot: Vec<PathBuf> = files.iter().map(|f| f.path().to_path_buf()).filter(|p| !is_project(p) && !is_sound(p)).collect();
        let pours = self.open && self.doc.travels() && !lot.is_empty();
        if pours && (lot.len() > 1 || on.is_none() || lot[0].is_dir()) {
            if lot.len() > 3 || lot[0].is_dir() {
                self.say("Lecture de tes photos et de tes vidéos…");
            }
            self.in_background(move |tx| _ = tx.send(read_cards(&lot)));
        } else if pours {
            let on = on.take();
            self.in_background(move |tx| _ = tx.send(FileMsg::Media(read_media(&lot[0]), on, at)));
        }
        for f in files {
            let p = f.path().to_path_buf();
            if is_project(&p) {
                self.leave(Next::Open(p));
            } else if let Some(id) = spot.filter(|_| self.open && is_sound(&p)).and_then(|s| stage::layer_at(self, s)) {
                // Lâché sur un calque, un son s'y attache.
                self.in_background(move |tx| {
                    let r = mine::read(&p).map(|a| (a.clone(), a.strong(0.0, a.duration())));
                    _ = tx.send(match r {
                        // Une musique reste une musique, où qu'on la lâche.
                        Ok((a, _)) if a.duration() > motion_core::audio::MUSIC => FileMsg::Sound(Ok(a), None, None),
                        r => FileMsg::Cue(r, Then::Put(Some(Hook::Enter(id)), 0.0)),
                    });
                });
            } else if self.open && is_sound(&p) {
                self.in_background(move |tx| _ = tx.send(FileMsg::Sound(mine::read(&p), None, None)));
            } else if self.open && !pours {
                let on = if is_video(&p) { on.take() } else { None };
                self.in_background(move |tx| _ = tx.send(service::media(&p, on, at)));
            }
        }
    }

    /// Fichiers lâchés sur la timeline : les images vont où on les lâche, les sons sur leurs pistes. Lâchée sur les
    /// sons, une vidéo ne donne que le sien.
    fn drop_files(&mut self, list: Vec<PathBuf>, on: Spot) {
        let (Spot::Track(t, _) | Spot::Sound(t)) = on;
        let (sounds, seen): (Vec<PathBuf>, Vec<PathBuf>) = list.into_iter().partition(|p| is_sound(p) || matches!(on, Spot::Sound(_)) && is_video(p));
        for p in sounds {
            self.in_background(move |tx| _ = tx.send(FileMsg::Sound(mine::read(&p), None, Some(t))));
        }
        if !seen.is_empty() {
            let seen = gather(&seen);
            if let ([one], Spot::Track(..)) = (&seen[..], on)
                && is_video(one)
            {
                let one = one.clone();
                self.in_background(move |tx| {
                    _ = tx.send(match service::whole(&one, service::MOST) {
                        Some(w) => FileMsg::Service(service::Msg::Open(w, service::Goal::Add(None, None))),
                        None => FileMsg::Placed(vec![read_media(&one)], on),
                    })
                });
                return;
            }
            self.in_background(move |tx| _ = tx.send(FileMsg::Placed(seen.iter().map(|p| read_media(p)).collect(), on)));
        }
    }

    // ------------------------------------------------------------ écran

    fn editor(&mut self, ui: &mut Ui) {
        let side = Frame::new().fill(PANEL);
        Panel::top("barre").exact_size(48.0).frame(side.inner_margin(Margin::symmetric(12, 0))).show(ui, |ui| {
            self.topbar(ui);
        });
        if self.color.open {
            color::show(self, ui);
            return self.zone_asks();
        }
        Panel::bottom("timeline")
            .resizable(true)
            .default_size(350.0)
            .size_range(230.0..=640.0)
            .frame(side)
            .show(ui, |ui| timeline::show(self, ui));
        Panel::left("bibliotheque")
            .resizable(true)
            .default_size(286.0)
            .size_range(230.0..=420.0)
            .frame(side)
            .show(ui, |ui| library::show(self, ui));
        Panel::right("reglages")
            .resizable(true)
            .default_size(318.0)
            .size_range(290.0..=440.0)
            .frame(side)
            .show(ui, |ui| inspector::show(self, ui));
        CentralPanel::no_frame().frame(Frame::new().fill(BG)).show(ui, |ui| stage::show(self, ui));
    }

    /// Ce que les outils d'étalonnage demandent à ce qui les entoure.
    fn zone_asks(&mut self) {
        if let Some((id, step)) = self.brush_zone.take() {
            self.play = None;
            self.doc.commit();
            match retouch::State::zone(self, id, step) {
                Ok(s) => (self.retouch, self.cut_for, self.dialog) = (Some(s), None, Dialog::Retouch),
                Err(why) => self.fail(why),
            }
        }
        if let Some((id, step, shape)) = self.follow_zone.take()
            && let Err(why) = self.doc.follow_shape(id, step, shape, self.time)
        {
            self.fail(why);
        }
    }

    /// Choisit des styles de couleurs faits pour un autre logiciel.
    pub fn ask_cube(&mut self) {
        self.ask(|d, tx| {
            let d = d.set_title("Choisir un ou plusieurs styles").add_filter("Style de couleurs", &["cube", "CUBE"]);
            if let Some(list) = d.pick_files() {
                keep_styles(&list, &tx);
            }
        });
    }

    pub fn save_cube(&mut self, g: &motion_core::Grade) {
        let (g, p) = (g.clone(), self.doc.project.clone());
        let name = format!("{}.cube", file_name(&format!("{} - couleurs", p.name)));
        self.ask(move |d, tx| {
            if let Some(to) = d.set_title("Enregistrer ce style").add_filter("Style de couleurs", &["cube"]).set_file_name(name).save_file() {
                let mut to = to;
                if to.extension().is_none_or(|e| !e.eq_ignore_ascii_case("cube")) {
                    to.as_mut_os_string().push(".cube");
                }
                let title = to.file_stem().map_or_else(|| "Style".into(), |s| s.to_string_lossy().into_owned());
                let r = std::fs::write(&to, crate::grade::as_cube(&title, &g, &p).text());
                _ = tx.send(FileMsg::Told(r.map(|_| "Style enregistré.".into()).map_err(|e| format!("Enregistrement impossible : {e}"))));
            }
        });
    }

    fn topbar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if icon_button(ui, Icon::Home, "Accueil").clicked() {
                self.leave(Next::Home);
            }
            let mut name = self.doc.project.name.clone();
            let w = 200.0;
            let e = TextEdit::singleline(&mut name)
                .desired_width(w)
                .font(FontId::new(14.0, bold()))
                .background_color(PANEL)
                .char_limit(80);
            if ui.add(e).on_hover_text("Nom du projet").changed() {
                self.doc.project.name = name;
            }
            ui.add_space(4.0);
            if ui.add_enabled_ui(self.doc.can_undo(), |ui| icon_button(ui, Icon::Undo, &say("Annuler (Ctrl+Z)"))).inner.clicked() {
                self.doc.undo();
                self.seek(self.time);
            }
            if ui.add_enabled_ui(self.doc.can_redo(), |ui| icon_button(ui, Icon::Redo, &say("Rétablir (Ctrl+Y)"))).inner.clicked() {
                self.doc.redo();
                self.seek(self.time);
            }
            ui.add_space(8.0);
            ui.scope(|ui| {
                ui.set_max_width(190.0);
                let mut on = self.color.open;
                if segmented(ui, &mut on, &[(false, "Montage"), (true, "Étalonnage")]) {
                    self.grade_space(on);
                }
            });
            ui.add_space(8.0);
            let now = self.doc.aspect();
            let label = Aspect::ALL.iter().find(|a| a.0 == now).map_or("Format", |a| a.1);
            ui.menu_button(format!("Format : {label}"), |ui| {
                for (a, name) in Aspect::ALL {
                    if ui.selectable_label(a == now, name).clicked() {
                        self.reshape(a);
                        ui.close();
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Exporter", 32.0).on_hover_text(say("Vidéo MP4 jusqu'en 4K (Ctrl+E)")).clicked() {
                    self.open_export();
                }
                self.keep_button(ui);
                if ui.button("?").on_hover_text("Aide et raccourcis").clicked() {
                    self.dialog = Dialog::Shortcuts;
                }
                update::button(self, ui);
            });
        });
    }

    fn dialogs(&mut self, ctx: &Context) {
        match &self.dialog {
            Dialog::None => {}
            Dialog::Export => export::show(self, ctx),
            Dialog::Check => check::show(self, ctx),
            Dialog::Unsaved(next) => {
                let next = next.clone();
                self.unsaved_dialog(ctx, next);
            }
            Dialog::Model => own::show(self, ctx),
            Dialog::Lost => self.lost(ctx),
            Dialog::Retouch => retouch::show(self, ctx),
            Dialog::Voice => voice::show(self, ctx),
            Dialog::Montage => montage::show(self, ctx),
            Dialog::Shorts => shorts::show(self, ctx),
            Dialog::Service => service::show(self, ctx),
            Dialog::Mend => mend::show(self, ctx),
            Dialog::Shortcuts => help::show(self, ctx),
            Dialog::Power(_) => power::show(self, ctx),
        }
    }

    /// Vidéos introuvables, à retrouver une par une. Celles rangées ensemble reviennent ensemble.
    fn lost(&mut self, ctx: &Context) {
        let list = self.doc.project.lost_videos();
        let mut find = None;
        let r = Modal::new(Id::unique("introuvables")).frame(modal()).show(ctx, |ui| {
            ui.set_width(440.0);
            let title = if list.len() > 1 { "Des vidéos sont introuvables" } else { "Une vidéo est introuvable" };
            ui.label(strong(title, 18.0));
            ui.label(weak("Le projet retient où sont tes vidéos, sans les copier. Celles-ci ont été déplacées, renommées ou supprimées."));
            ui.add_space(6.0);
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (_, v) in &list {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary(ui, "Retrouver…", 30.0).clicked() {
                                find = Some(v.clone());
                            }
                            ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                                let path = v.path.display().to_string();
                                ui.add(Label::new(strong(&*v.name, 13.5)).truncate()).on_hover_text(path);
                            });
                        });
                    });
                }
            });
            ui.add_space(6.0);
            ui.button("Plus tard").on_hover_text("Un cadre rayé les remplace en attendant").clicked()
        });
        if r.inner || list.is_empty() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.dialog = Dialog::None;
        } else if let Some(v) = find {
            self.ask_lost(v);
        }
    }

    /// Étiquette qui suit la souris pendant un glisser-déposer.
    fn ghost(&self, ctx: &Context) {
        let Some(d) = DragAndDrop::payload::<Drag>(ctx) else { return };
        let Some(at) = ctx.pointer_latest_pos() else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("fantome")));
        let g = p.layout_no_wrap(self.item_name(*d), FontId::new(13.0, bold()), DARK);
        let r = Rect::from_min_size(at + egui::vec2(14.0, 10.0), g.size() + egui::vec2(20.0, 12.0));
        p.rect_filled(r, 7, LIME);
        p.galley(r.min + egui::vec2(10.0, 6.0), g, DARK);
    }

    fn toasts(&mut self, ctx: &Context) {
        if self.open && self.splitting.is_some() {
            let area = Area::new(Id::unique("décor en cours")).order(Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 100.0));
            area.interactable(false).show(ctx, |ui| {
                Frame::new().fill(CARD).stroke(Stroke::new(1.0, LIME)).corner_radius(10).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new().size(18.0).color(LIME));
                        ui.label(strong("Je sépare le sujet de son décor… quelques secondes", 14.0));
                    });
                });
            });
        }
        let Some(t) = &self.toast else { return };
        let left = t.until.saturating_duration_since(Instant::now()).as_secs_f32();
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(60));
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("message")));
        let a = (left * 3.0).min(1.0);
        let col = if t.error { Color32::WHITE } else { DARK };
        let bg = if t.error { Color32::from_rgb(0xC4, 0x2B, 0x2B) } else { LIME };
        let g = p.layout(t.text.clone(), FontId::new(13.5, bold()), col.gamma_multiply(a), 520.0);
        let c = ctx.content_rect();
        let r = Rect::from_center_size(pos2(c.center().x, c.top() + 82.0), g.size() + egui::vec2(32.0, 18.0));
        p.rect_filled(r, 9, bg.gamma_multiply(a));
        p.galley(r.min + egui::vec2(16.0, 9.0), g, col);
    }
}

/// Moment où une partie d'un modèle est la plus représentative : entrées finies, transition pas commencée.
pub fn pose(s: &Scene) -> f64 {
    let end = (s.duration - s.transition.dur as f64 - 0.05).max(s.duration * 0.5);
    // Une forme qui s'efface dès le début est un rideau : on attend qu'il soit levé.
    let curtain = |l: &&Layer| matches!(l.kind, Kind::Shape(_)) && l.start <= 0.0 && l.end < s.duration * 0.6;
    let open = s.layers.iter().filter(curtain).map(|l| l.end).fold(0.0, f64::max);
    let t = s.layers.iter().map(|l| l.rest_time()).fold(open, f64::max);
    t.min(end)
}

/// Première partie qui dit quelque chose : un modèle peut commencer dans le noir, ou par des gros plans muets.
fn opening(p: &Project) -> usize {
    let says = |s: &Scene| s.layers.iter().any(|l| matches!(l.kind, Kind::Text(_) | Kind::Banner(_)));
    let told = |s: &Scene| s.layers.iter().any(|l| !matches!(l.kind, Kind::Shape(_)));
    p.scenes.iter().position(says).or_else(|| p.scenes.iter().position(told)).unwrap_or(0)
}

/// Premier moment du film où quelque chose est en place.
pub fn look(p: &Project) -> f64 {
    look_of(p, 0.0, p.duration())
}

/// La même chose entre ces deux instants, compté depuis le premier : quand le premier texte est là, sinon le premier
/// calque qui montre quelque chose.
pub(crate) fn look_of(p: &Project, from: f64, to: f64) -> f64 {
    let own = |l: &&Layer| l.visible && l.start >= from - 1e-6 && l.start < to - 0.05;
    let first = |ok: &dyn Fn(&Layer) -> bool| {
        let all = p.scenes[0].layers.iter().filter(own).filter(|l| ok(l));
        all.min_by(|a, b| a.start.total_cmp(&b.start)).map(|l| l.rest_time().min(l.end - 0.05))
    };
    let says = first(&|l| matches!(l.kind, Kind::Text(_) | Kind::Banner(_)));
    let shows = || first(&|l| !l.is_whole() && !matches!(l.kind, Kind::Shape(_)));
    (says.or_else(shows).unwrap_or(from) - from).within(0.0, (to - from - 0.05).max(0.0))
}

/// Moment qui résume un modèle, pour sa vignette.
pub fn cover(p: &Project) -> f64 {
    if p.is_unrolled() {
        return look(p);
    }
    let i = opening(p);
    let (s, start) = (&p.scenes[i], p.scene_start(i));
    // Un modèle bâti sur une transition se reconnaît à elle, un peu avant son milieu.
    if s.transition.kind.is_pass() && i + 1 < p.scenes.len() {
        return start + s.duration - 0.56 * s.transition.dur as f64;
    }
    start + pose(s)
}

/// Nom de projet utilisable comme nom de fichier sous Windows.
pub fn file_name(s: &str) -> String {
    let t: String =
        s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let t = t.trim().trim_end_matches('.');
    if t.is_empty() { "Sans titre".into() } else { t.into() }
}

const PHOTOS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];

pub(crate) fn has_ext(p: &Path, list: &[&str]) -> bool {
    p.extension().is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub fn is_project(p: &Path) -> bool {
    has_ext(p, &["motion"])
}

pub fn is_sound(p: &Path) -> bool {
    has_ext(p, &EXTENSIONS)
}

pub(crate) fn is_photo(p: &Path) -> bool {
    has_ext(p, &PHOTOS)
}

/// Fichiers dont on peut prendre le son.
fn heard() -> Vec<&'static str> {
    [&EXTENSIONS[..], &video::EXTENSIONS[..]].concat()
}

pub fn is_video(p: &Path) -> bool {
    has_ext(p, &video::EXTENSIONS)
}

/// Où se trouve la souris pendant qu'on tient un fichier venu d'ailleurs.
#[cfg(windows)]
pub fn file_pos(ctx: &Context) -> Option<Pos2> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(p: *mut Point) -> i32;
    }
    // La fenêtre d'où vient le fichier garde la souris : la nôtre n'en reçoit aucune nouvelle.
    let mut p = Point { x: 0, y: 0 };
    // SAFETY: `p` est un POINT valide, le seul argument de cette fonction de Windows.
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return ctx.pointer_latest_pos();
    }
    let k = ctx.pixels_per_point();
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    Some(pos2(p.x as f32 / k, p.y as f32 / k) - window.min.to_vec2())
}

#[cfg(target_os = "macos")]
pub fn file_pos(ctx: &Context) -> Option<Pos2> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: f64,
        y: f64,
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> Point;
        fn CFRelease(object: *const c_void);
    }
    // Le Finder garde la souris : la nôtre n'en reçoit aucune nouvelle.
    // SAFETY: un événement vide se crée sans source ; on le lit s'il existe, puis on le rend, une seule fois.
    let p = unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return ctx.pointer_latest_pos();
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        p
    };
    // Ces points-là ne suivent pas le grossissement choisi dans le logiciel.
    let k = ctx.zoom_factor();
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    Some(pos2(p.x as f32 / k, p.y as f32 / k) - window.min.to_vec2())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn file_pos(ctx: &Context) -> Option<Pos2> {
    ctx.pointer_latest_pos()
}

pub(crate) fn read_media(p: &Path) -> Result<Media, String> {
    if is_video(p) { Video::open(p).map(|v| Media::Video(Arc::new(v))) } else { read_image(p).map(Media::Image) }
}

/// Au-delà, les cartes se cacheraient toutes les unes les autres.
const MANY: usize = 60;

/// Les photos et les vidéos à ajouter : celles qu'on a choisies, et celles des dossiers.
pub(crate) fn gather(from: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in from {
        if p.is_dir() {
            let list = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path());
            let mut own: Vec<PathBuf> = list.filter(|p| p.is_file() && (is_photo(p) || is_video(p))).collect();
            own.sort();
            out.extend(own);
        } else {
            out.push(p.clone());
        }
    }
    out
}

/// Lit un lot de photos et de vidéos, dans l'ordre. Les photos sont allégées : chacune n'occupe qu'une part de l'image.
fn read_cards(from: &[PathBuf]) -> FileMsg {
    let mut list = gather(from);
    let extra = list.len().saturating_sub(MANY);
    list.truncate(MANY);
    let side = if list.len() > 20 { 1600 } else { 2400 };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new(Vec::new());
    let work = || {
        while let Some((i, p)) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).and_then(|i| Some((i, list.get(i)?))) {
            let one = match is_video(p) {
                true => read_media(p),
                false => open_image(p).map(|a| Media::Image(Arc::new(a.lighter(side)))),
            };
            found.lock().unwrap_or_else(|e| e.into_inner()).push((i, one));
        }
    };
    // Trois à la fois : une grande photo occupe beaucoup de mémoire pendant sa lecture.
    std::thread::scope(|s| (0..3).for_each(|_| _ = s.spawn(work)));
    let mut all = found.into_inner().unwrap_or_else(|e| e.into_inner());
    all.sort_by_key(|x| x.0);
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    if list.is_empty() {
        bad.push("Aucune photo ni vidéo dans ce dossier".into());
    }
    for (_, r) in all {
        match r {
            Ok(m) => good.push(m),
            Err(e) => bad.push(e),
        }
    }
    FileMsg::Cards(good, bad, extra)
}

fn read_image(p: &Path) -> Result<Arc<Asset>, String> {
    open_image(p).map(Arc::new)
}

pub(crate) fn open_image(p: &Path) -> Result<Asset, String> {
    let name = p.file_stem().map_or("Image".into(), |n| n.to_string_lossy().to_string());
    let bytes = std::fs::read(p).map_err(|e| format!("Impossible de lire {} : {e}", p.display()))?;
    Asset::decode(&name, bytes)
}

#[cfg(test)]
impl App {
    /// Dans un essai, rien ne s'ouvre à l'écran et le logiciel ne se ferme pas.
    pub(crate) fn no_dialogs(&mut self) {
        (self.asking, self.quit) = (true, false);
    }

    /// Erreurs évitées depuis le début.
    pub(crate) fn fallen(&self) -> bool {
        self.falls.1.is_some()
    }
}

impl App {
    /// Une erreur imprévue vient d'arrêter l'interface en plein dessin. On lâche ce qui était en main et on continue ;
    /// si elle revient aussitôt, on annule le dernier changement, puis on rentre à l'accueil.
    fn fell(&mut self, ctx: &Context) {
        let near = self.falls.1.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        self.falls = (if near { self.falls.0 + 1 } else { 1 }, Some(Instant::now()));
        Popup::close_all(ctx);
        ctx.stop_dragging();
        ctx.request_repaint();
        (self.play, self.rec, self.show, self.dialog) = (None, false, None, Dialog::None);
        (self.retouch, self.voice, self.listening, self.captions) = (None, None, None, Default::default());
        self.service = None;
        self.doc.sel = None;
        match self.falls.0 {
            1 => self.say("Hetsika a rencontré une erreur et l'a évitée. Ton travail est intact."),
            2..=6 => self.doc.undo(),
            7..=9 if self.open => {
                if let Some(f) = recovery_file() {
                    self.home.recovery = self.doc.full().save(&f).is_ok();
                }
                self.open = false;
                self.engine.close();
                self.say("Une erreur revenait sans cesse : le projet a été fermé.");
            }
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.paint(ui)));
        if let Err(e) = done {
            // Rien n'y fait : mieux vaut s'arrêter que tourner sans fin.
            if self.falls.0 > 20 {
                std::panic::resume_unwind(e);
            }
            self.fell(&ui.ctx().clone());
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.settle_keep();
        // Le système nous ferme sans prévenir : ce qui restait à écrire l'est ici.
        if !self.quit && self.unsettled() && !self.write_now() {
            return;
        }
        forget_recovery();
    }

    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

impl App {
    fn paint(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        if self.traps > 0 {
            self.traps -= 1;
            panic!("piège");
        }
        let ctx = ui.ctx().clone();
        self.ppp = ctx.pixels_per_point();
        for (k, img) in self.engine.thumbs_done() {
            let t = ctx.load_texture(&k, img, TextureOptions::LINEAR);
            self.thumbs.put(k, t);
        }
        self.thumbs.turn();
        update::tend(self, &ctx);
        self.receive(&ctx);
        self.answer(&ctx);
        self.hear();
        self.captions.typing = false;
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit && self.unsettled() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.leave(Next::Quit);
        }
        crate::ui::field::show(self, &ctx);
        if self.open {
            self.advance();
            self.shortcuts(&ctx);
            self.editor(ui);
        } else {
            home::show(self, ui);
        }
        self.dialogs(&ctx);
        self.ghost(&ctx);
        self.toasts(&ctx);

        if self.open {
            self.settle_text();
            if self.listening.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            self.doc.tidy();
            self.follow();
            if !Popup::is_any_open(&ctx) {
                self.doc.trial = None;
            }
            // Une étape d'annulation par geste terminé, pas par pixel ni par lettre.
            let down = ctx.input(|i| i.pointer.any_down());
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Key { .. }))) {
                self.typed = Some(Instant::now());
            }
            let typing = self.typed.is_some_and(|t| t.elapsed() < Duration::from_millis(700));
            if typing {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
            // Toute une retouche au pinceau compte pour une étape : elle a ses propres boutons d'annulation.
            if !down {
                self.doc.settle();
                self.doc.settle_captions();
                // La vidéo a pu raccourcir sous la tête de lecture.
                if self.play.is_none() && self.time > self.doc.project.duration() - self.frame_len() * 0.5 {
                    self.seek(self.time);
                }
            }
            if !down && !typing && self.dialog != Dialog::Retouch {
                self.doc.commit();
            }
            let calm = !down && !typing && self.play.is_none();
            // Ce qu'on prépare d'avance : les secondes autour de la tête de lecture.
            const NEAR: f64 = 10.0;
            let k = (self.time / NEAR).floor() * NEAR;
            let range = k..(k + NEAR).min(self.doc.project.duration());
            let playing = self.play.is_some();
            // Une copie légère avance : ses images remplacent peu à peu les provisoires.
            if self.doc.project.videos.values().any(|v| v.progress().is_some()) {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            if self.prepare_cuts() {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
            // Pendant qu'on choisit la couleur d'un fond, il doit être visible.
            let whole = self.stage.pick.map(|id| self.doc.with_background(id));
            // Pendant qu'on vise un objet, rien ne doit le couvrir.
            let whole = whole.or(self.stage.aside().map(|id| self.doc.without(id)));
            // Pour montrer un sujet, il faut voir toute son image, et elle seule.
            let whole = whole.or(self.stage.star.and_then(|s| self.doc.laid_out(s.0)));
            let whole = whole.or_else(|| self.grading_view());
            let shown = whole.as_ref().unwrap_or(&self.doc.project);
            self.engine.update(shown, self.time, playing, calm, self.stage.pixels.max(16), range, self.color.show());
            if playing {
                ctx.request_repaint();
            }
            self.refresh_backdrop();
            self.keep_safe();
        }
        // Un son écouté seul s'arrête quand on quitte l'éditeur.
        if !self.open && self.mine.ear.take().is_some() {
            self.player.hush();
        }
        match self.mine.ear {
            Some((_, since, secs)) if since.elapsed().as_secs_f64() > secs => self.mine.ear = None,
            Some(_) => ui.ctx().request_repaint(),
            None => {}
        }
        // Le simple aperçu d'une animation reste muet : on ne veut pas un bout de musique à chaque essai.
        let play = self.play.as_ref().filter(|p| self.open && p.loud).map(|p| (p.since, p.from));
        self.tend_sounds();
        if let Some(e) = self.player.update(&self.doc.project, self.raw, play) {
            self.fail(e);
        }
        self.export.poll(&self.engine, &ctx);
        check::poll(self, &ctx);
        if self.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::templates;

    #[test]
    fn a_new_name_keeps_the_old_settings() {
        let d = std::env::temp_dir().join(format!("hetsika-nom-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        let (old, new) = (d.join("Motion Design/data"), d.join("Hetsika/data"));
        std::fs::create_dir_all(old.join("sons")).unwrap();
        std::fs::write(old.join("sons/a.wav"), "a").unwrap();
        assert_eq!(settle_in(&old, &new), Some(new.clone()));
        assert!(new.join("sons/a.wav").exists() && !d.join("Motion Design").exists());
        // Un ancien logiciel rouvert plus tard ne reprend pas la main.
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(settle_in(&old, &new), Some(new.clone()));
        assert!(new.join("sons/a.wav").exists() && old.exists());
        // Sur un ordinateur neuf, le dossier est créé.
        assert!(settle_in(&d.join("absent"), &d.join("neuf")).unwrap().is_dir());
        _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_of_photos_is_read_in_order_and_spoiled_files_are_left_out() {
        let dir = std::env::temp_dir().join(format!("motion-cartes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, w) in [("b.png", 20), ("a.png", 10), ("c.PNG", 30)] {
            let pm = motion_core::tiny_skia::Pixmap::new(w, 10).unwrap();
            std::fs::write(dir.join(name), pm.encode_png().unwrap()).unwrap();
        }
        std::fs::write(dir.join("bb.jpg"), b"rien").unwrap();
        std::fs::write(dir.join("notes.txt"), b"rien").unwrap();
        let FileMsg::Cards(good, bad, extra) = read_cards(std::slice::from_ref(&dir)) else { panic!() };
        assert_eq!(good.iter().map(|m| m.size().0).collect::<Vec<_>>(), [10.0, 20.0, 30.0]);
        assert_eq!((bad.len(), extra), (1, 0));
        _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_names_become_valid_file_names() {
        assert_eq!(file_name("Pub : été 50% ?"), "Pub - été 50% -");
        assert_eq!(file_name(" ... "), "Sans titre");
        assert_eq!(file_name("a/b\\c"), "a-b-c");
    }

    #[test]
    fn sound_files_are_recognised_by_their_extension() {
        assert!(is_sound(Path::new("Ma musique.MP3")) && is_sound(Path::new("a.b.m4a")));
        assert!(!is_sound(Path::new("photo.png")) && !is_sound(Path::new("mp3")));
        assert!(is_video(Path::new("Reel.MP4")) && is_video(Path::new("a.b.mkv")) && !is_video(Path::new("a.m4a")));
    }

    #[test]
    fn a_part_is_shown_once_everything_is_in_place() {
        for t in templates::ALL {
            for s in &(t.build)(Aspect::Tall).scenes {
                let p = pose(s);
                assert!(p >= 0.0 && p < s.duration, "{} {p}", s.name);
            }
        }
    }
    #[test]
    fn every_template_shows_something_on_its_card() {
        for t in templates::ALL {
            let p = (t.build)(Aspect::Tall);
            let pm = motion_core::render::render(&p, cover(&p), &motion_core::render::Options::fit(&p, 90));
            let light: Vec<u32> = pm.pixels().iter().map(|c| c.red() as u32 + c.green() as u32 + c.blue() as u32).collect();
            let seen = light.iter().max().unwrap() - light.iter().min().unwrap();
            assert!(seen > 300, "{} : vignette vide ({seen})", t.name);
        }
    }
}
