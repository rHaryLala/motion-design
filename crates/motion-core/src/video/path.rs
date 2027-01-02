//! Le trajet, dans une vidéo, des points posés par la personne. Chacun est suivi en avant et en arrière, en tâche
//! de fond ; entre deux points, on passe de l'un à l'autre là où ils sont d'accord.

use super::book::For;
use super::decode::{Data, Planes, Reader};
use super::index::{Bytes, Index};
use super::light::key;
use super::spot::{Gray, Spot, Step};
use super::{SLACK, guarded, lock, threads};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock};

const MAGIC: &[u8; 8] = b"MDPOINT1";
/// Plus petit et plus grand côté long d'une image où l'on cherche.
const SIDE: usize = 1280;
/// Images gardées ensemble pour reculer.
const CHUNK: usize = 48;
/// Points gardés sans être demandés, pour qu'annuler une correction ne refasse pas le calcul.
const RUNS: usize = 64;
/// Images de suite qu'on peut manquer sans que l'objet soit dit caché : un flou, un éclair.
const BLINK: usize = 3;
/// Temps pendant lequel on cherche un objet caché, puis celui que prend un calque pour s'effacer, en secondes.
const PATIENCE: f64 = 2.0;
const FADE: f64 = 0.2;
/// Images sur lesquelles on passe d'un point au suivant.
const BLEND: usize = 12;
/// Écart entre deux trajets, en proportion de l'image, sous lequel ils suivent le même objet.
const AGREE: f32 = 0.02;
/// Largeur du lissage, en images : la place tremble moins que la taille.
const CALM: f32 = 1.2;
const CALMER: f32 = 4.0;

/// Un point posé : instant du fichier, et place dans l'image, de 0 à 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at: f64,
    pub x: f32,
    pub y: f32,
}

/// Trajet demandé : ses points, et le passage du fichier où il sert, en secondes.
#[derive(Clone, Debug, PartialEq)]
pub struct Quest {
    pub marks: Vec<Mark>,
    pub from: f64,
    pub to: f64,
}

/// Où est l'objet sur une image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub x: f32,
    pub y: f32,
    /// Taille par rapport à celle qu'il avait au premier point.
    pub scale: f32,
    /// 1 : bien visible. 0 : caché. Entre les deux, le calque s'efface ou revient.
    pub seen: f32,
    /// Faux tant que le calcul peut encore changer la réponse.
    pub sure: bool,
}

impl Held {
    /// Entre deux images ; `k` est la part de la seconde.
    pub fn mix(&self, o: &Held, k: f32) -> Held {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Held { x: m(self.x, o.x), y: m(self.y, o.y), scale: m(self.scale, o.scale), seen: m(self.seen, o.seen), sure: self.sure && o.sure }
    }
}

/// Une image du trajet, dans le sens où l'on avance.
#[derive(Clone, Copy, Debug)]
struct Dot {
    x: f32,
    y: f32,
    scale: f32,
    seen: bool,
}

#[derive(Default)]
struct Side {
    /// Une par image, à partir de celle qui touche le point.
    dots: Vec<Dot>,
    /// Vrai si l'objet est perdu pour de bon : chercher plus loin ne servirait à rien.
    end: bool,
    /// De quoi continuer. Rien pour un trajet relu : il faudrait repartir du point.
    spot: Option<Box<Spot>>,
}

/// Ce qu'un point a donné.
struct Run {
    mark: Mark,
    root: usize,
    /// En arrière, puis en avant.
    sides: [Side; 2],
}

#[derive(Default)]
struct State {
    want: [Vec<Quest>; 2],
    /// Le plus récemment demandé en dernier.
    runs: Vec<Run>,
    /// Change à chaque image trouvée.
    turn: u64,
    memo: Vec<(Vec<Mark>, u64, Arc<Way>)>,
}

/// Trajet prêt à servir.
struct Way {
    first: usize,
    /// Jamais vide.
    held: Vec<Held>,
    /// Les mêmes places avant d'être lissées.
    raw: Vec<(f32, f32)>,
    /// Avant et après : vrai si l'objet n'y est plus, faux si on ne sait pas encore.
    closed: [bool; 2],
}

pub struct Paths {
    path: PathBuf,
    index: Arc<Index>,
    file: Option<PathBuf>,
    state: Mutex<State>,
    busy: AtomicBool,
    stop: AtomicBool,
    error: OnceLock<String>,
}

/// Tenus par la vidéo : quand elle disparaît, le calcul s'arrête.
pub struct Handle(pub Arc<Paths>);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

/// Travail à faire : quel point, dans quel sens, et jusqu'où.
#[derive(Clone, Copy, PartialEq)]
struct Job {
    mark: Mark,
    root: usize,
    side: usize,
    /// Nombre d'images à trouver depuis le point.
    goal: usize,
}

/// Place dans l'image du fichier, qui peut être couchée, d'un point de l'image redressée. De 0 à 1.
fn lay(turn: u8, (x, y): (f32, f32)) -> (f32, f32) {
    match turn {
        1 => (y, 1.0 - x),
        2 => (1.0 - x, 1.0 - y),
        3 => (1.0 - y, x),
        _ => (x, y),
    }
}

/// L'inverse.
fn stand(turn: u8, p: (f32, f32)) -> (f32, f32) {
    lay(match turn { 1 => 3, 3 => 1, t => t }, p)
}

/// Clarté d'une image, réduite pour que son plus grand côté ne dépasse pas `side`.
pub(super) fn gray(p: &Planes, side: usize) -> Gray {
    let k = p.w.max(p.h).div_ceil(side).max(1);
    let (w, h) = ((p.w / k).max(2), (p.h / k).max(2));
    fn shrink<T: Copy + Into<u32>>(d: &[T], p: &Planes, k: usize, w: usize, h: usize) -> Vec<u8> {
        let part = (k * k) as u32;
        let down = p.bits.saturating_sub(8);
        let mut out = Vec::with_capacity(w * h);
        let mut sum = vec![0u32; w];
        for y in 0..h {
            sum.fill(part / 2);
            for r in d[y * k * p.w..].chunks_exact(p.w).take(k) {
                sum.iter_mut().zip(r.chunks_exact(k)).for_each(|(s, c)| *s += c.iter().map(|v| (*v).into()).sum::<u32>());
            }
            out.extend(sum.iter().map(|s| (s / part >> down).min(255) as u8));
        }
        out
    }
    let v = match &p.data {
        Data::B8(d) => shrink(&d[0], p, k, w, h),
        Data::B16(d) => shrink(&d[0], p, k, w, h),
    };
    Gray::new(w, h, v)
}

impl Side {
    /// Vrai s'il n'y a plus rien à trouver jusqu'à `goal`.
    fn done(&self, goal: usize) -> bool {
        self.end || self.dots.len() >= goal
    }
}

impl Paths {
    pub fn new(path: &Path, index: Arc<Index>, dir: Option<&Path>) -> Handle {
        let file = dir.map(|d| d.join(format!("{:016x}.point", key(path, &index))));
        let runs = file.as_deref().and_then(|f| fs::read(f).ok()).and_then(|b| unfold(&b, index.len())).unwrap_or_default();
        let state = State { runs, ..State::default() };
        Handle(Arc::new(Paths {
            path: path.into(),
            index,
            file,
            state: Mutex::new(state),
            busy: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: OnceLock::new(),
        }))
    }

    pub fn need(self: &Arc<Self>, who: For, quests: Vec<Quest>) {
        lock(&self.state).want[who as usize] = quests;
        if self.next_job().is_some() && !self.busy.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || me.work());
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.get().map(String::as_str)
    }

    /// Part déjà trouvée de ce qui est demandé. Rien quand il n'y a plus rien à attendre.
    pub fn progress(&self, who: For) -> Option<f32> {
        if self.error().is_some() {
            return None;
        }
        let s = lock(&self.state);
        let (mut all, mut found, mut left) = (0, 0, false);
        for j in s.want[who as usize].iter().flat_map(|q| self.jobs(q)) {
            let side = s.run(&j.mark).map(|r| &r.sides[j.side]);
            let n = side.map_or(0, |s| if s.done(j.goal) { j.goal } else { s.dots.len() });
            left |= n < j.goal;
            (all, found) = (all + j.goal, found + n);
        }
        left.then(|| found as f32 / all.max(1) as f32)
    }

    /// Où est, sur l'image de rang `n`, l'objet désigné par ces points.
    pub fn at(&self, marks: &[Mark], n: usize) -> Option<Held> {
        let w = self.way(marks)?;
        let i = n.saturating_sub(w.first).min(w.held.len() - 1);
        let h = w.held[i];
        // Au-delà de ce qui est trouvé, l'objet est là où on l'a vu en dernier.
        Some(if w.first + i == n { h } else { Held { sure: w.closed[(n > w.first) as usize], ..h } })
    }

    /// La même chose dans une vidéo stabilisée : `lay` dit où se montre un point d'une image. Le trajet est lissé une
    /// fois redressé ; avant, le tremblement y serait pris pour une erreur.
    pub fn laid(&self, marks: &[Mark], n: usize, lay: impl Fn(usize, (f32, f32)) -> (f32, f32)) -> Option<Held> {
        let h = self.at(marks, n)?;
        let w = self.way(marks)?;
        let on = n.checked_sub(w.first).filter(|i| *i < w.held.len());
        let (x, y) = match on {
            Some(i) => bell(i, w.held.len(), CALM, |k| w.held[k].seen == 0.0, |k| lay(w.first + k, w.raw[k]).into()).into(),
            None => lay(n, (h.x, h.y)),
        };
        Some(Held { x, y, ..h })
    }

    /// Vrai si l'aperçu n'a plus rien à attendre pour cette image.
    pub fn settled(&self, marks: &[Mark], n: usize) -> bool {
        self.error().is_some() || self.at(marks, n).is_none_or(|h| h.sure)
    }

    /// Image où un point a été posé.
    fn root(&self, m: &Mark) -> usize {
        self.index.at(m.at)
    }

    /// Points rangés dans l'ordre, avec leur image. Deux sur la même : le dernier posé compte.
    fn sorted(&self, marks: &[Mark]) -> Vec<(usize, Mark)> {
        let all: BTreeMap<usize, Mark> = marks.iter().map(|m| (self.root(m), *m)).collect();
        all.into_iter().collect()
    }

    fn jobs(&self, q: &Quest) -> Vec<Job> {
        let marks = self.sorted(&q.marks);
        let (from, to) = (self.index.at(q.from), self.index.at(q.to));
        let mut out = Vec::new();
        let mut add = |(root, mark), side, goal| out.push(Job { mark, root, side, goal });
        // Après le dernier point, puis avant le premier.
        if let (Some(a), Some(z)) = (marks.first(), marks.last()) {
            if to > z.0 {
                add(*z, 1, to - z.0);
            }
            if from < a.0 {
                add(*a, 0, a.0 - from);
            }
        }
        // Entre deux points, chacun est suivi jusqu'à l'autre.
        for m in marks.windows(2).filter(|m| m[1].0 > from && m[0].0 < to) {
            add(m[0], 1, m[1].0 - m[0].0);
            add(m[1], 0, m[1].0 - m[0].0);
        }
        out
    }

    fn next_job(&self) -> Option<Job> {
        if self.stop.load(Relaxed) || self.error().is_some() {
            return None;
        }
        let s = lock(&self.state);
        let left = |j: &Job| s.run(&j.mark).is_none_or(|r| !r.sides[j.side].done(j.goal));
        // Un export attend : il passe devant.
        s.want.iter().rev().flatten().flat_map(|q| self.jobs(q)).find(left)
    }

    fn wanted(&self, j: &Job) -> bool {
        let s = lock(&self.state);
        !self.stop.load(Relaxed) && s.want.iter().flatten().flat_map(|q| self.jobs(q)).any(|k| (k.mark, k.side) == (j.mark, j.side))
    }

    fn work(&self) {
        loop {
            while let Some(j) = self.next_job() {
                match guarded(|| self.follow(j)) {
                    Err(e) if !self.stop.load(Relaxed) => _ = self.error.set(format!("Suivi impossible : {e}")),
                    _ => self.save(),
                }
            }
            self.busy.store(false, Relaxed);
            // Une demande a pu arriver pendant la fin du calcul.
            if self.next_job().is_none() || self.busy.swap(true, Relaxed) {
                return;
            }
        }
    }

    /// Suit un point dans un sens, aussi loin qu'il le faut.
    fn follow(&self, j: Job) -> Result<(), String> {
        let (mut spot, have) = {
            let mut s = lock(&self.state);
            let side = s.side(&j);
            match side.spot.take() {
                Some(p) => (Some(p), side.dots.len()),
                None => {
                    side.dots.clear();
                    (None, 0)
                }
            }
        };
        let patience = (PATIENCE / self.index.usual) as usize;
        std::thread::scope(|sc| {
            let (give, take) = sync_channel::<(usize, Option<Gray>)>(3);
            let reader = sc.spawn(move || self.read(j, if have > 0 { have + 1 } else { 0 }, &give));
            let mut last = None;
            let mut missed = 0;
            let mut size = (1.0, 1.0);
            for (k, img) in take {
                if let Some(g) = &img {
                    size = g.size();
                }
                if k == 0 {
                    let g = img.ok_or("l'image du point est illisible")?;
                    let (x, y) = lay(self.index.track.turn, (j.mark.x, j.mark.y));
                    spot = Some(Box::new(Spot::new(&g, x * size.0, y * size.1)));
                    continue;
                }
                let Some(p) = &mut spot else { return Err("l'image du point manque".to_string()) };
                let s = match img {
                    Some(g) => p.next(&g),
                    None => Step { seen: false, ..last.unwrap_or(Step { x: 0.0, y: 0.0, scale: 1.0, seen: false }) },
                };
                last = Some(s);
                missed = if s.seen { 0 } else { missed + 1 };
                let (x, y) = stand(self.index.track.turn, (s.x / size.0, s.y / size.1));
                let mut state = lock(&self.state);
                state.turn += 1;
                let side = state.side(&j);
                side.dots.push(Dot { x, y, scale: s.scale, seen: s.seen });
                side.end = missed > patience;
                if side.end || k >= j.goal {
                    break;
                }
                drop(state);
                if k % 8 == 0 && !self.wanted(&j) {
                    break;
                }
            }
            let mut state = lock(&self.state);
            state.side(&j).spot = spot;
            drop(state);
            reader.join().map_err(|_| "calcul interrompu".to_string())?
        })
    }

    /// Lit les images dans le sens où l'on avance, de la `from`-ième depuis le point jusqu'au but.
    fn read(&self, j: Job, from: usize, give: &std::sync::mpsc::SyncSender<(usize, Option<Gray>)>) -> Result<(), String> {
        let mut r = Reader::new(&self.path, self.index.clone(), threads())?;
        if j.side == 1 {
            let mut k = from;
            r.seek(j.root + from, SLACK)?;
            while k <= j.goal {
                let Some((n, p)) = r.next()? else { break };
                // Une image abîmée manque : on la saute, sans se décaler.
                while n > j.root + k && k <= j.goal {
                    if give.send((k, None)).is_err() {
                        return Ok(());
                    }
                    k += 1;
                }
                if n == j.root + k && k <= j.goal {
                    if give.send((k, Some(gray(&p, SIDE)))).is_err() {
                        return Ok(());
                    }
                    k += 1;
                }
            }
            for k in k..=j.goal {
                if give.send((k, None)).is_err() {
                    break;
                }
            }
            return Ok(());
        }
        let mut k = from;
        while k <= j.goal {
            let last = j.root - k;
            let first = (last + 1).saturating_sub(CHUNK).max(j.root - j.goal);
            let mut all: Vec<Option<Gray>> = (first..=last).map(|_| None).collect();
            r.seek(first, SLACK)?;
            while let Some((n, p)) = r.next()? {
                if (first..=last).contains(&n) {
                    all[n - first] = Some(gray(&p, SIDE));
                }
                if n >= last {
                    break;
                }
            }
            for g in all.into_iter().rev() {
                if give.send((k, g)).is_err() {
                    return Ok(());
                }
                k += 1;
            }
        }
        Ok(())
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let b = fold(&lock(&self.state).runs, self.index.len());
        let part = f.with_extension("part");
        // Sans place sur le disque, le trajet sera simplement refait la fois suivante.
        _ = f.parent().map(fs::create_dir_all);
        _ = fs::write(&part, b).and_then(|_| fs::rename(&part, f));
    }

    fn way(&self, marks: &[Mark]) -> Option<Arc<Way>> {
        let mut s = lock(&self.state);
        let turn = s.turn;
        if let Some(w) = s.memo.iter().find(|m| m.1 == turn && m.0 == marks) {
            return Some(w.2.clone());
        }
        let w = Arc::new(self.trace(&s, marks)?);
        s.memo.retain(|m| m.0 != marks);
        s.memo.push((marks.to_vec(), turn, w.clone()));
        if s.memo.len() > 16 {
            s.memo.remove(0);
        }
        Some(w)
    }
}

impl State {
    fn run(&self, m: &Mark) -> Option<&Run> {
        self.runs.iter().find(|r| r.mark == *m)
    }

    fn side(&mut self, j: &Job) -> &mut Side {
        let i = self.runs.iter().position(|r| r.mark == j.mark).unwrap_or_else(|| {
            let used = |r: &Run| self.want.iter().flatten().any(|q| q.marks.contains(&r.mark));
            if self.runs.len() >= RUNS
                && let Some(i) = self.runs.iter().position(|r| !used(r))
            {
                self.runs.remove(i);
            }
            self.runs.push(Run { mark: j.mark, root: j.root, sides: Default::default() });
            self.runs.len() - 1
        });
        &mut self.runs[i].sides[j.side]
    }
}

impl Paths {
    /// Assemble les trajets de tous les points en un seul.
    fn trace(&self, s: &State, marks: &[Mark]) -> Option<Way> {
        let roots = self.sorted(marks);
        let base = self.root(marks.first()?);
        let none = Side::default();
        let side = |m: &Mark, i: usize| s.run(m).map_or(&none, |r| &r.sides[i]);
        let done = |m: &Mark, i: usize, goal| side(m, i).done(goal);
        let (first, last) = (roots.first()?, roots.last()?);
        let (before, after) = (side(&first.1, 0), side(&last.1, 1));
        let start = first.0 - before.dots.len();
        // Un trajet qui avance encore peut changer le lissage et le fondu de ses dernières images.
        let quest = s.want.iter().flatten().filter(|q| q.marks == marks).flat_map(|q| self.jobs(q));
        let goals = quest.fold([usize::MAX; 2], |mut g, j| {
            if (j.side == 0 && j.root == first.0) || (j.side == 1 && j.root == last.0) {
                g[j.side] = if g[j.side] == usize::MAX { j.goal } else { g[j.side].max(j.goal) };
            }
            g
        });
        let margin = (FADE / self.index.usual).ceil() as usize + 6;
        let firm = |s: &Side, goal: usize, k: usize| s.done(goal) || k + margin <= s.dots.len();

        let mut all: Vec<Frame> = Vec::new();
        for (i, d) in before.dots.iter().enumerate().rev() {
            all.push(Frame { dot: d.seen.then_some(*d), known: true, sure: firm(before, goals[0], i + 1), post: false });
        }
        let mut grown = BTreeMap::from([(first.0, 1.0f32)]);
        let mut size = 1.0;
        let post = |m: &Mark, scale| Frame { dot: Some(Dot { x: m.x, y: m.y, scale, seen: true }), known: true, sure: true, post: true };
        all.push(post(&first.1, 1.0));
        for m in roots.windows(2) {
            let (a, b) = (side(&m[0].1, 1), side(&m[1].1, 0));
            let n = m[1].0 - m[0].0;
            let one = |s: &Side, k: usize| s.dots.get(k - 1).copied();
            let seen = |d: Option<Dot>| d.filter(|d| d.seen);
            let both = |k: usize| Some((seen(one(a, k))?, seen(one(b, n - k))?));
            let gap = |k: &usize| both(*k).map(|(a, b)| (a.x - b.x).hypot(a.y - b.y));
            let close = (1..n).filter(|k| gap(k).is_some_and(|g| g < AGREE)).min_by(|i, j| gap(i).unwrap().total_cmp(&gap(j).unwrap()));
            // S'ils ne s'accordent jamais, la correction a raison aussi loin qu'elle remonte.
            let joint = close.or_else(|| (1..n).find(|k| gap(k).is_some()));
            let ends = (seen(a.dots.iter().rev().copied().find(|d| d.seen)), seen(b.dots.iter().rev().copied().find(|d| d.seen)));
            let (fa, fb) = joint.and_then(both).map_or((ends.0.map_or(1.0, |d| d.scale), ends.1.map_or(1.0, |d| d.scale)), |(a, b)| (a.scale, b.scale));
            let next = size * fa / fb.max(1e-3);
            let ready = done(&m[0].1, 1, n) && done(&m[1].1, 0, n);
            for k in 1..n {
                let (x, y) = (one(a, k).map(|d| Dot { scale: d.scale * size, ..d }), one(b, n - k).map(|d| Dot { scale: d.scale * next, ..d }));
                let known = (x.is_some() || a.end) && (y.is_some() || b.end);
                let dot = match (seen(x), seen(y), joint) {
                    (Some(x), Some(y), Some(j)) => {
                        let t = ((k as f32 - j as f32) / BLEND as f32 + 0.5).clamp(0.0, 1.0);
                        // Un vrai désaccord est tranché net : passer de l'un à l'autre glisserait sur le décor.
                        Some(if close.is_some() { x.mix(&y, t * t * (3.0 - 2.0 * t)) } else { y })
                    }
                    (x, y, Some(j)) => if k < j { x } else { y },
                    (x, y, None) => x.or(y),
                };
                all.push(Frame { dot, known, sure: ready, post: false });
            }
            size = next;
            grown.insert(m[1].0, size);
            all.push(post(&m[1].1, size));
        }
        for (i, d) in after.dots.iter().enumerate() {
            let dot = d.seen.then_some(Dot { scale: d.scale * size, ..*d });
            all.push(Frame { dot, known: true, sure: firm(after, goals[1], i + 1), post: false });
        }
        let unit = grown.get(&base).copied().unwrap_or(1.0).max(1e-3);
        let (held, raw) = settle(all, unit, (FADE / self.index.usual) as f32);
        Some(Way { first: start, held, raw, closed: [before.end, after.end] })
    }
}

/// Une image du trajet assemblé.
struct Frame {
    dot: Option<Dot>,
    /// Faux tant qu'on n'a pas regardé cette image.
    known: bool,
    sure: bool,
    /// Vrai là où la personne a posé un point.
    post: bool,
}

impl Dot {
    fn mix(&self, o: &Dot, k: f32) -> Dot {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Dot { x: m(self.x, o.x), y: m(self.y, o.y), scale: m(self.scale, o.scale), seen: true }
    }
}

/// Comble les manques, lisse, et prépare les fondus autour des passages cachés.
fn settle(mut all: Vec<Frame>, unit: f32, fade: f32) -> (Vec<Held>, Vec<(f32, f32)>) {
    let n = all.len();
    blot(&mut all, (fade * 1.5) as usize);
    let mut dots: Vec<Dot> = Vec::with_capacity(n);
    let mut hidden = vec![false; n];
    let seen: Vec<usize> = (0..n).filter(|i| all[*i].dot.is_some()).collect();
    // Il y a toujours au moins un point posé.
    let mut next = 0;
    for (i, f) in all.iter().enumerate() {
        while next < seen.len() && seen[next] < i {
            next += 1;
        }
        let (a, b) = (next.checked_sub(1).map(|k| seen[k]), seen.get(next).copied());
        dots.push(match (f.dot, a, b) {
            (Some(d), ..) => d,
            (None, Some(a), Some(b)) => {
                hidden[i] = f.known && b - a > BLINK + 1;
                all[a].dot.unwrap().mix(&all[b].dot.unwrap(), (i - a) as f32 / (b - a) as f32)
            }
            (None, a, b) => {
                hidden[i] = f.known;
                all[a.or(b).unwrap()].dot.unwrap()
            }
        });
    }
    // Distance à l'image cachée la plus proche, dans les deux sens.
    let mut far = vec![f32::MAX; n];
    let sweep = |far: &mut Vec<f32>, i: usize, last: &mut f32| {
        *last = if hidden[i] { 0.0 } else { *last + 1.0 };
        far[i] = far[i].min(*last);
    };
    let mut last = f32::MAX;
    (0..n).for_each(|i| sweep(&mut far, i, &mut last));
    last = f32::MAX;
    (0..n).rev().for_each(|i| sweep(&mut far, i, &mut last));
    let smooth = |i: usize, sigma: f32, get: fn(&Dot) -> f32| bell(i, n, sigma, |k| hidden[k], |k| [get(&dots[k])])[0];
    let one = |(i, f): (usize, &Frame)| Held {
        x: smooth(i, CALM, |d| d.x),
        y: smooth(i, CALM, |d| d.y),
        scale: smooth(i, CALMER, |d| d.scale) / unit,
        seen: if hidden[i] { 0.0 } else { (far[i] / fade.max(1.0)).min(1.0) },
        sure: f.sure,
    };
    (all.iter().enumerate().map(one).collect(), dots.iter().map(|d| (d.x, d.y)).collect())
}

/// Moyenne en cloche autour de la valeur `i`, parmi `n`, sans franchir celles qui sont cachées.
fn bell<const N: usize>(i: usize, n: usize, sigma: f32, hidden: impl Fn(usize) -> bool, get: impl Fn(usize) -> [f32; N]) -> [f32; N] {
    // Fenêtre toujours centrée : un mouvement régulier n'est ni retardé ni raccourci.
    let room = i.min(n - 1 - i).min((sigma * 2.5) as usize);
    let run = (1..=room).take_while(|k| !hidden(i - k) && !hidden(i + k)).count();
    let (mut sum, mut all) = (get(i), 1.0);
    for k in 1..=run {
        let w = (-0.5 * (k as f32 / sigma).powi(2)).exp();
        let (a, b) = (get(i - k), get(i + k));
        (0..N).for_each(|c| sum[c] += w * (a[c] + b[c]));
        all += 2.0 * w;
    }
    sum.map(|v| v / all)
}

/// Un objet entrevu entre deux passages cachés ferait clignoter le calque : il reste caché.
fn blot(all: &mut [Frame], least: usize) {
    let gone = |f: &Frame| f.dot.is_none() && f.known;
    let n = all.len();
    let mut i = 0;
    while i < n {
        if gone(&all[i]) {
            i += 1;
            continue;
        }
        let end = (i..n).find(|k| gone(&all[*k])).unwrap_or(n);
        if i > 0 && end < n && end - i < least && all[i..end].iter().all(|f| f.known && !f.post) {
            all[i..end].iter_mut().for_each(|f| f.dot = None);
        }
        i = end;
    }
}

fn fold(runs: &[Run], frames: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend((frames as u32).to_be_bytes());
    b.extend((runs.len() as u32).to_be_bytes());
    for r in runs {
        b.extend(r.mark.at.to_bits().to_be_bytes());
        [r.mark.x, r.mark.y].iter().for_each(|v| b.extend(v.to_bits().to_be_bytes()));
        b.extend((r.root as u32).to_be_bytes());
        for s in &r.sides {
            b.push(s.end as u8);
            b.extend((s.dots.len() as u32).to_be_bytes());
            for d in &s.dots {
                [d.x, d.y, d.scale].iter().for_each(|v| b.extend(v.to_bits().to_be_bytes()));
                b.push(d.seen as u8);
            }
        }
    }
    let mut out = MAGIC.to_vec();
    let mut z = ZlibEncoder::new(&mut out, Compression::fast());
    _ = z.write_all(&b).and_then(|_| z.try_finish());
    drop(z);
    out
}

fn unfold(b: &[u8], frames: usize) -> Option<Vec<Run>> {
    let mut raw = Vec::new();
    ZlibDecoder::new(b.strip_prefix(MAGIC)?).take(1 << 28).read_to_end(&mut raw).ok()?;
    let mut b = Bytes(&raw);
    if b.u32()? as usize != frames {
        return None;
    }
    let real = |b: &mut Bytes| b.u32().map(f32::from_bits).filter(|v| v.is_finite());
    let n = b.u32()?;
    let mut runs = Vec::new();
    for _ in 0..n {
        let mark = Mark { at: f64::from_bits(b.u64()?), x: real(&mut b)?, y: real(&mut b)? };
        let root = b.u32()? as usize;
        let mut sides: [Side; 2] = Default::default();
        for (i, s) in sides.iter_mut().enumerate() {
            s.end = b.u8()? != 0;
            for _ in 0..b.u32()? {
                s.dots.push(Dot { x: real(&mut b)?, y: real(&mut b)?, scale: real(&mut b)?, seen: b.u8()? != 0 });
            }
            if s.dots.len() > if i == 0 { root } else { frames.checked_sub(root)? } {
                return None;
            }
        }
        runs.push(Run { mark, root, sides });
    }
    Some(runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn open(name: &str, dir: Option<&Path>) -> Handle {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name);
        let index = super::super::index::read(&mut fs::File::open(&path).unwrap(), super::super::index::Part::All).unwrap();
        Paths::new(&path, Arc::new(index), dir)
    }

    fn wait(p: &Paths) {
        let since = Instant::now();
        while p.progress(For::Preview).is_some() {
            assert!(since.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(p.error(), None);
    }

    fn follow(p: &Handle, marks: &[Mark], from: f64, to: f64) {
        p.0.need(For::Preview, vec![Quest { marks: marks.to_vec(), from, to }]);
        wait(&p.0);
    }

    /// Milieu du carré à l'image `n`, en proportion : voir `walk` dans `tools/videos.py`.
    fn square(n: usize) -> (f32, f32) {
        let y = 68.0 + (20.0 * (n as f32 / 10.0).sin()).round();
        ((50.0 + 2.0 * n as f32) / 240.0, y / 136.0)
    }

    fn mark(n: usize) -> Mark {
        let (x, y) = square(n);
        Mark { at: n as f64 / 60.0, x, y }
    }

    fn gap(h: Held, n: usize) -> f32 {
        let (x, y) = square(n);
        (h.x - x).hypot((h.y - y) * 136.0 / 240.0)
    }

    #[test]
    fn a_point_is_followed_both_ways() {
        for name in ["suivi.mp4", "suivi-telephone.mp4"] {
            let p = open(name, None);
            let m = [mark(30)];
            // Avant tout calcul, on sait seulement où il a été posé.
            let h = p.0.at(&m, 30).unwrap();
            assert!(gap(h, 30) < 1e-5 && h.sure && h.seen == 1.0 && h.scale == 1.0, "{h:?}");
            assert!(!p.0.settled(&m, 40) && p.0.settled(&m, 30));
            follow(&p, &m, 0.0, 2.0);
            for n in 0..58 {
                let h = p.0.at(&m, n).unwrap();
                assert!(gap(h, n) < 0.01 && h.sure && (h.scale - 1.0).abs() < 0.06, "{name} image {n} : {h:?} {}", gap(h, n));
            }
            assert!((3..45).all(|n| p.0.at(&m, n).unwrap().seen == 1.0));
            // Changement de plan : l'objet n'y est plus, et le calque s'est effacé juste avant.
            for n in 60..90 {
                let h = p.0.at(&m, n).unwrap();
                assert!(h.seen == 0.0 && h.sure, "{name} image {n} : {h:?}");
            }
            assert!(p.0.at(&m, 58).unwrap().seen < 0.4);
        }
    }

    #[test]
    fn only_the_passage_in_use_is_computed() {
        let p = open("suivi.mp4", None);
        let m = [mark(30)];
        follow(&p, &m, 20.0 / 60.0, 40.0 / 60.0);
        assert!((20..=40).all(|n| p.0.settled(&m, n) && gap(p.0.at(&m, n).unwrap(), n) < 0.01));
        assert!(!p.0.settled(&m, 5) && !p.0.settled(&m, 50));
        // Le reste vient ensuite, sans refaire le début.
        follow(&p, &m, 0.0, 2.0);
        assert!((0..90).all(|n| p.0.settled(&m, n)));
    }

    #[test]
    fn a_correction_wins_without_a_jump() {
        let p = open("suivi.mp4", None);
        // Un premier point posé sur le décor, puis un second sur le carré.
        let wrong = Mark { at: 0.0, x: 0.8, y: 0.2 };
        let m = [wrong, mark(40)];
        follow(&p, &m, 0.0, 2.0);
        let at = |n| p.0.at(&m, n).unwrap();
        assert!((at(0).x - 0.8).abs() < 0.01, "{:?}", at(0));
        assert!((8..58).all(|n| gap(at(n), n) < 0.012), "{:?}", (0..58).map(|n| (gap(at(n), n) * 1000.0) as i32).collect::<Vec<_>>());
        // Deux points justes : rien ne bouge au passage de l'un à l'autre.
        let m = [mark(10), mark(50)];
        follow(&p, &m, 0.0, 2.0);
        for n in 0..58 {
            let h = p.0.at(&m, n).unwrap();
            assert!(gap(h, n) < 0.01 && h.sure && (h.scale - 1.0).abs() < 0.03, "{n} : {h:?}");
        }
    }

    #[test]
    fn a_thing_hidden_for_a_while_comes_back() {
        // Vu, caché sept images, revu : le calque s'efface puis revient, et passe d'un côté à l'autre.
        let dot = |i: usize| Dot { x: i as f32 / 100.0, y: 0.5, scale: 2.0, seen: true };
        let all = |gap: usize| (0..60).map(|i| Frame { dot: (!(30..30 + gap).contains(&i)).then(|| dot(i)), known: true, sure: true, post: i == 3 }).collect();
        let h = settle(all(7), 2.0, 6.0).0;
        assert!(h[10].seen == 1.0 && h[24].seen == 1.0 && h[28].seen < 0.5 && h[33].seen == 0.0 && h[45].seen == 1.0);
        assert!(h.iter().enumerate().all(|(i, h)| (h.x - i as f32 / 100.0).abs() < 1e-4 && (h.scale - 1.0).abs() < 1e-4));
        // Entrevu un instant pendant qu'il est caché : cela ne se voit pas.
        let mut glimpse: Vec<Frame> = all(20);
        (38..42).for_each(|i| glimpse[i].dot = Some(dot(i)));
        assert!(settle(glimpse, 2.0, 6.0).0[30..50].iter().all(|h| h.seen == 0.0));
        // Deux images manquées ne se voient pas.
        assert!(settle(all(2), 2.0, 6.0).0.iter().all(|h| h.seen == 1.0));
    }

    #[test]
    fn a_path_is_kept_for_next_time() {
        let dir = std::env::temp_dir().join(format!("md-point-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let m = [mark(30)];
        let p = open("suivi.mp4", Some(&dir));
        follow(&p, &m, 0.0, 2.0);
        let before: Vec<Held> = (0..90).map(|n| p.0.at(&m, n).unwrap()).collect();
        // Le fichier s'écrit juste après la dernière image.
        let written = |p: &Handle| {
            let since = Instant::now();
            while p.0.busy.load(Relaxed) && since.elapsed().as_secs() < 5 {
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        written(&p);
        drop(p);
        let p = open("suivi.mp4", Some(&dir));
        p.0.need(For::Preview, vec![Quest { marks: m.to_vec(), from: 0.0, to: 2.0 }]);
        assert_eq!(p.0.progress(For::Preview), None);
        assert_eq!((0..90).map(|n| p.0.at(&m, n).unwrap()).collect::<Vec<_>>(), before);
        // Un fichier abîmé se refait.
        let f = p.0.file.clone().unwrap();
        let mut b = fs::read(&f).unwrap();
        b.truncate(b.len() / 2);
        fs::write(&f, b).unwrap();
        let p = open("suivi.mp4", Some(&dir));
        assert!(!p.0.settled(&m, 10));
        follow(&p, &m, 0.0, 2.0);
        written(&p);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_dropped_request_stops() {
        let p = open("suivi.mp4", None);
        p.0.need(For::Preview, vec![Quest { marks: vec![mark(0)], from: 0.0, to: 2.0 }]);
        p.0.need(For::Preview, Vec::new());
        assert_eq!(p.0.progress(For::Preview), None);
        let since = Instant::now();
        while p.0.busy.load(Relaxed) {
            assert!(since.elapsed().as_secs() < 5);
            std::thread::sleep(Duration::from_millis(2));
        }
        // Et le point suivant n'attend pas.
        follow(&p, &[mark(30)], 0.0, 1.0);
        assert!(gap(p.0.at(&[mark(30)], 5).unwrap(), 5) < 0.01);
    }
}
