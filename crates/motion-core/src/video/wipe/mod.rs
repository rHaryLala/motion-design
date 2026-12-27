//! Effacer d'une vidéo une ombre ou un objet : la tache peinte est suivie sur tout le passage, puis la lumière est
//! rendue là où passait une ombre, et le décor remis là où était un objet. Tout se fait en tâche de fond, une fois.

mod align;
mod fill;
mod film;
mod lay;
mod shade;
mod store;
mod thing;
mod zone;

use super::book::For;
use super::index::{Index, Tint};
use super::light::key;
use super::{guarded, lock};
use crate::cut::Mask;
use crate::wipe::{Wipe, WipeKind};
use film::Film;
use lay::{Cure, Done, Spot};
use shade::Study;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use tiny_skia::Pixmap;
use zone::{Place, Zones};

/// Ce qu'on prépare en plus de chaque côté, en secondes : allonger un peu le clip ne refait pas tout, et le décor
/// s'y voit peut-être.
const MARGIN: f64 = 2.0;
/// Plus long passage, en secondes.
const LONG: f64 = 180.0;
/// Passage étudié d'un coup pour connaître une ombre, en secondes.
const STUDY: f64 = 7.0;
/// Images peintes d'un coup : celles qu'on regarde d'abord, puis les autres, à lire d'une traite si la tache est
/// petite. Et place que peuvent prendre celles où l'on prend le décor.
const BATCH: usize = 240;
const LOT: usize = 960;
const ROOM: usize = 900 << 20;
/// Réglages gardés sans être demandés, pour qu'annuler un trait ne refasse pas le calcul.
const SPARE: usize = 6;
/// Images gardées en petit d'un réglage à l'autre.
const FILM: usize = 420 << 20;

const QUIT: &str = "abandon";
/// Un passage occupe tous les cœurs, et beaucoup de mémoire : jamais deux à la fois.
static ONE: Mutex<()> = Mutex::new(());

type Span = (u32, u32);
/// Ce qu'un passage étudié apprend : l'ombre vers telle image, puis sa place et sa force sur les images nouvelles.
type Lit = ((usize, shade::Shade), Vec<(usize, Option<Place>, f32)>);

/// Ce qu'on efface d'une vidéo avec un même réglage.
pub struct Wiper {
    wipe: Wipe,
    path: PathBuf,
    index: Arc<Index>,
    tint: Tint,
    /// Dossier des résultats, et début de leur nom.
    dir: Option<PathBuf>,
    stem: String,
    films: Arc<Mutex<Option<Arc<Film>>>>,
    /// Première et dernière image demandées.
    want: Mutex<[Option<Span>; 2]>,
    /// Image par laquelle commencer.
    start: AtomicU32,
    done: RwLock<Option<Arc<Done>>>,
    /// Avancement, sur mille.
    part: AtomicU32,
    busy: AtomicBool,
    stop: AtomicBool,
    /// Pourquoi ce passage-là n'a pas pu être fait.
    error: Mutex<Option<(Span, String)>>,
}

/// Tous les réglages d'une vidéo. Quand elle disparaît, les calculs s'arrêtent.
pub struct Wipers {
    path: PathBuf,
    index: Arc<Index>,
    tint: Tint,
    dir: OnceLock<PathBuf>,
    films: Arc<Mutex<Option<Arc<Film>>>>,
    /// Le plus récemment demandé en dernier.
    all: Mutex<Vec<Arc<Wiper>>>,
}

impl Drop for Wipers {
    fn drop(&mut self) {
        lock(&self.all).iter().for_each(|w| w.stop.store(true, Relaxed));
    }
}

impl Wipers {
    pub fn new(path: &Path, index: Arc<Index>, tint: Tint) -> Wipers {
        Wipers { path: path.into(), index, tint, dir: OnceLock::new(), films: Arc::default(), all: Mutex::default() }
    }

    /// Où garder les résultats d'une fois sur l'autre.
    pub fn keep_in(&self, dir: &Path) {
        _ = self.dir.set(dir.into());
    }

    /// Celui de ce réglage.
    pub fn of(&self, wipe: &Wipe) -> Arc<Wiper> {
        let mut all = lock(&self.all);
        if let Some(w) = all.iter().find(|w| w.wipe == *wipe) {
            return w.clone();
        }
        let idle: Vec<_> = all.iter().filter(|w| w.idle()).cloned().collect();
        if idle.len() >= SPARE {
            idle[0].stop.store(true, Relaxed);
            all.retain(|w| !Arc::ptr_eq(w, &idle[0]));
        }
        let w = Arc::new(Wiper::new(self, wipe));
        all.push(w.clone());
        w
    }

    /// Prépare ces réglages, chacun de sa première à sa dernière image utile. Les autres ne sont plus demandés.
    pub fn need(&self, who: For, list: Vec<(Wipe, Span)>, start: Option<u32>) {
        let mine: Vec<_> = list.into_iter().map(|(w, span)| (self.of(&w), span)).collect();
        for w in lock(&self.all).iter() {
            if !mine.iter().any(|m| Arc::ptr_eq(&m.0, w)) {
                lock(&w.want)[who as usize] = None;
            }
        }
        mine.iter().for_each(|(w, span)| w.need(who, *span, start));
        if mine.is_empty() && lock(&self.all).iter().all(|w| w.idle()) {
            // Plus rien à effacer : la mémoire est rendue.
            *lock(&self.films) = None;
        }
    }

    /// Part déjà prête. Rien quand il n'y a plus rien à attendre.
    pub fn progress(&self, who: For) -> Option<f32> {
        let all = lock(&self.all);
        let parts: Vec<Option<f32>> = all.iter().filter(|w| lock(&w.want)[who as usize].is_some()).map(|w| w.progress(who)).collect();
        parts.iter().any(Option::is_some).then(|| parts.iter().map(|p| p.unwrap_or(1.0)).sum::<f32>() / parts.len() as f32)
    }

    pub fn error(&self) -> Option<String> {
        lock(&self.all).iter().filter(|w| !w.idle()).find_map(|w| w.error())
    }
}

impl Wiper {
    fn new(all: &Wipers, wipe: &Wipe) -> Wiper {
        let text = serde_json::to_string(wipe).unwrap_or_default();
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        let stem = format!("{:016x}-{hash:016x}-", key(&all.path));
        let dir = all.dir.get().cloned();
        // Ce qu'une fois précédente a laissé.
        let files = dir.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path());
        let ours = files.filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&stem) && n.ends_with(".efface")));
        let done = ours.filter_map(|p| Done::open(&p)).filter(|d| d.first + d.len <= all.index.len()).max_by_key(|d| d.len);
        Wiper {
            wipe: wipe.clone(),
            path: all.path.clone(),
            index: all.index.clone(),
            tint: all.tint,
            dir,
            stem,
            films: all.films.clone(),
            want: Mutex::default(),
            start: AtomicU32::new(0),
            done: RwLock::new(done.map(Arc::new)),
            part: AtomicU32::new(0),
            busy: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: Mutex::new(None),
        }
    }

    fn need(self: &Arc<Self>, who: For, span: Span, start: Option<u32>) {
        lock(&self.want)[who as usize] = Some(span);
        if let Some(n) = start {
            self.start.store(n, Relaxed);
        }
        if self.aim().is_some() && !self.busy.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || me.work());
        }
    }

    /// Vrai si personne ne le demande.
    fn idle(&self) -> bool {
        lock(&self.want).iter().all(Option::is_none)
    }

    fn done(&self) -> Option<Arc<Done>> {
        self.done.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn covers(&self, (a, b): Span) -> bool {
        self.done().is_some_and(|d| d.holds(a as usize) && d.holds(b as usize))
    }

    /// Images à préparer, s'il en manque.
    fn aim(&self) -> Option<Span> {
        let want = *lock(&self.want);
        let span = want.into_iter().flatten().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        let failed = lock(&self.error).as_ref().is_some_and(|e| e.0 == span);
        (!self.stop.load(Relaxed) && !failed && !self.covers(span)).then_some(span)
    }

    pub fn error(&self) -> Option<String> {
        lock(&self.error).as_ref().map(|e| e.1.clone())
    }

    fn progress(&self, who: For) -> Option<f32> {
        let span = lock(&self.want)[who as usize]?;
        let wait = self.busy.load(Relaxed) || !self.covers(span) && self.error().is_none();
        wait.then(|| self.part.load(Relaxed) as f32 / 1000.0)
    }

    /// Vrai si l'aperçu n'a plus rien à attendre pour cette image.
    pub fn settled(&self, n: usize) -> bool {
        self.error().is_some() || self.done().is_some_and(|d| d.ready(n))
    }

    /// Efface ce qui est déjà prêt sur l'image de rang `n`. Faux si tout ne l'est pas.
    pub fn lay(&self, pm: &mut Pixmap, n: usize) -> bool {
        let Some(d) = self.done().filter(|d| d.holds(n)) else { return self.wipe.is_idle() };
        let all = d.ready(n);
        d.lay(pm, n);
        all
    }

    /// Ce que couvrent les taches sur l'image de rang `n`, une fois suivies : effacé, puis protégé.
    pub fn veil(&self, n: usize) -> Option<[Mask; 2]> {
        self.done()?.veil(n)
    }

    fn work(&self) {
        loop {
            while let Some(span) = self.aim() {
                let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
                self.part.store(0, Relaxed);
                let end = guarded(|| self.pass(span));
                drop(one);
                let left = self.stop.load(Relaxed) || self.idle();
                if let Err(e) = end
                    && !left
                {
                    *lock(&self.error) = Some((span, format!("Impossible d'effacer : {e}")));
                }
            }
            self.busy.store(false, Relaxed);
            // Une demande a pu arriver pendant la fin du calcul.
            if self.aim().is_none() || self.busy.swap(true, Relaxed) {
                return;
            }
        }
    }

    /// Vrai tant qu'il faut continuer.
    fn go(&self) -> bool {
        !self.stop.load(Relaxed) && !self.idle()
    }

    fn reach(&self, part: f32) {
        self.part.store((part * 1000.0) as u32, Relaxed);
    }

    /// Un pas de plus vers `to`, dont on ne sait pas combien il en faut.
    fn creep(&self, to: f32) -> bool {
        let p = self.part.load(Relaxed) as f32 / 1000.0;
        self.reach(p + (to - p) * 0.05);
        self.go()
    }

    /// Les petites images du passage, gardées pour le trait suivant.
    fn film(&self, r: Range<usize>) -> Result<Arc<Film>, String> {
        if let Some(f) = lock(&self.films).as_ref().filter(|f| f.first == r.start && f.len() == r.len()) {
            return Ok(f.clone());
        }
        let (mut n, all) = (0, r.len() as f32);
        let step = || {
            n += 1;
            self.reach(0.2 * n as f32 / all);
            self.go()
        };
        let f = Arc::new(Film::shoot(&self.path, &self.index, self.tint, r, step)?);
        *lock(&self.films) = Some(f.clone()).filter(|f| f.weight() < FILM);
        Ok(f)
    }

    fn pass(&self, (a, b): Span) -> Result<(), String> {
        let total = self.index.len();
        let days = self.wipe.touches.iter().filter_map(|t| t.when).map(|w| self.index.at(w.at));
        let (a, b) = days.fold((a as usize, b as usize), |(a, b), d| (a.min(d), b.max(d)));
        let time = |n: usize| self.index.pts(n.min(total - 1));
        if time(b) - time(a) > LONG {
            return Err("ce passage dépasse trois minutes. Coupe le clip, puis recommence sur chaque morceau.".into());
        }
        let r = self.index.at((time(a) - MARGIN).max(0.0))..(self.index.at(time(b) + MARGIN) + 1).min(total);
        let film = self.film(r.clone())?;
        let film = &*film;
        let at = |t: f64| self.index.at(t).clamp(r.start, r.end - 1) - r.start;
        let steps = AtomicUsize::new(0);
        let step = || {
            let n = steps.fetch_add(1, Relaxed) as f32 / film.len() as f32;
            self.reach(0.2 + 0.25 * (1.0 - (-n * 1.5).exp()));
            self.go()
        };
        let mut zones = Zones::follow(film, &self.wipe.touches, (self.wipe.still, self.wipe.kind != WipeKind::Thing), at, &step)?;
        zones.share();
        zones.0.truncate(lay::MOST);
        let mut spots = Vec::new();
        for k in 0..zones.0.len() {
            let (cure, mut places) = self.judge(film, &zones, k)?;
            let t = &mut zones.0[k];
            if !matches!(cure, Cure::Light(..)) {
                t.widen(&mut places);
                t.stands.iter_mut().zip(&places).for_each(|(s, p)| if let (Some(s), Some(p)) = (s, p) { s.at = *p; });
                let spare = matches!(cure, Cure::Fill).then(|| thing::spare(film, &zones, &zones.0[k])).flatten();
                if let Some(spare) = spare {
                    zones.0[k].blob.trim(|u, v| spare(u, v) > 0.5);
                }
            }
            spots.push(Spot::new(&zones.0[k], cure, places));
        }
        let path = self.dir.as_ref().map(|d| d.join(format!("{}{}-{}.efface", self.stem, r.start, r.end)));
        let done = Arc::new(Done::new(path.as_deref(), r.start, r.len(), (film.w, film.h, film.unit), spots));
        *self.done.write().unwrap_or_else(|e| e.into_inner()) = Some(done.clone());
        let fills: Vec<usize> = (0..zones.0.len()).filter(|k| matches!(done.spots[*k].cure, Cure::Fill)).collect();
        for (n, k) in fills.iter().enumerate() {
            let part = |x: f32| 0.6 + 0.4 * (n as f32 + x) / fills.len() as f32;
            self.fill(film, &zones, *k, &done, &part)?;
        }
        done.store.finish();
        Ok(())
    }

    /// Ombre ou objet ? Et sa place sur chaque image, affinée.
    fn judge(&self, film: &Film, zones: &Zones, k: usize) -> Result<(Cure, Vec<Option<Place>>), String> {
        let t = &zones.0[k];
        let rough: Vec<Option<Place>> = t.stands.iter().map(|s| s.map(|s| s.at)).collect();
        let (kind, keep) = (self.wipe.kind, t.blob.keep);
        if self.wipe.still && (keep || kind != WipeKind::Shade) {
            return Ok((if keep { Cure::Keep } else { Cure::Fill }, rough));
        }
        // Jusqu'au verdict, puis un passage après l'autre.
        let goal = AtomicU32::new(600);
        let step = || self.creep(goal.load(Relaxed) as f32 / 1000.0);
        let thing = |span: Range<usize>| thing::refine(film, t, span, &step).ok_or(QUIT);
        // Serrée de près, elle est déjà placée au plus juste.
        let object = || if t.cored() { Ok(rough.clone()) } else { thing(0..film.len()) };
        if keep {
            return Ok((Cure::Keep, object()?));
        }
        let seen = |i: &usize| t.stands[*i].is_some();
        let (Some(a), Some(b), true) = ((0..film.len()).find(seen), (0..film.len()).rfind(seen), kind != WipeKind::Thing) else { return Ok((Cure::Fill, object()?)) };
        // Une petite ombre qui glisse sur le sol : le vrai sol se voit ailleurs, et rien ne vaut le vrai sol.
        if kind == WipeKind::Auto && t.blob.across() < film.w as f32 * 0.1 && t.slides(film, fill::REACH) > 0.85 {
            return Ok((Cure::Fill, object()?));
        }
        let all = a..b + 1;
        let wide = ((STUDY / self.index.usual) as usize).clamp(60, 420).min(all.len());
        let from = t.blob.at.saturating_sub(wide / 2).clamp(all.start, all.end - wide);
        let Some(mut first) = Study::new(film, zones, t, from..from + wide, &step) else { return Ok((Cure::Fill, object()?)) };
        if !first.run() {
            return Err(QUIT.into());
        }
        if kind == WipeKind::Auto {
            let (dark, other) = first.trial(&thing(from..from + wide)?);
            // Une ombre laisse voir le décor, et l'explique au moins aussi bien qu'un objet opaque.
            if other < dark * 0.8 || first.glass() < 0.22 {
                return Ok((Cure::Fill, object()?));
            }
        }
        // De proche en proche vers la fin, et vers le début en même temps.
        let left = ((all.len() - wide) * 10).div_ceil(wide * 7) as f32 + 1.0;
        let made = AtomicUsize::new(1);
        let side = |right: bool| -> Result<Vec<Lit>, String> {
            let (mut out, mut last): (Vec<Lit>, Option<Study>) = (Vec::new(), None);
            loop {
                let s = last.as_ref().unwrap_or(&first);
                let (old, hop) = (s.span.clone(), wide * 7 / 10);
                let from = if right { (old.start + hop).min(all.end - wide) } else { old.start.saturating_sub(hop).max(all.start) };
                let Some(mut n) = Some(from).filter(|f| *f != old.start).and_then(|f| s.next(f..f + wide)) else { return Ok(out) };
                goal.store(600 + (380.0 * (made.fetch_add(1, Relaxed) as f32 / left).min(1.0)) as u32, Relaxed);
                if !n.run_on() {
                    return Err(QUIT.into());
                }
                let new: Vec<_> = (from..from + wide).filter(|i| !old.contains(i)).map(|i| (i, n.places[i], n.forces[i])).collect();
                out.push(((from + wide / 2, n.shade.clone()), new));
                last = Some(n);
            }
        };
        let (right, left) = std::thread::scope(|s| {
            let job = s.spawn(|| side(false));
            (side(true), job.join().unwrap_or_else(|_| Err("une image est illisible".into())))
        });
        let (mut places, mut forces) = (first.places.clone(), first.forces.clone());
        let mut maps = vec![(from + wide / 2, first.shade.clone())];
        for (map, new) in right?.into_iter().chain(left?) {
            maps.push(map);
            new.into_iter().for_each(|(i, p, f)| (places[i], forces[i]) = (p, f));
        }
        maps.sort_by_key(|m| m.0);
        Ok((Cure::Light(maps, shade::calm(&forces)), places))
    }

    /// Peint tous les morceaux d'une tache, en commençant par l'image qu'on regarde.
    fn fill(&self, film: &Film, zones: &Zones, k: usize, done: &Done, part: &(dyn Fn(f32) -> f32 + Sync)) -> Result<(), String> {
        let track = &zones.0[k];
        let seen: Vec<usize> = (0..film.len()).filter(|i| track.stands[*i].is_some()).collect();
        (0..film.len()).filter(|i| track.stands[*i].is_none()).for_each(|i| done.put(k, i, None));
        let start = (self.start.load(Relaxed) as usize).saturating_sub(film.first).min(film.len() - 1);
        // Ce qu'on invente pour un paquet d'images sert aux suivants : le décor ne change pas en route.
        let (bw, bh) = track.blob.size;
        let lot = (ROOM / 4 / ((bw * bh * film.unit * film.unit) as usize * 3).max(1)).clamp(BATCH, LOT);
        let near = seen.partition_point(|i| *i < start).saturating_sub(BATCH / 2);
        let (low, high) = seen.split_at(near);
        let (now, high) = high.split_at(BATCH.min(high.len()));
        let mut todo: Vec<Vec<usize>> = low.rchunks(lot).chain([now]).chain(high.chunks(lot)).filter(|c| !c.is_empty()).map(<[usize]>::to_vec).collect();
        todo.sort_by_key(|c| std::cmp::Reverse(if c[0] <= start && start <= c[c.len() - 1] { 0 } else { c[0].abs_diff(start).min(c[c.len() - 1].abs_diff(start)) + 1 }));
        let (mut made, mut count) = (Vec::new(), 0);
        while let Some(mut c) = todo.pop() {
            let want: BTreeSet<usize> = c.iter().copied().collect();
            let mut job = fill::Job::plan(film, zones, track, &want, std::mem::take(&mut made));
            let need = job.needs();
            let room: usize = need.values().map(|b| (b[2] - b[0]) as usize * (b[3] - b[1]) as usize * 3).sum();
            if room > ROOM && c.len() > 20 {
                // Trop d'un coup pour la mémoire : la moitié la plus éloignée attendra.
                made = job.made_before();
                let half = c.split_off(c.len() / 2);
                let (near, far) = if start < half[0] { (c, half) } else { (half, c) };
                todo.push(far);
                todo.push(near);
                continue;
            }
            let base = count as f32 / seen.len() as f32;
            let share = c.len() as f32 / seen.len() as f32;
            let reads = AtomicUsize::new(0);
            let step = || {
                let n = reads.fetch_add(1, Relaxed) as f32 / (c.len() + 2 * fill::REACH) as f32;
                self.reach(part(base + share * 0.4 * n.min(1.0)));
                self.go()
            };
            let got = fill::read(&self.path, &self.index, self.tint, film.first, &need, step)?;
            job.stock(got);
            c.sort_by_key(|i| i.abs_diff(start));
            let painted = AtomicUsize::new(0);
            fill::paint_all(&job, &c, |i, p| {
                done.put(k, i, p.as_ref());
                let n = painted.fetch_add(1, Relaxed) as f32 / c.len() as f32;
                self.reach(part(base + share * (0.4 + 0.6 * n)));
                self.go()
            });
            if !self.go() {
                return Err(QUIT.into());
            }
            count += c.len();
            made = job.made();
        }
        Ok(())
    }
}
