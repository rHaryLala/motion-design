//! Poser un modèle dans la timeline : ses calques vont directement sur les pistes, au-dessus de ce qui s'y trouve.
//!
//! Un modèle fait pour ça se pose sur une vidéo : elle prend la place de son fond et de sa photo d'exemple, sans être
//! coupée, et sa caméra la filme.

use crate::anim::KEY_EPS;
use crate::captions::{Source, Track};
use crate::model::*;
use crate::scene::covers;
use crate::{Anim, Camera, Key, follow, templates};
use std::collections::BTreeMap;

/// Un calque plus court ne se voit pas.
const SHORT: f64 = 0.05;

impl Project {
    /// Vrai si le calque est une vidéo qui remplit l'image.
    fn is_film(&self, l: &Layer) -> bool {
        l.visible && l.take().is_some() && covers(self, l, l.rest_time() - l.start)
    }

    /// Passages du film où une vidéo remplit l'image.
    fn films(&self) -> Vec<(f64, f64)> {
        let mut all: Vec<(f64, f64)> = self.layers().filter(|l| self.is_film(l)).map(|l| (l.start, l.end)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (a, b) in all {
            match out.last_mut() {
                Some(o) if a <= o.1 + SHORT => o.1 = o.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// Vrai si une vidéo remplit l'image à l'instant `t`.
    pub fn on_film(&self, t: f64) -> bool {
        self.films().iter().any(|(a, b)| *a <= t + KEY_EPS && t < b - SHORT)
    }

    /// Pose les calques de `other` à partir de l'instant `t`, au-dessus de tout ce qu'ils croisent, liés entre eux.
    /// `film` : la vidéo qu'il y a dessous prend la place de son fond. Rend leurs numéros, du plus bas au plus haut.
    pub fn lay(&mut self, other: Project, t: f64, film: bool) -> Vec<u64> {
        self.unroll();
        let mut new = self.take_in(other, t);
        if film {
            self.show_film(&mut new);
        }
        if self.content_end() <= 0.0 {
            self.scenes[0].layers.clear();
        }
        let (a, b) = new.iter().fold((f64::MAX, f64::MIN), |r, l| (r.0.min(l.start), r.1.max(l.end)));
        let there = &mut self.scenes[0].layers;
        let met = there.iter().filter(|l| l.start < b - KEY_EPS && l.end > a + KEY_EPS);
        let up = met.map(|l| l.track.unwrap_or(0) as usize + 1).max().unwrap_or(0);
        let low = new.iter().filter_map(|l| l.track).min().unwrap_or(0) as usize;
        for l in &mut new {
            l.track = Some((l.track.unwrap_or(0) as usize - low + up).min(u8::MAX as usize) as u8);
        }
        let ids: Vec<u64> = new.iter().map(|l| l.id).collect();
        there.extend(new);
        there.sort_by_key(|l| l.track);
        self.fit_length();
        self.place_cues();
        self.link(&ids);
        ids
    }

    /// Les calques d'un autre projet, adaptés au format et décalés de `t`, sans les poser. Ses images, ses bruitages
    /// et ses sous-titres rejoignent ce projet.
    fn take_in(&mut self, mut other: Project, t: f64) -> Vec<Layer> {
        other.turn(self.width, self.height);
        other.unroll();
        let mut asset_ids = BTreeMap::new();
        for (id, a) in std::mem::take(&mut other.assets) {
            asset_ids.insert(id, self.keep_asset(a));
        }
        for (id, v) in std::mem::take(&mut other.videos) {
            let new = self.keep_video(v);
            asset_ids.insert(id, new);
            if let Some(c) = other.care.get(&id) {
                self.care.entry(new).or_insert(*c);
            }
        }
        self.luts.extend(std::mem::take(&mut other.luts));
        crate::grade::cube::meet(&self.luts);
        let mut pairs = Vec::new();
        let mut layers = other.scenes.remove(0).layers;
        for l in &mut layers {
            pairs.extend(l.renumber(&mut || self.new_id()));
            (l.start, l.end) = (l.start + t, l.end + t);
            l.each_deep(&mut |l| match &mut l.kind {
                Kind::Image(i) => {
                    let new = |id: u64| asset_ids.get(&id).copied().unwrap_or(0);
                    i.asset = new(i.asset);
                    i.back_of.iter_mut().for_each(|b| b.asset = new(b.asset));
                }
                Kind::Banner(b) => b.logo = b.logo.and_then(|id| asset_ids.get(&id).copied()),
                _ => {}
            });
        }
        layers.iter_mut().for_each(|l| follow::remap(l, &pairs));
        self.series.extend(other.series.iter().map(|s| s.moved(&pairs)));
        // Les bruitages attachés suivent leurs calques ; une musique appartient à l'autre projet.
        for mut s in other.sounds {
            let Some(c) = &mut s.cue else { continue };
            let Some(on) = c.on.and_then(|h| h.moved(&pairs)) else { continue };
            c.on = Some(on);
            s.id = self.new_id();
            let care = other.care.get(&s.audio).copied();
            s.audio = self.keep_audio(other.audios[&s.audio].clone());
            care.into_iter().for_each(|c| _ = self.care.entry(s.audio).or_insert(c));
            self.sounds.push(s);
        }
        if let Some(track) = other.captions {
            // Une voix hors des images reste dans l'autre projet, avec ses sous-titres.
            let mut items = track.items;
            items.retain_mut(|c| match &mut c.of {
                None => {
                    c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]).for_each(|v| *v += t);
                    true
                }
                Some(Source::Video(id)) => asset_ids.get(id).map(|new| *id = *new).is_some(),
                Some(Source::Sound(_)) => false,
            });
            for c in &mut items {
                c.id = self.new_id();
            }
            let (w, h) = (self.width, self.height);
            let known = self.captions.is_some();
            let own = self.captions.get_or_insert_with(|| Track::new(w, h));
            if !known {
                (own.look, own.arranged) = (track.look, track.arranged);
            }
            own.items.extend(items);
        }
        layers
    }

    /// Laisse voir la vidéo du film à la place du fond et de la photo d'exemple de ces calques.
    fn show_film(&mut self, new: &mut Vec<Layer>) {
        let films = self.films();
        let mut away = None;
        let example = |l: &Layer| matches!(&l.kind, Kind::Image(p) if self.assets.get(&p.asset).is_some_and(|a| templates::is_example(a)));
        new.retain_mut(|l| {
            let photo = example(l) && covers(self, l, l.rest_time() - l.start);
            if !photo && !matches!(l.kind, Kind::Ground) {
                // Sur une vidéo qui continue après, une avancée lente se finirait par un saut.
                return !matches!(&l.kind, Kind::Camera(r) if r.camera.is_none() && r.travel <= 0.0);
            }
            for (a, b) in &films {
                if *a <= l.start + SHORT && *b > l.start + SHORT {
                    if *b >= l.end - SHORT {
                        away = away.or(photo.then_some(l.away));
                        return false;
                    }
                    l.trim_start(*b);
                    l.enter = None;
                } else if *a < l.end - SHORT && *b >= l.end - SHORT {
                    l.end = *a;
                    l.exit = None;
                }
            }
            true
        });
        // Sous la caméra du modèle, la vidéo est aussi loin que l'était sa photo, ou derrière tout le reste.
        let (Some(a), Some(b)) = (new.iter().map(|l| l.start).reduce(f64::min), new.iter().map(|l| l.end).reduce(f64::max)) else { return };
        if !new.iter().any(|l| matches!(l.kind, Kind::Camera(_))) {
            return;
        }
        let ids: Vec<u64> = self.layers().filter(|l| self.is_film(l) && l.start < b && l.end > a).map(|l| l.id).collect();
        let filmed = |l: &Layer| self.layers().any(|c| matches!(c.kind, Kind::Camera(_)) && c.start < l.end && c.end > l.start);
        let free: Vec<u64> = self.layers().filter(|l| ids.contains(&l.id) && !filmed(l)).map(|l| l.id).collect();
        for l in self.scenes[0].layers.iter_mut().filter(|l| free.contains(&l.id)) {
            (l.away, l.still) = (away.unwrap_or(1.0), false);
        }
    }
}

/// Le même trajet, entre `a` et `b`.
pub(crate) fn part(c: &Camera, a: f64, b: f64, long: f64) -> Camera {
    let ease = |t: f64| c.path.keys.iter().rev().find(|k| k.t <= t + KEY_EPS).map_or(crate::Ease::Linear, |k| k.ease);
    let edge = |t: f64| Key { t: t - a, v: c.steady(t, long), ease: ease(t) };
    let inside = c.path.keys.iter().filter(|k| k.t > a + KEY_EPS && k.t < b - KEY_EPS).map(|k| Key { t: k.t - a, ..k.clone() });
    let keys: Vec<_> = if c.path.keys.is_empty() { Vec::new() } else { std::iter::once(edge(a)).chain(inside).chain([edge(b)]).collect() };
    let mut focus = c.focus.clone();
    focus.iter_mut().for_each(|f| f.t -= a);
    // Ce qui était net avant la coupe l'est encore après.
    let known = focus.iter().rposition(|f| f.t <= 0.0).unwrap_or(0);
    focus.drain(..known);
    focus.retain(|f| f.t < b - a);
    Camera { path: Anim { v: keys.first().map_or(c.path.v, |k| k.v), keys }, focus, ..c.clone() }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, ShapeKind, ShapeProps, Video, vec2};
    use std::sync::Arc;

    fn shape(p: &mut Project, a: f64, b: f64, track: u8) -> u64 {
        let id = p.new_id();
        let mut l = Layer::new(id, "", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 100.0, 100.0)), a, b);
        l.track = Some(track);
        p.scenes[0].layers.push(l);
        p.fit_length();
        id
    }

    fn film(p: &mut Project, a: f64, b: f64) -> u64 {
        let v = p.keep_video(Arc::new(Video::lost("film.mp4".into(), 1920, 1080, 60.0)));
        let id = p.new_id();
        let mut i = ImageProps::new(v, vec2(1920.0, 1080.0));
        i.video = Some(Take::default());
        let mut l = Layer::new(id, "film", Kind::Image(i), a, b);
        (l.pos, l.track) = (vec2(960.0, 540.0).into(), Some(0));
        p.scenes[0].layers.insert(0, l);
        p.fit_length();
        id
    }

    fn template(name: &str) -> Project {
        (templates::ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Wide)
    }

    #[test]
    fn a_template_goes_above_what_it_meets() {
        let mut p = Project::fresh(Aspect::Wide);
        let (low, far) = (shape(&mut p, 0.0, 4.0, 2), shape(&mut p, 30.0, 34.0, 7));
        let long = template("Question d'ouverture").duration();
        let ids = p.lay(template("Question d'ouverture"), 3.0, false);
        let of = |id: u64| p.layer(id).unwrap();
        assert!(ids.iter().all(|id| of(*id).track.unwrap() >= 3 && of(*id).start >= 3.0 - 1e-9 && of(*id).end <= 3.0 + long + 1e-6));
        assert_eq!(ids.iter().map(|id| of(*id).track.unwrap()).min(), Some(3));
        assert_eq!((of(low).track, of(far).track, p.linked(ids[0]).len()), (Some(2), Some(7), ids.len()));
        assert!(p.is_unrolled() && p.scenes[0].layers.is_sorted_by_key(|l| l.track));
        assert!(p.sounds.iter().all(|s| s.start >= 2.0));
    }

    #[test]
    fn a_template_alone_is_the_whole_film() {
        for t in templates::ALL {
            let q = (t.build)(Aspect::Wide);
            let mut p = Project::fresh(Aspect::Wide);
            p.lay(q.clone(), 0.0, false);
            assert!((p.duration() - q.duration()).abs() < 0.3, "{} : {} {}", t.name, p.duration(), q.duration());
        }
    }

    #[test]
    fn a_video_takes_the_place_of_the_background_without_being_cut() {
        for t in templates::ALL.iter().filter(|t| t.group == templates::ON_FILM) {
            let mut p = Project::fresh(Aspect::Wide);
            let id = film(&mut p, 0.0, 40.0);
            let ids = p.lay((t.build)(Aspect::Wide), 5.0, true);
            let l = p.layer(id).unwrap();
            assert_eq!((l.start, l.end, p.duration()), (0.0, 40.0, 40.0));
            assert!(!ids.is_empty() && !p.layers().any(|l| matches!(l.kind, Kind::Ground)), "{}", t.name);
            // Posé après elle, il garde son fond.
            let mut p = Project::fresh(Aspect::Wide);
            film(&mut p, 0.0, 4.0);
            assert!(p.on_film(2.0) && !p.on_film(4.0));
            let ground = |p: &Project| p.layers().filter(|l| matches!(l.kind, Kind::Ground)).map(|l| l.start).reduce(f64::min);
            let own = ground(&(t.build)(Aspect::Wide).unrolled());
            p.lay((t.build)(Aspect::Wide), 4.0, true);
            assert_eq!(ground(&p), own.map(|t| t + 4.0), "{}", t.name);
            // À cheval sur sa fin, il montre la vidéo, puis son fond.
            let mut p = Project::fresh(Aspect::Wide);
            film(&mut p, 0.0, 4.0);
            p.lay((t.build)(Aspect::Wide), 3.0, true);
            assert!(ground(&p).is_none_or(|a| a >= 4.0 - 1e-6), "{}", t.name);
        }
    }

    #[test]
    fn a_template_brings_its_images_without_id_clash() {
        let mut p = template("Question d'ouverture").unrolled();
        let n = p.every().len();
        for t in [0.0, 5.0] {
            p.lay(template("Question d'ouverture"), t, false);
        }
        let mut ids: Vec<u64> = p.every().iter().map(|l| l.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n * 3);
        assert!(p.layers().all(|l| !matches!(&l.kind, Kind::Image(i) if !p.assets.contains_key(&i.asset))));
        let mut q = Project::fresh(Aspect::Wide);
        let mut o = Project::blank(Aspect::Wide);
        o.scenes[0].background = Fill::solid(Color::hex(0x123456));
        q.lay(o, 1.0, false);
        assert_eq!(q.ground_at(2.0).unwrap().fill.c1.v, Color::hex(0x123456));
    }
}
