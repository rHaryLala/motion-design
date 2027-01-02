//! Vidéos importées : ouverture du fichier et image à un instant donné.
//! Le fichier reste à sa place sur le disque ; rien n'en est copié dans le projet.

mod align;
mod book;
mod color;
pub(crate) mod decode;
mod flow;
pub(crate) mod index;
mod light;
mod matte;
mod mkv;
mod neat;
pub(crate) mod mp4;
mod path;
mod spot;
mod sway;
mod trail;
mod wipe;

use crate::Within;
pub use align::Homo;
pub use align::Sim;
pub use book::For;
pub use light::Light;
pub use matte::Matte;
pub use path::{Held, Mark, Paths, Quest};
pub use sway::Sway;
pub use sway::Sweep;
pub use trail::{Place, Reach, Trail};
pub use wipe::Wiper;

use crate::audio::Audio;
use crate::center::Figure;
use crate::model::Asset;
use crate::neat::Neat;
use crate::pace::Paced;
use crate::ramp::Pace;
use crate::steady::Calm;
use crate::studio::Care;
use decode::{Planes, Reader};
use crate::service::Skim;
pub use index::MAX_MINUTES;
use index::{Index, Part, SoundOnly, Tint};
use crate::cut::{self, Cut, CutMode, Paint, Touch};
use crate::want::{Want, wish};
use crate::wipe::Wipe;
use light::Handle;
use matte::Sight;
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tiny_skia::Pixmap;

pub const EXTENSIONS: [&str; 5] = ["mp4", "mov", "m4v", "mkv", "webm"];
/// Lecteurs ouverts en même temps sur un fichier : deux passages de la même vidéo peuvent se croiser.
const READERS: usize = 3;
/// Images décodées en trop qu'on accepte plutôt que de repartir ailleurs dans le fichier.
const SLACK: usize = 12;
/// Images par seconde où l'on cherche les personnes, pour savoir où elles sont.
const GLANCES: f64 = 5.0;
/// Images gardées hors export.
const KEEP: usize = 3;

pub struct Video {
    pub name: String,
    pub path: PathBuf,
    /// Taille affichée, une fois redressée.
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    /// L'instant du fichier où elle commence, quand elle n'en est qu'une partie.
    pub from: Option<f64>,
    file: Option<Opened>,
}

struct Opened {
    index: Arc<Index>,
    tint: Tint,
    pool: Mutex<Pool>,
    poster: Arc<Asset>,
    light: OnceLock<Handle>,
    /// Personnes détourées, si le projet le demande.
    matte: OnceLock<book::Handle<Matte>>,
    sight: Sight,
    /// Ce que suivent les coups de pinceau.
    trail: OnceLock<book::Handle<Trail>>,
    /// Ce que suivent les calques accrochés à un objet.
    paths: OnceLock<path::Handle>,
    /// Ce qu'on en efface.
    wipers: wipe::Wipers,
    /// Le mouvement de la caméra.
    sway: OnceLock<book::Handle<Sway>>,
    sound: OnceLock<Result<Arc<Audio>, String>>,
    /// Le son aux vitesses utilisées dans le projet.
    paces: Mutex<Vec<Arc<Paced>>>,
    pacing: AtomicBool,
    neat: Mutex<Washed>,
}

/// Ce qu'on sait des personnes d'une image.
pub(crate) enum Look {
    /// Où elles sont, s'il y en a.
    Seen(Arc<[Figure]>),
    Later,
    /// On ne le saura pas.
    Never,
}

/// Instant à montrer dans une vidéo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub t: f64,
    /// Vitesse d'un ralenti dont les images peuvent se fondre entre elles.
    pub soft: Option<f64>,
}

impl From<f64> for Shot {
    fn from(t: f64) -> Shot {
        Shot { t, soft: None }
    }
}

/// Même fichier, dans le même état.
impl PartialEq for Video {
    fn eq(&self, o: &Video) -> bool {
        (&self.path, self.is_lost(), self.width, self.height, self.duration, self.from)
            == (&o.path, o.is_lost(), o.width, o.height, o.duration, o.from)
    }
}

impl std::fmt::Debug for Video {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Video({}, {} x {}, {:.2} s)", self.name, self.width, self.height, self.duration)
    }
}

/// Image décodée, gardée pour les autres cœurs ou pour la prochaine demande.
struct Kept {
    rank: usize,
    planes: Arc<Planes>,
    used: u64,
}

#[derive(Default)]
struct Pool {
    readers: Vec<(Reader, u64)>,
    kept: Vec<Kept>,
    /// Images déjà converties : (rang, réduction).
    drawn: Vec<(usize, u32, Arc<Asset>)>,
    clock: u64,
    /// Pendant un export, images dont il aura besoin : celles-là sont gardées au passage.
    pass: Option<(HashSet<usize>, usize)>,
    fault: Option<String>,
    jumps: usize,
}

/// D'où vient une image nettoyée : la copie légère ou l'original, réduits de moitié tant de fois.
type Origin = (bool, u32);

/// Le nettoyage du grain, d'une image à la suivante.
#[derive(Default)]
struct Washed {
    /// Images prêtes à être comparées, les plus récentes à la fin.
    ready: Vec<(usize, Origin, Arc<neat::Ready>)>,
    drawn: Vec<(usize, Origin, Neat, Arc<Asset>)>,
    room: usize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8)
}

/// Un fichier abîmé peut faire trébucher un décodeur : cela ne doit pas arrêter le logiciel.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("une image est illisible".into()))
}

impl Video {
    pub fn open(path: &Path) -> Result<Video, String> {
        Video::read(path, Part::All)
    }

    /// Un enregistrement de n'importe quelle longueur, pour en regarder des images et y choisir une partie.
    pub fn whole(path: &Path) -> Result<Video, String> {
        Video::read(path, Part::Whole)
    }

    /// Une partie d'un long enregistrement, entre deux instants. Rien n'est recopié : le fichier reste où il est.
    pub fn part(path: &Path, from: f64, to: f64) -> Result<Video, String> {
        Video::read(path, Part::Span([from, to]))
    }

    fn read(path: &Path, part: Part) -> Result<Video, String> {
        let name = path.file_name().map_or_else(|| "vidéo".into(), |n| n.to_string_lossy().into_owned());
        let fail = |e: String| format!("Vidéo illisible ({name}) : {e}.");
        let mut file = File::open(path).map_err(|e| fail(e.to_string()))?;
        let index = Arc::new(guarded(|| index::read(&mut file, part)).map_err(fail)?);
        let t = &index.track;
        let mut reader = Reader::new(path, index.clone(), threads()).map_err(fail)?;
        let first = index.first;
        let planes = guarded(|| {
            reader.seek(first, 0)?;
            while let Some((n, p)) = reader.next()? {
                if n >= first {
                    return Ok(p);
                }
            }
            Err(reader.error().map_or("aucune image ne se laisse décoder".into(), why))
        });
        let planes = planes.map_err(fail)?;
        let tint = t.tint.filter(|t| t.matrix != 2).or_else(|| decode::own_tint(&index)).unwrap_or_default();
        let shrink = (planes.w.max(planes.h) as f32 / 480.0).log2().floor().max(0.0) as u32;
        let poster = color::to_rgba(&planes, tint, t.turn, shrink).ok_or_else(|| fail("elle est vide".into()))?;
        let (w, h) = ((planes.w as f64 * t.pixel).round() as u32, planes.h as u32);
        let (width, height) = if t.turn % 2 == 1 { (h, w) } else { (w, h) };
        let kept = vec![Kept { rank: first, planes: Arc::new(planes), used: 0 }];
        let pool = Pool { readers: vec![(reader, 0)], kept, ..Pool::default() };
        let opened = Opened {
            tint,
            pool: Mutex::new(pool),
            poster: Arc::new(Asset::plain(poster)),
            light: OnceLock::new(),
            matte: OnceLock::new(),
            sight: Sight::Net,
            trail: OnceLock::new(),
            paths: OnceLock::new(),
            wipers: wipe::Wipers::new(path, index.clone(), tint),
            sway: OnceLock::new(),
            sound: OnceLock::new(),
            paces: Mutex::default(),
            pacing: AtomicBool::new(false),
            neat: Mutex::default(),
            index: index.clone(),
        };
        let duration = index.duration;
        Ok(Video { name, path: path.into(), width, height, duration, from: index.span.map(|s| s[0]), file: Some(opened) })
    }

    /// Même vidéo, avec une autre façon de reconnaître le sujet.
    #[cfg(test)]
    fn seen_by(mut self, look: fn(&tiny_skia::Pixmap) -> cut::Mask) -> Video {
        self.file.as_mut().unwrap().sight = Sight::Fake(look);
        self
    }

    /// Vidéo dont le fichier n'est plus là : on se souvient de sa taille et de sa durée.
    pub fn lost(path: PathBuf, width: u32, height: u32, duration: f64) -> Video {
        let text = path.to_string_lossy();
        let name = text.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("vidéo").to_string();
        let duration = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
        Video { name, path: path.clone(), width: width.max(1), height: height.max(1), duration, from: None, file: None }
    }

    /// La même partie, dans ce fichier.
    pub fn again(&self, path: &Path) -> Result<Video, String> {
        match self.from {
            Some(a) => Video::part(path, a, a + self.duration),
            None => Video::open(path),
        }
    }

    /// Rouvre la vidéo à sa place d'origine, ou près du projet s'il a été déplacé avec elle.
    pub fn find(&self, dir: Option<&Path>) -> Option<Video> {
        if self.path.is_file()
            && let Ok(v) = self.again(&self.path)
        {
            return Some(v);
        }
        // Le projet peut venir d'un autre ordinateur, avec d'autres séparateurs.
        let text = self.path.to_string_lossy().into_owned();
        let parts: Vec<&str> = text.split(['/', '\\']).filter(|p| !p.is_empty() && !p.ends_with(':')).collect();
        let near = dir.into_iter().flat_map(|d| [Some(d), d.parent()]).flatten();
        near.flat_map(|d| (0..parts.len()).rev().map(move |i| (d, i)))
            .map(|(d, i)| parts[i..].iter().fold(d.to_path_buf(), |d, p| d.join(p)))
            .filter(|p| p.is_file())
            .filter_map(|p| self.again(&p).ok())
            // Un autre fichier peut porter le même nom.
            .find(|v| (v.width, v.height) == (self.width, self.height) && (v.duration - self.duration).abs() < 0.1)
    }

    pub fn is_lost(&self) -> bool {
        self.file.is_none()
    }

    /// Première image, en petit.
    pub fn poster(&self) -> Option<&Arc<Asset>> {
        self.file.as_ref().map(|f| &f.poster)
    }

    /// Images par seconde, hors arrêts.
    pub fn rate(&self) -> f64 {
        self.file.as_ref().map_or(30.0, |f| 1.0 / f.index.usual)
    }

    /// Image montrée à cet instant du fichier, prise dans l'original.
    /// `scale` : pixels affichés par pixel de vidéo.
    pub fn picture(&self, shot: impl Into<Shot>, scale: f32) -> Option<Arc<Asset>> {
        self.picture_cut(shot, scale, &Cut::default(), None)
    }

    /// Même image, sans ce qu'on y efface ni son fond.
    pub fn picture_cut(&self, shot: impl Into<Shot>, scale: f32, cut: &Cut, wipe: Option<&Wipe>) -> Option<Arc<Asset>> {
        self.held_picture(shot.into(), scale, cut, None, wipe, None).map(|p| p.0)
    }

    /// Même image, sans son grain.
    pub fn picture_neat(&self, shot: impl Into<Shot>, scale: f32, neat: Neat) -> Option<Arc<Asset>> {
        self.held_picture(shot.into(), scale, &Cut::default(), Some(neat), None, None).map(|p| p.0)
    }

    /// Même image, et ce qui la redresse quand la vidéo est stabilisée.
    pub(crate) fn held_picture(&self, shot: Shot, scale: f32, cut: &Cut, neat: Option<Neat>, wipe: Option<&Wipe>, calm: Option<&Calm>) -> Option<Laid> {
        let f = self.file.as_ref()?;
        let shrink = (1.0 / scale.max(1e-4)).log2().floor().clamp(0.0, 5.0) as u32;
        let one = |n: usize| Some((n, f.trim(f.clean(self.pure(f, n, shrink, neat)?, n, wipe), n, 1.0, cut)));
        match f.ranks(shot) {
            (a, None) => Some(alone(one(a)?, calm)),
            (a, Some((b, k))) => pair(one(a)?, one(b)?, k, calm),
        }
    }

    /// Même image, prise dans la copie légère si elle est prête ou en préparation.
    pub fn sketch(&self, shot: impl Into<Shot>, scale: f32) -> Option<Arc<Asset>> {
        self.held_sketch(shot.into(), scale, &Cut::default(), None, None, None).map(|p| p.0)
    }

    pub(crate) fn held_sketch(&self, shot: Shot, scale: f32, cut: &Cut, neat: Option<Neat>, wipe: Option<&Wipe>, calm: Option<&Calm>) -> Option<Laid> {
        let f = self.file.as_ref()?;
        // La copie d'une très longue vidéo met du temps à venir : plutôt l'original qu'une image d'un autre moment.
        let far = |l: &Handle| self.duration > light::ENDLESS && !l.has(f.index.at(shot.t));
        let Some(l) = f.light.get().filter(|l| !l.failed() && !far(l)) else { return self.held_picture(shot, scale, cut, neat, wipe, calm) };
        let one = |n: usize| {
            let (n, a) = l.picture(n)?;
            let a = neat.and_then(|s| f.neat_light(l, n, scale * self.width as f32 / a.image.width() as f32, s)).unwrap_or(a);
            let small = scale * self.width as f32 / a.image.width() as f32;
            Some((n, f.trim(f.clean(a, n, wipe), n, small, cut)))
        };
        let two = shot.soft.and_then(|speed| {
            let (a, b) = l.around(f.index.begun(shot.t))?;
            let k = f.index.share(a, b, shot.t, speed, f.index.usual.max(1.0 / light::FPS));
            (k > FAINT).then(|| if k < 1.0 - FAINT { pair(one(a)?, one(b)?, k, calm) } else { Some(alone(one(b)?, calm)) })
        });
        two.unwrap_or_else(|| Some(alone(one(f.index.at(shot.t))?, calm))).or_else(|| Some((f.poster.clone(), None)))
    }

    /// Rang de l'image montrée à cet instant, et de la suivante avec sa part quand elles se fondent.
    pub(crate) fn pair(&self, shot: Shot) -> Option<(usize, Option<(usize, f32)>)> {
        Some(self.file.as_ref()?.ranks(shot))
    }

    /// Rang de l'image montrée à l'instant `t`.
    pub fn rank(&self, t: f64) -> u32 {
        self.file.as_ref().map_or(0, |f| f.index.at(t) as u32)
    }

    /// Rangs des images qui servent à montrer cet instant.
    pub fn ranks(&self, shot: Shot) -> impl Iterator<Item = u32> + use<> {
        let r = self.file.as_ref().map(|f| f.ranks(shot));
        r.into_iter().flat_map(|(a, b)| [Some(a), b.map(|b| b.0)]).flatten().map(|n| n as u32)
    }

    /// Détoure en tâche de fond les personnes de ces images. `start` : celle par où commencer.
    /// `dir` garde le résultat d'une fois sur l'autre.
    pub fn find_people(&self, who: For, ranks: BTreeSet<u32>, start: Option<u32>, dir: Option<&Path>) {
        let Some(f) = &self.file else { return };
        if ranks.is_empty() && f.matte.get().is_none() {
            return;
        }
        let new = || Matte::new(&self.path, f.index.clone(), f.tint, f.sight, dir);
        f.matte.get_or_init(new).need(who, ranks, start);
    }

    /// Image à détourer en premier : celle qu'on regarde.
    pub fn people_first(&self, n: u32) {
        if let Some(m) = self.file.as_ref().and_then(|f| f.matte.get()) {
            m.first(n);
        }
    }

    /// Part déjà détourée. Rien quand il n'y a plus rien à attendre.
    pub fn people_progress(&self, who: For) -> Option<f32> {
        self.file.as_ref()?.matte.get()?.progress(who)
    }

    /// Vrai si les personnes de ces images sont déjà détourées.
    pub fn people_seen(&self, shot: Shot) -> bool {
        let m = self.file.as_ref().and_then(|f| f.matte.get());
        m.is_some_and(|m| self.ranks(shot).all(|n| m.settled(n as usize) && m.error().is_none()))
    }

    /// Pourquoi les personnes n'ont pas pu être détourées.
    pub fn people_error(&self) -> Option<&str> {
        self.file.as_ref()?.matte.get()?.error()
    }

    /// Images où chercher les personnes pour savoir où elles sont de `from` à `to` : quelques-unes par seconde suffisent.
    pub(crate) fn glances(&self, from: f64, to: f64) -> BTreeSet<u32> {
        let Some(f) = &self.file else { return BTreeSet::new() };
        let (a, b) = ((from * GLANCES).floor() as i64, (to * GLANCES).ceil() as i64);
        (a.max(0)..=b.max(0)).map(|k| f.index.at((k as f64 / GLANCES).min(self.duration)) as u32).collect()
    }

    /// Instant de l'image de rang `n`.
    pub fn moment(&self, n: u32) -> f64 {
        self.file.as_ref().map_or(0.0, |f| f.index.pts(n as usize))
    }

    /// Où sont les personnes sur l'image de rang `n`.
    pub(crate) fn figures(&self, n: u32) -> Look {
        let Some(m) = self.file.as_ref().and_then(|f| f.matte.get()) else { return Look::Later };
        match m.figures(n as usize) {
            Some(f) => Look::Seen(f),
            None if m.error().is_some() => Look::Never,
            None => Look::Later,
        }
    }

    /// Note qu'on attend de savoir où sont les personnes sur cette image.
    pub(crate) fn await_figure(&self, n: u32) {
        if let Some(m) = self.file.as_ref().and_then(|f| f.matte.get()) {
            wish(Want::Matte(Arc::clone(m), n as usize));
        }
    }

    /// Prépare en tâche de fond ce qui permet aux coups de pinceau de suivre, sur ces passages du fichier.
    pub fn find_trail(&self, who: For, spans: &[(f64, f64)], start: Option<f64>, dir: Option<&Path>) {
        let Some(f) = &self.file else { return };
        if !spans.is_empty() || f.trail.get().is_some() {
            f.trail.get_or_init(|| self.new_trail(f, dir)).need(who, spans, start);
        }
    }

    fn new_trail(&self, f: &Opened, dir: Option<&Path>) -> book::Handle<Trail> {
        let size = (f.poster.image.width(), f.poster.image.height());
        Trail::new(&self.path, f.index.clone(), f.tint, size, dir)
    }

    fn trail(&self) -> Option<&Arc<Trail>> {
        self.file.as_ref()?.trail.get().map(|t| &**t)
    }

    /// Passage à suivre en premier : celui qu'on regarde.
    pub fn trail_first(&self, t: f64) {
        self.trail().iter().for_each(|l| l.first(t));
    }

    /// Part du suivi déjà prête. Rien quand il n'y a plus rien à attendre.
    pub fn trail_progress(&self, who: For) -> Option<f32> {
        self.trail()?.progress(who)
    }

    /// Pourquoi les coups de pinceau ne peuvent pas suivre.
    pub fn trail_error(&self) -> Option<&str> {
        self.trail()?.error()
    }

    /// Quand agit un coup de pinceau.
    pub fn reach(&self, t: &Touch) -> Option<Reach> {
        self.trail()?.reach(t)
    }

    /// Où est, à cet instant, ce que couvrait un coup de pinceau.
    pub fn place(&self, touch: &Touch, t: f64) -> Place {
        match (self.file.as_ref(), self.trail()) {
            (Some(f), Some(l)) => l.place(touch, f.index.at(t)),
            _ => Place::Unknown,
        }
    }

    /// Suit en tâche de fond des objets de la vidéo, chacun sur le passage où il sert.
    pub fn find_paths(&self, who: For, quests: Vec<Quest>, dir: Option<&Path>) {
        let Some(f) = &self.file else { return };
        if !quests.is_empty() || f.paths.get().is_some() {
            f.paths.get_or_init(|| Paths::new(&self.path, f.index.clone(), dir)).0.need(who, quests);
        }
    }

    fn paths(&self) -> Option<&Arc<Paths>> {
        self.file.as_ref()?.paths.get().map(|p| &p.0)
    }

    /// Part déjà trouvée de ces trajets. Rien quand il n'y a plus rien à attendre.
    pub fn paths_progress(&self, who: For) -> Option<f32> {
        self.paths()?.progress(who)
    }

    /// Pourquoi un objet ne peut pas être suivi.
    pub fn paths_error(&self) -> Option<&str> {
        self.paths()?.error()
    }

    /// Où est, à cet instant, l'objet désigné par ces points. Entre deux images d'un ralenti, entre les deux.
    pub fn held(&self, marks: &[Mark], shot: impl Into<Shot>, calm: Option<&Calm>) -> Option<Held> {
        let (shot, p) = (shot.into(), self.paths()?);
        let h = self.peek(marks, shot, calm)?;
        if !h.sure && p.error().is_none() {
            let late = self.ranks(shot).map(|n| n as usize).filter(|n| p.at(marks, *n).is_some_and(|h| !h.sure));
            late.for_each(|n| wish(Want::Path(Arc::clone(p), marks.into(), n)));
        }
        Some(h)
    }

    /// La même chose, sans demander la suite du calcul.
    pub(crate) fn peek(&self, marks: &[Mark], shot: Shot, calm: Option<&Calm>) -> Option<Held> {
        let (f, p) = (self.file.as_ref()?, self.paths()?);
        let at = |n: usize| match calm {
            Some(c) => p.laid(marks, n, |n, at| c.shown(n, at)),
            None => p.at(marks, n),
        };
        match f.ranks(shot) {
            (a, None) => at(a),
            (a, Some((b, k))) => Some(at(a)?.mix(&at(b)?, k)),
        }
    }

    /// Étudie en tâche de fond le mouvement de la caméra, de telle à telle image pour chaque passage.
    pub fn find_sway(&self, who: For, spans: &[(u32, u32)], start: Option<u32>, dir: Option<&Path>) {
        let Some(f) = &self.file else { return };
        if !spans.is_empty() || f.sway.get().is_some() {
            f.sway.get_or_init(|| self.new_sway(f, dir)).need(who, spans, start);
        }
    }

    fn new_sway(&self, f: &Opened, dir: Option<&Path>) -> book::Handle<Sway> {
        Sway::new(&self.path, f.index.clone(), (self.width, self.height), dir)
    }

    fn sway(&self) -> Option<&Arc<Sway>> {
        self.file.as_ref()?.sway.get().map(|s| &**s)
    }

    /// Part de l'étude déjà faite. Rien quand il n'y a plus rien à attendre.
    pub fn sway_progress(&self, who: For) -> Option<f32> {
        self.sway()?.progress(who)
    }

    /// Pourquoi la vidéo ne peut pas être stabilisée.
    pub fn sway_error(&self) -> Option<&str> {
        self.sway()?.error()
    }

    /// Mouvement de la caméra de telle à telle image. Rien tant que l'étude n'est pas finie.
    pub fn sweep(&self, span: (u32, u32)) -> Option<Sweep> {
        let s = self.sway()?;
        let all = s.sweep(span);
        if all.is_none() && s.error().is_none() {
            wish(Want::Sway(Arc::clone(s), span));
        }
        all
    }

    /// Efface en tâche de fond ce qui est peint, avec chacun de ces réglages, de telle à telle image.
    pub fn find_wipes(&self, who: For, list: Vec<(Wipe, (u32, u32))>, start: Option<u32>, dir: Option<&Path>) {
        let Some(f) = &self.file else { return };
        dir.iter().for_each(|d| f.wipers.keep_in(d));
        f.wipers.need(who, list, start);
    }

    /// Part déjà effacée. Rien quand il n'y a plus rien à attendre.
    pub fn wipe_progress(&self, who: For) -> Option<f32> {
        self.file.as_ref()?.wipers.progress(who)
    }

    /// Pourquoi quelque chose n'a pas pu être effacé.
    pub fn wipe_error(&self) -> Option<String> {
        self.file.as_ref()?.wipers.error()
    }

    /// Vrai quand l'image montrée à cet instant n'a plus rien à attendre de ce réglage.
    pub fn is_wiped(&self, wipe: &Wipe, t: f64) -> bool {
        self.file.as_ref().is_none_or(|f| f.wipers.of(wipe).settled(f.index.at(t)))
    }

    /// Image où peindre ce qu'on efface : telle quelle, puis sans ce que `wipe` en a déjà effacé, et ce que couvrent
    /// alors les taches, à effacer puis à protéger. Faux tant que ce n'est pas fini. `side` et `fine` : voir `bench`.
    pub fn bench_wiped(&self, t: f64, side: u32, fine: bool, wipe: Option<&Wipe>) -> Option<(Pixmap, Pixmap, Option<[cut::Mask; 2]>, bool)> {
        let (photo, mut bare, _) = self.bench(t, side, fine, &Cut::default())?;
        let f = self.file.as_ref()?;
        let n = f.index.at(t);
        let Some(w) = wipe.map(|w| f.wipers.of(w)) else { return Some((photo, bare, None, false)) };
        let done = w.lay(&mut bare, n);
        Some((photo, bare, w.veil(n), done))
    }

    /// Image à retoucher : entière, puis découpée sans les coups de pinceau. Faux si la découpe manque encore.
    /// `side` : plus grand côté utile. `fine` : prise dans l'original plutôt que dans la copie légère.
    pub fn bench(&self, t: f64, side: u32, fine: bool, cut: &Cut) -> Option<(Pixmap, Pixmap, bool)> {
        let f = self.file.as_ref()?;
        let n = f.index.at(t);
        let scale = |w: u32, h: u32| side as f32 / w.max(h) as f32;
        let light = f.light.get().filter(|l| !fine && !l.failed()).and_then(|l| l.picture(n));
        // Pendant sa préparation, la copie donne une image voisine : ce n'est pas celle qu'on veut peindre.
        let light = light.filter(|(m, _)| *m == n).map(|l| l.1);
        let a = light.or_else(|| {
            let shrink = (1.0 / scale(self.width, self.height)).log2().floor().clamp(0.0, 5.0) as u32;
            self.exact(f, n, shrink)
        })?;
        let photo = a.level(scale(a.image.width(), a.image.height())).clone();
        let mask = if cut.mode == CutMode::Auto { f.mask(n) } else { None };
        let ready = cut.mode != CutMode::Auto || mask.is_some();
        let bare = cut::bare(&photo, mask.as_deref(), cut);
        Some((photo, bare, ready))
    }

    /// Pose des coups de pinceau sur l'image montrée à cet instant. Faux si l'un d'eux n'a pas encore pu suivre.
    pub fn lay(&self, paint: &mut Paint, touches: &[Touch], t: f64) -> bool {
        let mut all = true;
        for touch in touches {
            match self.place(touch, t) {
                Place::Here(g) => paint.touch_moved(touch, &g),
                Place::Gone => {}
                Place::Unknown => all = false,
            }
        }
        all
    }

    /// Instants des images où l'on peut peindre : toutes, sauf si la cadence dépasse 30 par seconde.
    pub fn instants(&self) -> Vec<f64> {
        let one = |f: &Opened| f.index.spaced().iter().map(|n| f.index.pts(*n as usize)).collect();
        self.file.as_ref().map(one).unwrap_or_default()
    }

    /// Image de rang `n` prise dans l'original, sans son grain si on le demande.
    fn pure(&self, f: &Opened, n: usize, shrink: u32, neat: Option<Neat>) -> Option<Arc<Asset>> {
        let Some(set) = neat.filter(|s| !s.is_idle()) else { return self.exact(f, n, shrink) };
        let from = (false, shrink);
        if let Some(a) = f.washed(n, from, set) {
            return Some(a);
        }
        let planes = |m: usize| f.compared(m, from, || Some(neat::Ready::new(&*self.planes(f, m)?, shrink)));
        let last = f.index.len() - 1;
        let near: Vec<_> = (n.saturating_sub(neat::REACH)..=(n + neat::REACH).min(last)).filter(|m| f.together(n, *m)).collect();
        let mut near: Vec<_> = near.into_iter().filter_map(|m| Some((m, planes(m)?))).collect();
        let me = near.iter().position(|m| m.0 == n)?;
        let me = near.remove(me).1;
        let others: Vec<_> = near.into_iter().map(|m| m.1).collect();
        let p = self.planes(f, n)?;
        let out = neat::clean(&me, &others, &set, neat::share());
        let a = Arc::new(Asset::plain(color::to_rgba_from(&out, p.bits, color::told(f.tint, &p), f.index.track.turn, 0)?));
        f.wash(n, from, set, a.clone());
        Some(a)
    }

    /// Image de rang `n`, telle que le fichier la garde.
    fn planes(&self, f: &Opened, n: usize) -> Option<Arc<Planes>> {
        let mut pool = lock(&f.pool);
        let found = guarded(|| pool.fetch(&self.path, &f.index, n));
        found
            .map_err(|e| {
                pool.readers.clear();
                pool.fault = Some(format!("Vidéo illisible ({}) : {e}.", self.name));
            })
            .ok()
    }

    fn exact(&self, f: &Opened, n: usize, shrink: u32) -> Option<Arc<Asset>> {
        let mut pool = lock(&f.pool);
        if let Some(i) = pool.drawn.iter().position(|d| (d.0, d.1) == (n, shrink)) {
            // La plus récente en dernier.
            let d = pool.drawn.remove(i);
            pool.drawn.push(d);
            return pool.drawn.last().map(|d| d.2.clone());
        }
        drop(pool);
        let planes = self.planes(f, n)?;
        let asset = Arc::new(Asset::plain(color::to_rgba(&planes, f.tint, f.index.track.turn, shrink)?));
        let mut pool = lock(&f.pool);
        pool.drawn.push((n, shrink, asset.clone()));
        if pool.drawn.len() > KEEP {
            pool.drawn.remove(0);
        }
        Some(asset)
    }

    /// Annonce un export qui montrera ces instants, depuis `workers` cœurs à la fois.
    /// `layers` : passages de cette vidéo visibles ensemble. `neat` : leur grain est retiré, avec l'aide des images voisines.
    pub fn expect(&self, shots: impl Iterator<Item = Shot>, workers: usize, layers: usize, neat: bool) {
        if let Some(f) = &self.file {
            let more = if neat { neat::REACH } else { 0 };
            let set = shots.map(|s| f.ranks(s)).flat_map(|(a, b)| a.saturating_sub(more)..=b.map_or(a, |b| b.0) + more).collect();
            let mut pool = lock(&f.pool);
            pool.pass = Some((set, (workers * 3 + more * 2) * layers.max(1)));
            lock(&f.neat).room = if neat { (workers * 2 + more * 2 + 1) * layers.max(1) } else { 0 };
            pool.fault = None;
        }
    }

    /// Fin de l'export : la mémoire est rendue.
    pub fn release(&self) {
        if let Some(f) = &self.file {
            let mut pool = lock(&f.pool);
            pool.pass = None;
            pool.kept.clear();
            pool.drawn.clear();
            pool.readers.truncate(1);
            *lock(&f.neat) = Washed::default();
        }
    }

    /// Erreur rencontrée en lisant l'original.
    pub fn fault(&self) -> Option<String> {
        self.file.as_ref().and_then(|f| lock(&f.pool).fault.clone())
    }

    /// Nombre de fois qu'il a fallu repartir d'une image complète.
    pub fn jumps(&self) -> usize {
        self.file.as_ref().map_or(0, |f| {
            let p = lock(&f.pool);
            p.jumps + p.readers.iter().map(|r| r.0.jumps).sum::<usize>()
        })
    }

    pub fn has_sound(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.index.track.sound && !matches!(f.sound.get(), Some(Err(_))))
    }

    /// Pourquoi le son ne se lit pas.
    pub fn sound_error(&self) -> Option<&str> {
        self.file.as_ref()?.sound.get()?.as_ref().err().map(String::as_str)
    }

    /// Son de la vidéo, s'il est déjà lu.
    pub fn sound_ready(&self) -> Option<&Arc<Audio>> {
        self.file.as_ref()?.sound.get()?.as_ref().ok()
    }

    /// Son de la vidéo, lu maintenant s'il ne l'est pas encore.
    pub fn sound(&self) -> Option<&Arc<Audio>> {
        let f = self.file.as_ref().filter(|f| f.index.track.sound)?;
        let read = || {
            let t = &f.index.track;
            guarded(|| {
                let src = SoundOnly::open(&self.path, &t.hidden).map_err(|e| e.to_string())?;
                Audio::of_video(Box::new(src), t.sound_shift, self.duration)
            })
            .map(Arc::new)
        };
        f.sound.get_or_init(read).as_ref().ok()
    }

    /// Tout ce qu'on y entend, en léger. `told` reçoit la part déjà lue, et rend faux pour arrêter.
    pub fn skim(&self, told: &mut dyn FnMut(f32) -> bool) -> Result<Skim, String> {
        let f = self.file.as_ref().filter(|f| f.index.track.sound).ok_or("Cette vidéo n'a pas de son")?;
        let t = &f.index.track;
        let src = SoundOnly::open(&self.path, &t.hidden).map_err(|e| e.to_string())?;
        Skim::read(Box::new(src), t.sound_shift, Some(self.duration), told)
    }

    /// Son de la vidéo à une autre vitesse, s'il est prêt.
    pub fn paced_ready(&self, pace: Pace) -> Option<Arc<Paced>> {
        let paces = lock(&self.file.as_ref()?.paces);
        let raw = self.sound_ready()?;
        paces.iter().find(|p| p.pace() == pace && p.is_of(raw)).cloned()
    }

    /// `audio`, son de cette vidéo ou sa version améliorée, à une autre vitesse. En attendant, la version d'avant.
    pub(crate) fn paced_near(&self, pace: Pace, audio: &Arc<Audio>) -> Option<Arc<Paced>> {
        let paces = lock(&self.file.as_ref()?.paces);
        let mut same = paces.iter().filter(|p| p.pace() == pace);
        same.clone().find(|p| p.is_of(audio)).or(same.next_back()).cloned()
    }

    /// Son de la vidéo à une autre vitesse, préparé maintenant s'il ne l'est pas encore.
    pub fn paced(&self, pace: Pace) -> Option<Arc<Paced>> {
        self.paced_on(pace, &self.sound()?.clone())
    }

    pub(crate) fn paced_on(&self, pace: Pace, audio: &Arc<Audio>) -> Option<Arc<Paced>> {
        let paces = &self.file.as_ref()?.paces;
        let ready = lock(paces).iter().find(|p| p.pace() == pace && p.is_of(audio)).cloned();
        Some(ready.unwrap_or_else(|| {
            let p = Arc::new(Paced::new(audio.clone(), pace));
            lock(paces).push(p.clone());
            p
        }))
    }

    /// Prépare en tâche de fond le son aux allures `paces`, avec les améliorations `care`, et oublie les autres.
    /// Une seule préparation à la fois : la suivante part au prochain appel.
    pub fn tune(self: &Arc<Self>, paces: &[Pace], care: Option<&Care>) {
        let (Some(f), Some(raw)) = (&self.file, self.sound_ready()) else { return };
        raw.tend(care);
        // Le son d'origine reste prêt lui aussi : on peut comparer.
        let mut sounds = vec![raw.clone()];
        sounds.extend(care.map(|c| raw.cared_near(c)).filter(|a| !Arc::ptr_eq(a, raw)));
        let ready = |p: Pace, a: &Arc<Audio>| lock(&f.paces).iter().any(|q| q.pace() == p && q.is_of(a));
        let mut next = None;
        for p in paces.iter().filter(|p| !p.is_plain()) {
            next = next.or(sounds.iter().rev().find(|a| !ready(*p, a)).map(|a| (*p, a.clone())));
        }
        lock(&f.paces).retain(|q| paces.contains(&q.pace()) && (next.is_some() || sounds.iter().any(|a| q.is_of(a))));
        if let Some((pace, audio)) = next
            && !f.pacing.swap(true, Relaxed)
        {
            let me = self.clone();
            std::thread::spawn(move || {
                _ = guarded(|| Ok(me.paced_on(pace, &audio)));
                me.file.iter().for_each(|f| f.pacing.store(false, Relaxed));
            });
        }
    }

    /// Prépare la copie légère et le son en tâche de fond. `dir` garde les copies d'une fois sur l'autre.
    pub fn prepare(self: &Arc<Self>, dir: &Path) {
        let Some(f) = &self.file else { return };
        if f.light.get().is_some() {
            return;
        }
        // Prêt à servir dès la première demande, avec ce qu'une fois précédente a laissé.
        f.matte.get_or_init(|| Matte::new(&self.path, f.index.clone(), f.tint, f.sight, Some(dir)));
        f.trail.get_or_init(|| self.new_trail(f, Some(dir)));
        f.paths.get_or_init(|| Paths::new(&self.path, f.index.clone(), Some(dir)));
        f.sway.get_or_init(|| self.new_sway(f, Some(dir)));
        f.wipers.keep_in(dir);
        let light = Light::start(&self.path, f.index.clone(), f.tint, dir);
        _ = f.light.set(light);
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            if let Some(v) = me.upgrade() {
                v.sound();
            }
        });
    }

    /// Part déjà prête de la copie légère. Rien quand il n'y a plus rien à attendre.
    pub fn progress(&self) -> Option<f32> {
        self.file.as_ref()?.light.get()?.progress()
    }
}

/// Explique une erreur de décodeur sans son vocabulaire.
fn why(e: &str) -> String {
    let e = e.to_lowercase();
    if ["unsupported", "not supported", "4:4:4", "bit depth"].iter().any(|w| e.contains(w)) {
        "ses images utilisent une variante rare du format. Convertis-la en MP4 (H.264)".into()
    } else {
        "ses images sont abîmées".into()
    }
}

/// Part en dessous de laquelle un mélange ne se voit pas.
const FAINT: f32 = 0.04;

impl Opened {
    /// Image déjà nettoyée.
    fn washed(&self, n: usize, from: Origin, set: Neat) -> Option<Arc<Asset>> {
        lock(&self.neat).drawn.iter().find(|d| (d.0, d.1, d.2) == (n, from, set)).map(|d| d.3.clone())
    }

    fn wash(&self, n: usize, from: Origin, set: Neat, a: Arc<Asset>) {
        let mut w = lock(&self.neat);
        w.drawn.push((n, from, set, a));
        if w.drawn.len() > KEEP {
            w.drawn.remove(0);
        }
    }

    /// Image de rang `n` prête à être comparée, faite une seule fois.
    fn compared(&self, n: usize, from: Origin, make: impl FnOnce() -> Option<neat::Ready>) -> Option<Arc<neat::Ready>> {
        let find = |w: &mut Washed| {
            let i = w.ready.iter().position(|r| (r.0, r.1) == (n, from))?;
            let r = w.ready.remove(i);
            w.ready.push(r);
            w.ready.last().map(|r| r.2.clone())
        };
        if let Some(r) = find(&mut lock(&self.neat)) {
            return Some(r);
        }
        let r = Arc::new(make()?);
        let mut w = lock(&self.neat);
        w.ready.push((n, from, r.clone()));
        while w.ready.len() > w.room.max(neat::REACH * 2 + 2) {
            w.ready.remove(0);
        }
        Some(r)
    }

    /// Vrai si ces deux images se suivent sans trou : au-delà d'un arrêt, il n'y a plus rien à comparer.
    fn together(&self, a: usize, b: usize) -> bool {
        let gap = (self.index.pts(a) - self.index.pts(b)).abs();
        gap < self.index.usual * (a.abs_diff(b) as f64 + 1.5)
    }

    /// Image de la copie légère, sans son grain.
    fn neat_light(&self, l: &Arc<Light>, n: usize, scale: f32, set: Neat) -> Option<Arc<Asset>> {
        if set.is_idle() {
            return None;
        }
        // Nettoyée à la taille où elle se montre.
        let from = (true, (1.0 / scale.max(1e-4)).log2().round().clamp(0.0, 3.0) as u32);
        if let Some(a) = self.washed(n, from, set) {
            return Some(a);
        }
        // Moins de voisines que pour l'export : l'aperçu doit suivre la lecture.
        let mut others = Vec::new();
        let get = |m: usize| {
            self.compared(m, from, || {
                let (found, a) = l.picture(m)?;
                (found == m).then(|| neat::Ready::new(&color::from_rgba(&a.image), from.1))
            })
        };
        let me = get(n)?;
        let (before, after) = l.beside(n);
        for m in [before, after].into_iter().flatten().filter(|m| self.together(n, *m)) {
            others.extend(get(m));
        }
        let out = neat::clean(&me, &others, &set, neat::share());
        let a = Arc::new(Asset::plain(color::to_rgba(&out, color::SCREEN, 0, 0)?));
        self.wash(n, from, set, a.clone());
        Some(a)
    }

    /// Retire de l'image de rang `n` ce qui est à effacer. Tant que ce n'est pas prêt, elle reste telle quelle.
    fn clean(&self, a: Arc<Asset>, n: usize, wipe: Option<&Wipe>) -> Arc<Asset> {
        let Some(w) = wipe.filter(|w| !w.is_idle()).map(|w| self.wipers.of(w)) else { return a };
        let mut pm = a.image.clone();
        if !w.lay(&mut pm, n) && w.error().is_none() {
            wish(Want::Wiped(w, n));
        }
        Arc::new(Asset::plain(pm))
    }

    /// Retire le fond de l'image de rang `n`. Tant que son masque n'est pas prêt, elle reste entière.
    fn trim(&self, a: Arc<Asset>, n: usize, scale: f32, cut: &Cut) -> Arc<Asset> {
        let mask = match cut.mode {
            CutMode::Keep => return a,
            CutMode::Key | CutMode::Paint | CutMode::Sky => None,
            CutMode::Auto => match self.mask(n) {
                None => return a,
                m => m,
            },
        };
        let moved = self.trail.get().map_or_else(Vec::new, |l| {
            let place = |t| match l.place(t, n) {
                Place::Here(g) => Some((t, g)),
                Place::Gone => None,
                Place::Unknown => {
                    if l.error().is_none() {
                        wish(Want::Trail(Arc::clone(l), Box::new(Touch::clone(t)), n));
                    }
                    None
                }
            };
            cut.touches.iter().filter_map(place).collect()
        });
        Arc::new(Asset::plain(cut::apply_moved(a.level(scale), mask.as_deref(), cut, &moved)))
    }

    /// Masque de l'image de rang `n`, s'il est prêt.
    fn mask(&self, n: usize) -> Option<Arc<cut::Mask>> {
        let matte = self.matte.get()?;
        let m = matte.mask(n);
        if m.is_none() && matte.error().is_none() {
            wish(Want::Matte(Arc::clone(matte), n));
        }
        m
    }

    /// Rang de l'image à montrer, et de la suivante avec sa part quand elles se fondent.
    fn ranks(&self, shot: Shot) -> (usize, Option<(usize, f32)>) {
        let (index, alone) = (&self.index, self.index.at(shot.t));
        let Some(speed) = shot.soft else { return (alone, None) };
        let a = index.begun(shot.t);
        if a + 1 >= index.len() {
            return (alone, None);
        }
        let k = index.share(a, a + 1, shot.t, speed, index.usual);
        match k {
            _ if k < FAINT => (alone, None),
            _ if k > 1.0 - FAINT => (a + 1, None),
            _ => (a, Some((a + 1, k))),
        }
    }
}

/// Une image à dessiner, et où y prendre chaque point montré quand la vidéo est stabilisée.
pub(crate) type Laid = (Arc<Asset>, Option<Homo>);

fn alone((n, a): (usize, Arc<Asset>), calm: Option<&Calm>) -> Laid {
    (a, calm.map(|c| c.at(n)))
}

/// Deux images qui se fondent. La caméra a bougé de l'une à l'autre : la seconde se remet d'abord sur la première.
fn pair((n, a): (usize, Arc<Asset>), (m, b): (usize, Arc<Asset>), k: f32, calm: Option<&Calm>) -> Option<Laid> {
    let Some(c) = calm.filter(|_| n != m) else { return Some((melt(a, b, k)?, calm.map(|c| c.at(n)))) };
    let b = lay_over(&b, &c.at(m).after(&c.at(n).back()));
    Some((melt(a, b, k)?, Some(c.at(n))))
}

/// L'image dont chaque point est pris là où `to` l'envoie.
fn lay_over(a: &Asset, to: &Homo) -> Arc<Asset> {
    let src = &a.image;
    let (w, h) = (src.width() as usize, src.height() as usize);
    let m = to.pixels(w, h).0;
    let mut pm = src.clone();
    let from = src.data();
    for (y, row) in pm.data_mut().chunks_exact_mut(w * 4).enumerate() {
        for (x, d) in row.chunks_exact_mut(4).enumerate() {
            let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
            let z = m[6] * x + m[7] * y + m[8];
            let u = (((m[0] * x + m[1] * y + m[2]) / z - 0.5) as f32).within(0.0, w as f32 - 1.001);
            let v = (((m[3] * x + m[4] * y + m[5]) / z - 0.5) as f32).within(0.0, h as f32 - 1.001);
            let (i, j) = (u as usize, v as usize);
            let (u, v) = (u - i as f32, v - j as f32);
            let p = |k: usize, c: usize| from[k * 4 + c] as f32;
            let k = j * w + i;
            let (right, down) = ((i + 1 < w) as usize, if j + 1 < h { w } else { 0 });
            for c in 0..4 {
                let top = p(k, c) + (p(k + right, c) - p(k, c)) * u;
                let low = p(k + down, c) + (p(k + down + right, c) - p(k + down, c)) * u;
                d[c] = (top + (low - top) * v + 0.5) as u8;
            }
        }
    }
    Arc::new(Asset::plain(pm))
}

/// Mélange deux images de même taille ; `k` est la part de la seconde.
fn melt(a: Arc<Asset>, b: Arc<Asset>, k: f32) -> Option<Arc<Asset>> {
    let mut pm = a.image.clone();
    let k = (k * 256.0).round() as u16;
    for (d, s) in pm.data_mut().iter_mut().zip(b.image.data()) {
        *d = ((*d as u16 * (256 - k) + *s as u16 * k + 128) >> 8) as u8;
    }
    Some(Arc::new(Asset::plain(pm)))
}

impl Pool {
    fn fetch(&mut self, path: &Path, index: &Arc<Index>, n: usize) -> Result<Arc<Planes>, String> {
        self.clock += 1;
        let now = self.clock;
        if let Some(k) = self.kept.iter_mut().find(|k| k.rank == n) {
            k.used = now;
            return Ok(k.planes.clone());
        }
        // Le lecteur qui arrivera le plus vite à cette image, ou un nouveau départ.
        let jump = index.order[n] as usize - index.key(n);
        let best = (0..self.readers.len()).filter_map(|i| Some((self.readers[i].0.ahead(n)?, i))).min();
        let i = match best {
            Some((a, i)) if a <= jump + SLACK => i,
            _ if self.readers.len() < READERS => {
                self.readers.push((Reader::new(path, index.clone(), threads())?, now));
                self.readers.len() - 1
            }
            _ => (0..self.readers.len()).min_by_key(|i| self.readers[*i].1).unwrap(),
        };
        self.readers[i].1 = now;
        self.readers[i].0.seek(n, SLACK)?;
        let mut found: Option<Arc<Planes>> = None;
        while let Some((m, p)) = self.readers[i].0.next()? {
            let p = Arc::new(p);
            // Une image abîmée peut manquer : on montre alors sa voisine.
            if m <= n || found.is_none() {
                found = Some(p.clone());
            }
            if m > n || self.pass.as_ref().is_some_and(|w| w.0.contains(&m)) {
                self.keep(m, p, now);
            }
            if m >= n {
                break;
            }
        }
        let found = found.ok_or("une image est illisible")?;
        if !self.kept.iter().any(|k| k.rank == n) {
            self.keep(n, found.clone(), now);
        }
        Ok(found)
    }

    fn keep(&mut self, rank: usize, planes: Arc<Planes>, used: u64) {
        self.kept.push(Kept { rank, planes, used });
        let max = self.pass.as_ref().map_or(KEEP, |p| p.1.max(KEEP));
        while self.kept.len() > max {
            let old = (0..self.kept.len()).min_by_key(|i| (self.kept[*i].used, self.kept[*i].rank)).unwrap();
            self.kept.swap_remove(old);
        }
    }
}
