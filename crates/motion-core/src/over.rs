//! Poser un modèle sur une vidéo : elle continue dessous, avec sa voix, et la caméra du modèle la filme.
//!
//! La scène est coupée en trois : ce qui vient avant, les scènes du modèle où la vidéo prend la place de la photo
//! d'exemple, et la suite. Rien ne se décale : la durée ne change pas.

use crate::anim::KEY_EPS;
use crate::cue::Hook;
use crate::model::*;
use crate::scene::covers;
use crate::{Anim, Camera, Key, templates};

/// Un calque plus court ne se voit pas.
const SHORT: f64 = 0.05;

impl Project {
    /// Vrai si le calque est une vidéo qui remplit l'image.
    fn is_film(&self, l: &Layer) -> bool {
        l.visible && l.take().is_some() && covers(self, l, l.rest_time() - l.start)
    }

    /// Passage de la scène `i`, autour de l'instant `t`, où une vidéo remplit l'image.
    fn film_around(&self, i: usize, t: f64) -> Option<(f64, f64)> {
        let s = self.scenes.get(i).filter(|s| s.travel <= 0.0)?;
        let mut all: Vec<(f64, f64)> = s.layers.iter().filter(|l| self.is_film(l)).map(|l| (l.start.max(0.0), l.end.min(s.duration))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (a, b) in all {
            match out.last_mut() {
                Some(o) if a <= o.1 + SHORT => o.1 = o.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out.into_iter().find(|(a, b)| (*a..=*b).contains(&t))
    }

    /// Instant de la scène `i` où un modèle de `long` secondes se poserait. Rien : pas de vidéo là, ou trop courte.
    pub fn lands(&self, i: usize, t: f64, long: f64) -> Option<f64> {
        let (a, b) = self.film_around(i, t)?;
        if b - a < long - KEY_EPS {
            return None;
        }
        let t = t.min(b - long).max(a);
        // Pas de scène d'un clin d'œil devant lui.
        Some(if t < MIN_SCENE && a <= 0.0 { 0.0 } else { t }).filter(|t| *t == 0.0 || *t >= MIN_SCENE)
    }

    /// Pose les scènes de `other` sur la vidéo de la scène `i`, à partir de l'instant `t`. Renvoie la place de la
    /// première, ou rien, sans rien changer, si aucune vidéo assez longue ne remplit l'image à cet instant.
    pub fn lay(&mut self, other: Project, i: usize, t: f64) -> Option<usize> {
        let long = other.duration();
        let t = self.lands(i, t, long)?;
        let mut whole = self.scenes[i].clone();
        if let Some(c) = &mut whole.camera {
            c.free(whole.duration);
        }
        let mut end = t + long;
        if whole.duration - end < MIN_SCENE {
            end = whole.duration;
        }
        let n = other.scenes.len();
        let mut cut = Cutter { whole, used: Vec::new(), last: Vec::new() };
        let first = (t > 0.0).then(|| cut.piece(self, 0.0, t));
        let at = i + first.is_some() as usize;
        self.scenes.remove(i);
        if let Some(s) = first {
            self.scenes.insert(i, s);
        }
        // Ses bruitages attendent que toutes les scènes soient en place : un bruitage sans son calque s'en irait.
        let mine = std::mem::take(&mut self.sounds);
        self.insert_from(other, at);
        let mut from = t;
        for k in 0..n {
            let last = k + 1 == n;
            if last {
                self.scenes[at + k].set_duration(end - from);
            }
            let to = from + self.scenes[at + k].duration;
            let under = cut.piece(self, from, to);
            self.dress(at + k, under);
            from = to;
        }
        let id = self.scenes[at + n - 1].id;
        // Le bruitage de sa dernière transition n'a plus rien à accompagner.
        self.sounds.retain(|s| s.cue.and_then(|c| c.on) != Some(Hook::Scene(id)));
        self.sounds.splice(0..0, mine);
        if end < cut.whole.duration {
            let s = &mut self.scenes[at + n - 1];
            s.transition = Transition { kind: TransitionKind::Cut, ..s.transition.clone() };
            let rest = cut.piece(self, end, cut.whole.duration);
            self.scenes.insert(at + n, rest);
        }
        // La transition vers la suite, son bruitage, et les départs des calques, reviennent au dernier morceau.
        let last = at + n - 1 + (end < cut.whole.duration) as usize;
        (self.scenes[last].transition, self.scenes[last].id) = (cut.whole.transition.clone(), cut.whole.id);
        for c in self.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
            if let Some(Hook::Exit(id)) = c.on
                && let Some(p) = cut.last.iter().find(|p| p.0 == id)
            {
                c.on = Some(Hook::Exit(p.1));
            }
        }
        self.place_cues();
        Some(at)
    }

    /// Met le film à la place de la photo d'exemple de la scène `i`, et le reste devant.
    fn dress(&mut self, i: usize, under: Scene) {
        let seat = {
            let s = &self.scenes[i];
            let example = |l: &&Layer| matches!(&l.kind, Kind::Image(p) if self.assets.get(&p.asset).is_some_and(|a| templates::is_example(a)));
            s.layers.iter().position(|l| example(&l) && covers(self, l, l.rest_time() - l.start))
        };
        let away = seat.map_or(1.0, |k| self.scenes[i].layers[k].away);
        let films: Vec<u64> = under.layers.iter().filter(|l| self.is_film(l)).map(|l| l.id).collect();
        let (mut film, mut front) = (Vec::new(), Vec::new());
        for mut l in under.layers {
            if films.contains(&l.id) {
                (l.away, l.still) = (away, false);
                film.push(l);
            } else {
                // Ce qui suit un objet du film bouge avec lui ; le reste ne passe pas devant la caméra.
                l.still = !l.follow.as_ref().is_some_and(|f| films.contains(&f.on));
                front.push(l);
            }
        }
        let layers = &mut self.scenes[i].layers;
        let k = seat.unwrap_or(0);
        layers.splice(k..k + seat.is_some() as usize, film);
        layers.extend(front);
    }
}

/// Une scène qu'on débite en morceaux.
struct Cutter {
    whole: Scene,
    /// Calques déjà posés dans un morceau : la suite d'un calque est un nouveau calque.
    used: Vec<u64>,
    /// Le dernier morceau de chaque calque.
    last: Vec<(u64, u64)>,
}

impl Cutter {
    /// Ce qui se voit entre `a` et `b`, compté depuis `a`.
    fn piece(&mut self, p: &mut Project, a: f64, b: f64) -> Scene {
        let long = self.whole.duration;
        let mut s = Scene { layers: Vec::new(), id: p.new_id(), duration: b - a, ..self.whole.clone() };
        s.transition.kind = TransitionKind::Cut;
        s.drift *= ((b - a) / long.max(0.01)) as f32;
        let mut pairs = Vec::new();
        for l in &self.whole.layers {
            if l.end <= a + SHORT || l.start >= b - SHORT {
                continue;
            }
            let mut l = l.clone();
            let old = l.id;
            if l.start < a - SHORT {
                match l.split(a, old) {
                    Some(rest) => l = rest,
                    None => continue,
                }
            }
            if l.end > b + SHORT {
                let _ = l.split(b, 0);
            }
            (l.start, l.end) = ((l.start - a).max(0.0), l.end - a);
            if (l.end - (b - a)).abs() < SHORT {
                l.end = b - a;
            }
            if self.used.contains(&old) {
                l.id = p.new_id();
            }
            self.used.push(old);
            self.last.retain(|p| p.0 != old);
            self.last.push((old, l.id));
            pairs.push((old, l.id));
            s.layers.push(l);
        }
        crate::follow::renumber(&mut s, &pairs);
        if let Some(c) = &mut s.camera {
            *c = part(c, a, b, long);
        }
        s
    }
}

/// Le même trajet, entre `a` et `b`.
fn part(c: &Camera, a: f64, b: f64, long: f64) -> Camera {
    if c.path.keys.is_empty() {
        return c.clone();
    }
    let ease = |t: f64| c.path.keys.iter().rev().find(|k| k.t <= t + KEY_EPS).map_or(crate::Ease::Linear, |k| k.ease);
    let edge = |t: f64| Key { t: t - a, v: c.steady(t, long), ease: ease(t) };
    let inside = c.path.keys.iter().filter(|k| k.t > a + KEY_EPS && k.t < b - KEY_EPS).map(|k| Key { t: k.t - a, ..k.clone() });
    let keys: Vec<_> = std::iter::once(edge(a)).chain(inside).chain([edge(b)]).collect();
    let mut focus = c.focus.clone();
    focus.iter_mut().for_each(|f| f.t -= a);
    // Ce qui était net avant la coupe l'est encore après.
    let known = focus.iter().rposition(|f| f.t <= 0.0).unwrap_or(0);
    focus.drain(..known);
    focus.retain(|f| f.t < b - a);
    Camera { path: Anim { v: keys[0].v, keys }, focus, ..c.clone() }
}
