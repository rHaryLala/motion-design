//! Rendu de l'aperçu en arrière-plan. L'interface ne calcule jamais d'image elle-même :
//! elle dit où en est la tête de lecture, et reprend la meilleure image disponible.

use motion_core::Within;
use eframe::egui::{self, ColorImage};
use motion_core::{Layer, Project};
use motion_core::want::{Want, wanted};
use motion_core::render::{Options, Quality, render};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// L'aperçu ne dépasse jamais ce rythme : c'est assez fluide pour juger, et deux fois moins lourd.
pub const MAX_FPS: u32 = 30;
/// Mémoire réservée aux images déjà calculées.
const BUDGET: usize = 360 << 20;
/// Images préparées en avance pendant la lecture.
const AHEAD: u32 = 90;

pub fn preview_fps(p: &Project) -> u32 {
    p.fps.within(1, MAX_FPS)
}

#[derive(Clone, Debug, PartialEq)]
enum Task {
    Frame { rev: u64, frame: u32, full: bool },
    Thumb(usize),
}

struct ThumbJob {
    key: String,
    project: Arc<Project>,
    t: f64,
    width: u32,
}

struct Shown {
    rev: u64,
    frame: u32,
    full: bool,
    img: Arc<ColorImage>,
    /// Ce qu'il attendait encore pour être juste.
    want: Vec<Want>,
}

#[derive(Default)]
struct State {
    project: Option<Arc<Project>>,
    /// Change à chaque modification du projet ou de la taille d'aperçu.
    rev: u64,
    frame: u32,
    playing: bool,
    /// Vrai quand rien ne bouge : on peut prendre le temps d'une image fine.
    calm: bool,
    fast: u32,
    fine: u32,
    /// Images à préparer d'avance à l'arrêt.
    fill: Range<u32>,
    cache: HashMap<u32, Arc<ColorImage>>,
    /// Images dessinées avant que la copie légère d'une vidéo soit prête : elles sont à refaire.
    rough: HashMap<u32, Vec<Want>>,
    busy: HashSet<(u64, u32, bool)>,
    last: Option<Shown>,
    thumbs: VecDeque<ThumbJob>,
    /// Vignettes à refaire pour la même raison.
    later: Vec<(ThumbJob, Vec<Want>)>,
    done: Vec<(String, ColorImage)>,
    paused: bool,
    /// Bras qui peuvent préparer d'avance à l'arrêt : le reste de l'ordinateur en a besoin aussi.
    spare: usize,
    quit: bool,
}

impl State {
    fn count(&self) -> u32 {
        self.project.as_ref().map_or(0, |p| p.frame_count(preview_fps(p)))
    }

    fn missing(&self, f: u32) -> bool {
        !self.cache.contains_key(&f) && !self.busy.contains(&(self.rev, f, false))
    }

    /// Prochain travail, du plus urgent au moins urgent.
    fn pick(&self) -> Option<Task> {
        if self.project.is_some() {
            let (rev, frame) = (self.rev, self.frame);
            if !self.playing {
                if self.missing(frame) {
                    return Some(Task::Frame { rev, frame, full: false });
                }
                let have = self.last.as_ref().is_some_and(|l| l.full && l.rev == rev && l.frame == frame);
                if self.calm && self.fine > self.fast && !have && !self.busy.contains(&(rev, frame, true)) {
                    return Some(Task::Frame { rev, frame, full: true });
                }
            }
            if self.playing {
                // L'image courante arriverait trop tard : on travaille sur les suivantes.
                let n = self.count().max(1);
                let next = (1..=AHEAD.min(n)).map(|k| (frame + k) % n).find(|f| self.missing(*f));
                if let Some(frame) = next {
                    return Some(Task::Frame { rev, frame, full: false });
                }
            }
        }
        if !self.thumbs.is_empty() {
            return Some(Task::Thumb(0));
        }
        if self.calm && !self.playing && !self.paused && self.project.is_some() && self.busy.len() < self.spare {
            return self.ahead().map(|frame| Task::Frame { rev: self.rev, frame, full: false });
        }
        None
    }

    /// Image à préparer d'avance à l'arrêt : d'abord ce qui suit la tête de lecture, aussi loin que la réserve le permet,
    /// puis ce qui précède, s'il reste de la place. Rien de ce qu'on range ne doit chasser une image demandée juste après,
    /// sinon le travail ne finirait jamais.
    fn ahead(&self) -> Option<u32> {
        let size = self.cache.values().map(|i| i.width() * i.height() * 4).max()?.max(1);
        // Les images en cours prendront aussi leur place.
        let room = (BUDGET / size).saturating_sub(1) as u32;
        let end = self.fill.end.min(self.frame.saturating_add(room));
        let next = (self.frame.max(self.fill.start)..end).find(|f| self.missing(*f));
        next.or_else(|| {
            let full = self.used() + (self.busy.len() + 1) * size > BUDGET;
            self.fill.clone().filter(|_| !full).find(|f| self.missing(*f))
        })
    }

    fn used(&self) -> usize {
        self.cache.values().map(|i| i.width() * i.height() * 4).sum()
    }

    fn store(&mut self, frame: u32, img: Arc<ColorImage>) {
        self.cache.insert(frame, img);
        let n = self.count().max(1);
        while self.used() > BUDGET {
            // On oublie l'image dont la lecture aura besoin le plus tard.
            let far = self.cache.keys().copied().max_by_key(|f| (f + n - self.frame % n) % n);
            match far {
                Some(f) => self.cache.remove(&f),
                None => break,
            };
        }
    }

    fn finish(&mut self, rev: u64, frame: u32, full: bool, img: Arc<ColorImage>, want: Vec<Want>) {
        self.busy.remove(&(rev, frame, full));
        if rev == self.rev && !full {
            self.rough.remove(&frame);
            if !want.is_empty() {
                self.rough.insert(frame, want.clone());
            }
            self.store(frame, img.clone());
        }
        let newer = self.last.as_ref().is_none_or(|l| rev > l.rev || (rev == l.rev && frame == self.frame));
        if newer && (!self.playing || full) {
            self.last = Some(Shown { rev, frame, full, img, want });
        }
    }

    /// Remet à faire les images dont les vidéos sont maintenant prêtes.
    fn refine(&mut self) {
        let ready = |w: &[Want]| w.iter().all(Want::ready);
        let cache = &mut self.cache;
        self.rough.retain(|f, w| {
            let done = ready(w);
            if done {
                cache.remove(f);
            }
            !done && cache.contains_key(f)
        });
        // Elle reste affichée, le temps d'en refaire une meilleure.
        if let Some(l) = self.last.as_mut().filter(|l| !l.want.is_empty() && ready(&l.want)) {
            (l.full, l.want) = (false, Vec::new());
        }
        for (j, _) in self.later.extract_if(.., |(_, w)| ready(w)) {
            self.thumbs.push_back(j);
        }
    }

    fn set_project(&mut self, p: &Project) {
        if let Some(old) = &self.project {
            if old.same_picture(p) {
                return;
            }
            let keep = unchanged(old, p);
            let words = motion_core::captions::changes(old, p);
            let fps = preview_fps(p) as f64;
            // Une image de marge : un sous-titre peut commencer juste avant elle.
            let near = |r: &Range<f64>, t: f64| t >= r.start - 1.0 / fps && t <= r.end + 1.0 / fps;
            self.cache.retain(|f, _| {
                let t = *f as f64 / fps;
                keep.iter().any(|r| r.contains(&t)) && !words.iter().any(|r| near(r, t))
            });
        }
        self.project = Some(Arc::new(p.clone()));
        self.rev += 1;
    }

    /// Meilleure image à montrer maintenant.
    fn best(&self) -> Option<Arc<ColorImage>> {
        if let Some(l) = &self.last
            && l.full
            && l.rev == self.rev
            && l.frame == self.frame
        {
            return Some(l.img.clone());
        }
        if let Some(i) = self.cache.get(&self.frame) {
            return Some(i.clone());
        }
        if self.playing {
            let back = (0..self.frame).rev().take(20).find_map(|f| self.cache.get(&f));
            if let Some(i) = back {
                return Some(i.clone());
            }
        }
        self.last.as_ref().map(|l| l.img.clone())
    }
}

/// Périodes dont les images restent valables après une modification.
fn unchanged(a: &Project, b: &Project) -> Vec<Range<f64>> {
    let same = (a.width, a.height, a.fps, a.grain, a.scenes.len())
        == (b.width, b.height, b.fps, b.grain, b.scenes.len())
        && b.videos.iter().all(|(id, v)| a.videos.get(id).is_none_or(|w| w == v))
        && a.scenes.iter().zip(&b.scenes).all(|(x, y)| x.duration == y.duration);
    if !same {
        return Vec::new();
    }
    let eq = |i: usize| a.scenes.get(i) == b.scenes.get(i);
    let mut same: Vec<Range<f64>> = (0..b.scenes.len())
        // La transition montre aussi la scène suivante.
        .filter(|i| eq(*i) && eq(i + 1))
        .map(|i| b.scene_start(i)..b.scene_start(i) + b.scenes[i].duration)
        .collect();
    // Là où passe un calque de tout le film qui a changé, l'image n'est plus la même.
    for (from, to) in retouched(a, b) {
        same = same.into_iter().flat_map(|r| [r.start..r.end.min(from), r.start.max(to)..r.end]).filter(|r| r.end > r.start).collect();
    }
    same
}

/// Passages des calques de tout le film qui ne sont pas les mêmes d'un projet à l'autre.
fn retouched(a: &Project, b: &Project) -> Vec<(f64, f64)> {
    let layers = |p: &Project| p.whole.as_ref().map_or(Vec::new(), |s| s.layers.clone());
    let (x, y) = (layers(a), layers(b));
    let kept = |of: &[Layer], other: &[Layer]| of.iter().filter(|l| other.contains(l)).map(|l| l.id).collect::<Vec<_>>();
    // Un autre ordre change tout ce qui se recouvre.
    let mixed = kept(&x, &y) != kept(&y, &x);
    let out = |of: &[Layer], other: &[Layer]| {
        let new = of.iter().filter(|l| mixed || !other.contains(l));
        // Une image de marge de chaque côté.
        new.map(|l| (l.start - 0.1, l.end + 0.1)).collect::<Vec<_>>()
    };
    [out(&x, &y), out(&y, &x)].concat()
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

pub struct Engine {
    shared: Arc<Shared>,
}

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.state.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(ctx: &egui::Context) -> Engine {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get());
        let state = Mutex::new(State { spare: (n / 3).clamp(1, 4), ..Default::default() });
        let shared = Arc::new(Shared { state, wake: Condvar::new() });
        for _ in 0..n.saturating_sub(1).clamp(1, 10) {
            let (s, ctx) = (shared.clone(), ctx.clone());
            std::thread::spawn(move || work(&s, &ctx));
        }
        Engine { shared }
    }

    /// À appeler à chaque image de l'interface.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&self, p: &Project, t: f64, playing: bool, calm: bool, width: u32, fill: Range<f64>) {
        let mut s = lock(&self.shared);
        s.set_project(p);
        s.refine();
        let fps = preview_fps(p) as f64;
        let long = p.width.max(p.height) as f32 / p.width as f32;
        let fast = width.min((960.0 / long) as u32).max(16);
        let fine = width.min((2200.0 / long) as u32).max(fast);
        if fast != s.fast {
            s.cache.clear();
            s.rev += 1;
        }
        let n = s.count();
        (s.fast, s.fine, s.playing, s.calm) = (fast, fine, playing, calm);
        s.frame = ((t * fps + 1e-6).floor() as u32).min(n.saturating_sub(1));
        s.fill = (fill.start * fps) as u32..((fill.end * fps) as u32).min(n);
        drop(s);
        self.shared.wake.notify_all();
    }

    pub fn image(&self) -> Option<Arc<ColorImage>> {
        lock(&self.shared).best()
    }

    /// Images prêtes, pour dessiner la partie déjà fluide de la timeline.
    pub fn ready(&self, frames: Range<u32>) -> Vec<bool> {
        let s = lock(&self.shared);
        frames.map(|f| s.cache.contains_key(&f)).collect()
    }

    pub fn close(&self) {
        let mut s = lock(&self.shared);
        s.project = None;
        s.rev += 1;
        s.cache.clear();
        s.rough.clear();
        s.later.clear();
        s.last = None;
    }

    /// Pendant un export, on laisse le processeur tranquille.
    pub fn pause(&self, on: bool) {
        lock(&self.shared).paused = on;
    }

    pub fn thumb(&self, key: String, project: Arc<Project>, t: f64, width: u32) {
        let mut s = lock(&self.shared);
        s.thumbs.retain(|j| j.key != key);
        s.later.retain(|(j, _)| j.key != key);
        s.thumbs.push_back(ThumbJob { key, project, t, width });
        drop(s);
        self.shared.wake.notify_one();
    }

    pub fn thumbs_done(&self) -> Vec<(String, ColorImage)> {
        std::mem::take(&mut lock(&self.shared).done)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        lock(&self.shared).quit = true;
        self.shared.wake.notify_all();
    }
}

fn draw(p: &Project, t: f64, width: u32, quality: Quality) -> (ColorImage, Vec<Want>) {
    let o = Options { quality, ..Options::fit(p, width) };
    _ = wanted();
    // Une erreur de dessin ne doit pas faire tomber l'application et le travail en cours.
    let pm = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(p, t, &o)));
    let img = match pm {
        Ok(pm) => ColorImage::from_rgba_premultiplied(
            [pm.width() as usize, pm.height() as usize],
            pm.data(),
        ),
        Err(_) => ColorImage::filled([o.width as usize, o.height as usize], egui::Color32::from_rgb(90, 20, 30)),
    };
    (img, wanted())
}

fn work(shared: &Shared, ctx: &egui::Context) {
    let mut s = lock(shared);
    loop {
        if s.quit {
            return;
        }
        match s.pick() {
            None => s = shared.wake.wait(s).unwrap_or_else(|e| e.into_inner()),
            Some(Task::Frame { rev, frame, full }) => {
                s.busy.insert((rev, frame, full));
                let p = s.project.clone().unwrap();
                let width = if full { s.fine } else { s.fast };
                drop(s);
                let t = frame as f64 / preview_fps(&p) as f64;
                let q = if full { Quality::Full } else { Quality::Draft };
                let (img, want) = draw(&p, t, width, q);
                s = lock(shared);
                s.finish(rev, frame, full, Arc::new(img), want);
                ctx.request_repaint();
            }
            Some(Task::Thumb(i)) => {
                let j = s.thumbs.remove(i).unwrap();
                drop(s);
                let (img, want) = draw(&j.project, j.t, j.width, Quality::Draft);
                s = lock(shared);
                s.done.push((j.key.clone(), img));
                if !want.is_empty() {
                    s.later.push((j, want));
                }
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::{Aspect, templates};

    fn state() -> State {
        let mut s = State { fast: 100, fine: 400, calm: true, spare: 2, ..Default::default() };
        let reel = templates::ALL.iter().find(|t| t.name == "Reel affiches").unwrap();
        s.set_project(&(reel.build)(Aspect::Tall));
        s
    }

    fn img() -> Arc<ColorImage> {
        Arc::new(ColorImage::filled([1, 1], egui::Color32::RED))
    }

    #[test]
    fn the_visible_frame_comes_first_then_its_fine_version() {
        let mut s = state();
        s.frame = 7;
        s.thumbs.push_back(ThumbJob { key: "x".into(), project: s.project.clone().unwrap(), t: 0.0, width: 9 });
        let rev = s.rev;
        assert_eq!(s.pick(), Some(Task::Frame { rev, frame: 7, full: false }));
        s.finish(rev, 7, false, img(), Vec::new());
        assert_eq!(s.pick(), Some(Task::Frame { rev, frame: 7, full: true }));
        s.finish(rev, 7, true, img(), Vec::new());
        assert_eq!(s.pick(), Some(Task::Thumb(0)));
    }

    #[test]
    fn correcting_a_caption_redraws_only_the_time_it_is_shown() {
        let mut p = motion_core::Project::blank(Aspect::Wide);
        p.scenes[0].duration = 12.0;
        let mut s = State::default();
        let mut ids = Vec::new();
        for (t, text) in [(1.0, "Un"), (6.0, "Deux")] {
            let id = p.add_caption(t).unwrap();
            assert!(p.write_caption(id, 0, text));
            ids.push(id);
        }
        s.set_project(&p);
        let all = p.subtitles();
        let on = |t: f64| (t * preview_fps(&p) as f64).round() as u32;
        let first = on((all[0].start + all[0].end) / 2.0);
        let second = on((all[1].start + all[1].end) / 2.0);
        let frames = [0, first, second, on(11.9)];
        let kept = |s: &mut State, p: &Project| {
            frames.iter().for_each(|f| _ = s.cache.insert(*f, img()));
            s.set_project(p);
            frames.map(|f| s.cache.contains_key(&f))
        };
        let mut q = p.clone();
        q.write_caption(ids[1], 0, "Trois");
        assert_eq!(kept(&mut s, &q), [true, true, false, true]);
        q.captions.as_mut().unwrap().look.size *= 2.0;
        assert_eq!(kept(&mut s, &q), [true, false, false, true]);
        q.captions.as_mut().unwrap().shown = false;
        assert_eq!(kept(&mut s, &q), [true, false, false, true]);
        assert_eq!(kept(&mut s, &p), [true, false, false, true]);
    }

    #[test]
    fn playback_prepares_the_next_frames_and_loops() {
        let mut s = state();
        s.playing = true;
        let n = s.count();
        s.frame = n - 2;
        let rev = s.rev;
        assert_eq!(s.pick(), Some(Task::Frame { rev, frame: n - 1, full: false }));
        s.busy.insert((rev, n - 1, false));
        assert_eq!(s.pick(), Some(Task::Frame { rev, frame: 0, full: false }));
    }

    #[test]
    fn a_long_film_left_alone_ends_up_resting() {
        let mut p = motion_core::Project::blank(Aspect::Wide);
        p.scenes[0].duration = 120.0;
        let mut s = State { fast: 960, fine: 960, calm: true, spare: 2, ..Default::default() };
        s.set_project(&p);
        (s.fill, s.frame) = (0..s.count(), 900);
        let big = Arc::new(ColorImage::filled([960, 540], egui::Color32::RED));
        let work = |s: &mut State| {
            let mut n = 0;
            while let Some(t) = s.pick() {
                let Task::Frame { rev, frame, full } = t else { panic!() };
                s.finish(rev, frame, full, big.clone(), Vec::new());
                n += 1;
                assert!(n < 2000, "la réserve se remplit et se vide sans fin");
            }
            assert!(s.used() <= BUDGET);
            n
        };
        assert!(work(&mut s) > 60);
        // Ce qui vient après la tête de lecture est prêt, et bouger d'un rien ne refait pas tout.
        assert!((900..960).all(|f| s.cache.contains_key(&f)));
        s.frame = 905;
        assert!(work(&mut s) <= 10);
        s.frame = 3590;
        assert!(work(&mut s) > 0);
    }

    #[test]
    fn an_edit_only_forgets_the_scenes_it_touches() {
        let mut s = state();
        for f in 0..s.count() {
            s.cache.insert(f, img());
        }
        let total = s.cache.len();
        let mut p = (**s.project.as_ref().unwrap()).clone();
        p.scenes[2].layers[0].opacity.v = 0.5;
        s.set_project(&p);
        let fps = preview_fps(&p) as f64;
        let gone = |i: usize| !s.cache.contains_key(&((p.scene_start(i) * fps) as u32 + 3));
        assert!(!gone(0) && gone(1) && gone(2) && !gone(3) && !gone(4));
        assert!(s.cache.len() < total);
        // Une durée différente décale tout ce qui suit.
        p.scenes[0].duration += 1.0;
        s.set_project(&p);
        assert!(s.cache.is_empty());
    }

    #[test]
    fn a_late_frame_of_an_old_version_never_replaces_a_newer_one() {
        let mut s = state();
        let old = s.rev;
        let mut p = (**s.project.as_ref().unwrap()).clone();
        p.grain = 0.9;
        s.set_project(&p);
        let new = img();
        s.finish(s.rev, 0, false, new.clone(), Vec::new());
        s.finish(old, 0, false, img(), Vec::new());
        assert!(Arc::ptr_eq(&s.best().unwrap(), &new));
    }

    #[test]
    fn the_fine_picture_is_redone_once_the_cut_is_ready() {
        use motion_core::{Asset, tiny_skia::Pixmap};
        let a = Arc::new(Asset::plain(Pixmap::new(8, 8).unwrap()));
        let img = Arc::new(ColorImage::filled([4, 4], egui::Color32::RED));
        let mut s = state();
        s.store(0, img.clone());
        s.finish(s.rev, 0, true, img, vec![Want::Mask(a.clone())]);
        s.refine();
        assert!(s.pick() != Some(Task::Frame { rev: s.rev, frame: 0, full: true }));
        a.find_mask();
        s.refine();
        assert_eq!(s.pick(), Some(Task::Frame { rev: s.rev, frame: 0, full: true }));
    }

    #[test]
    fn provisional_pictures_are_redone_once_the_video_is_ready() {
        use motion_core::{ImageProps, Kind, Layer, Take, Video, vec2};
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/images-b.mp4");
        let v = Arc::new(Video::open(file.as_ref()).unwrap());
        let mut p = Project::blank(Aspect::Wide);
        let asset = p.keep_video(v.clone());
        let size = vec2(1920.0, 1152.0);
        let look = Default::default();
        let kind = Kind::Image(ImageProps { look, video: Some(Take::default()), ..ImageProps::new(asset, size) });
        let mut l = Layer::new(p.new_id(), "video", kind, 0.0, 2.0);
        l.pos = vec2(960.0, 540.0).into();
        p.scenes[0].layers.push(l);

        let e = Engine::new(&egui::Context::default());
        let (t, width) = (1.5, 160);
        let frame = (t * preview_fps(&p) as f64).round() as u32;
        let dir = std::env::temp_dir().join(format!("motion-apercus-{}", std::process::id()));
        v.prepare(&dir);
        let since = std::time::Instant::now();
        let last = loop {
            if since.elapsed().as_secs() >= 5 {
                let s = lock(&e.shared);
                panic!(
                    "l'image provisoire n'a pas été refaite : {:?}, {} provisoires, {} en cours, {:?}",
                    v.progress(), s.rough.len(), s.busy.len(), s.cache.keys()
                );
            }
            e.update(&p, t, false, true, width, 0.0..2.0);
            std::thread::sleep(std::time::Duration::from_millis(10));
            let s = lock(&e.shared);
            if v.progress().is_none() && s.rough.is_empty() && s.busy.is_empty()
                && let Some(i) = s.cache.get(&frame)
            {
                break i.clone();
            }
        };
        let want = draw(&p, t, last.width() as u32, Quality::Draft).0;
        assert_eq!(*last, want);
        _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_passage_of_a_changed_film_wide_layer_is_drawn_again() {
        use motion_core::{Color, Fill, Kind, Scene, ShapeKind, ShapeProps};
        let mut a = Project::blank(Aspect::Wide);
        a.scenes[0].duration = 10.0;
        a.scenes.push(Scene::new(50, "deux", 10.0, Fill::solid(Color::WHITE)));
        let rect = |id, from, to| Layer::new(id, "r", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 10.0, 10.0)), from, to);
        a.whole_mut().layers = vec![rect(60, 8.0, 12.0), rect(61, 15.0, 16.0)];
        a.place_whole();
        assert_eq!(unchanged(&a, &a.clone()), [0.0..10.0, 10.0..20.0]);
        let mut b = a.clone();
        b.whole_mut().layers[0].start = 9.0;
        assert_eq!(unchanged(&a, &b), [0.0..7.9, 12.1..20.0]);
        // Retiré, il laisse aussi une image à refaire.
        b.whole_mut().layers.remove(0);
        assert_eq!(unchanged(&a, &b), [0.0..7.9, 12.1..20.0]);
    }
}
