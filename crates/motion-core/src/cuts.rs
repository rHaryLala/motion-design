//! Les coupes d'un film sans scènes, et sa durée.
//!
//! Certains outils travaillent plan par plan : caler sur une musique, ou sur une voix. Le temps d'un geste, le film
//! est débité à ses coupes, une partie par plan ; ensuite les parties sont remises bout à bout, et chaque calque
//! garde sa piste.

use crate::camera::Camera;
use crate::cue::Hook;
use crate::model::*;
use crate::scene::covers;
use std::collections::BTreeMap;

/// Deux instants plus proches que cela sont le même.
const SAME: f64 = 0.02;
/// Durée d'un film vide.
pub const EMPTY: f64 = 5.0;

/// Un film débité à ses coupes.
pub(crate) struct Rolled {
    pub film: Project,
    /// Transition posée au bout de la partie de ce numéro.
    passes: BTreeMap<u64, Layer>,
    /// Calques qui traversent une coupe : la partie où chacun commence et celle où il finit, avec le temps qui le
    /// sépare du début de la première et de la fin de l'autre.
    long: Vec<(u64, (u64, f64), (u64, f64))>,
    /// Ordre des calques avant de débiter.
    order: BTreeMap<u64, usize>,
}

impl Project {
    /// Un film vide : une timeline sans rien dessus.
    pub fn fresh(aspect: Aspect) -> Project {
        let (w, h) = aspect.size();
        let mut p = Project::empty("Sans titre", w, h);
        let mut s = Scene::new(p.new_id(), "", EMPTY, Scene::black());
        s.transition.kind = TransitionKind::Cut;
        p.scenes.push(s);
        p
    }

    /// Fin du dernier clip à l'image. Sans image, celle du dernier son.
    pub fn content_end(&self) -> f64 {
        let seen = self.layers().filter(|l| !l.is_tool()).map(|l| l.end).fold(0.0, f64::max);
        if seen > 0.0 { seen } else { self.sounds.iter().map(|s| s.end()).fold(0.0, f64::max) }
    }

    /// Le film dure jusqu'à la fin de son dernier clip.
    pub fn fit_length(&mut self) {
        if let ([_], None) = (&self.scenes[..], &self.whole) {
            let end = self.content_end();
            self.scenes[0].duration = if end > 0.0 { end.max(MIN_SCENE) } else { EMPTY };
        }
    }

    /// Dit à chaque caméra qui se raccorde en douceur lesquels de ses bouts tombent au milieu d'un plan. Sur une
    /// coupe, ou contre une autre caméra, elle n'a rien à raccorder.
    pub fn join_cameras(&mut self) {
        let mut all = Vec::new();
        for s in &self.scenes {
            for (i, c) in s.layers.iter().enumerate() {
                let Kind::Camera(Rig { camera: Some(Camera { blend: Some(old), .. }), .. }) = &c.kind else { continue };
                let shots: Vec<&Layer> = s.layers[..i].iter().filter(|l| self.is_shot(l)).collect();
                let mate = |t: f64| {
                    let is = |o: &&Layer| o.id != c.id && matches!(o.kind, Kind::Camera(_));
                    s.layers.iter().filter(is).any(|o| (o.start - t).abs() < SAME || (o.end - t).abs() < SAME)
                };
                let mid = |t: f64| !mate(t) && shots.iter().any(|l| l.start < t - SAME && l.end > t + SAME);
                let new = [mid(c.start), mid(c.end)];
                if new != *old {
                    all.push((c.id, new));
                }
            }
        }
        for l in self.scenes.iter_mut().flat_map(|s| &mut s.layers) {
            if let Some((_, new)) = all.iter().find(|a| a.0 == l.id)
                && let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind
            {
                c.blend = Some(*new);
            }
        }
    }

    /// Le fond le plus haut à l'instant `t` du film.
    pub fn ground_at(&self, t: f64) -> Option<&Layer> {
        let (i, lt) = self.locate(t)?;
        self.scenes[i].layers.iter().rev().find(|l| matches!(l.kind, Kind::Ground) && l.active_at(lt))
    }

    /// Un plan : ce qui remplit l'image.
    pub fn is_shot(&self, l: &Layer) -> bool {
        l.visible && !l.is_tool() && (matches!(l.kind, Kind::Ground) || covers(self, l, l.rest_time() - l.start))
    }

    /// Instants où le film change de plan, sans qu'aucun ne continue. `spoken` : et ceux où il change de phrase.
    fn turns(&self, spoken: bool) -> Vec<f64> {
        let s = &self.scenes[0];
        let shots: Vec<&Layer> = s.layers.iter().filter(|l| self.is_shot(l)).collect();
        let meets = |t: f64| shots.iter().any(|l| (l.end - t).abs() < SAME);
        let goes_on = |t: f64| shots.iter().any(|l| l.start < t - SAME && l.end > t + SAME);
        let mut out: Vec<f64> = shots.iter().map(|l| l.start).filter(|t| meets(*t) && !goes_on(*t)).collect();
        if spoken {
            let mut said: Vec<&Layer> = s.layers.iter().filter(|l| l.speech().is_some()).collect();
            said.sort_by(|a, b| a.start.total_cmp(&b.start));
            // Une phrase ne se coupe pas en deux.
            out.retain(|t| !said.iter().any(|l| l.start < t - SAME && l.end > t + SAME));
            for w in said.windows(2) {
                let between = |t: &f64| *t > w[0].end - SAME && *t < w[1].start + SAME;
                if w[1].start > w[0].end - SAME && !out.iter().any(between) {
                    out.push(w[1].start);
                }
            }
        }
        out.retain(|t| *t > MIN_SCENE && *t < s.duration - MIN_SCENE);
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| *a - *b < MIN_SCENE);
        out
    }

    /// Vrai si le film est une seule suite de pistes.
    pub(crate) fn is_single(&self) -> bool {
        self.scenes.len() == 1 && self.whole.is_none()
    }

    /// Débite le film à ses coupes.
    pub(crate) fn rolled(&self, spoken: bool) -> Rolled {
        let (mut film, total) = (self.clone(), self.duration());
        let mut at = vec![0.0];
        at.extend(self.turns(spoken));
        at.push(total);
        let n = at.len() - 1;
        let model = film.scenes.remove(0);
        let order = model.layers.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
        let (mut passes, mut long) = (BTreeMap::new(), Vec::new());
        let mut layers = model.layers.clone();
        let mut ids = vec![0; n];
        let mut turns = vec![Transition { kind: TransitionKind::Cut, ..Transition::default() }; n];
        layers.retain(|l| {
            let Kind::Pass(t) = &l.kind else { return true };
            let Some(k) = (0..n - 1).find(|k| ids[*k] == 0 && (at[k + 1] - l.seam()).abs() < SAME) else { return true };
            ids[k] = l.id;
            turns[k] = Transition { dur: l.len() as f32, ..t.clone() };
            passes.insert(l.id, l.clone());
            false
        });
        for (k, t) in turns.into_iter().enumerate() {
            let id = if ids[k] == 0 { film.new_id() } else { ids[k] };
            ids[k] = id;
            film.scenes.push(Scene { id, duration: at[k + 1] - at[k], layers: Vec::new(), transition: t, ..model.clone() });
        }
        let mut over = Vec::new();
        for mut l in layers {
            let first = (0..n).rev().find(|k| l.start >= at[*k] - SAME).unwrap_or(0);
            let last = (first..n).find(|k| l.end <= at[k + 1] + SAME).unwrap_or(n - 1);
            if first < last {
                long.push((l.id, (ids[first], l.start - at[first]), (ids[last], at[last + 1] - l.end)));
                over.push(l);
                continue;
            }
            let whole = (l.end - at[first + 1]).abs() < SAME;
            (l.start, l.end) = (l.start - at[first], if whole { film.scenes[first].duration } else { l.end - at[first] });
            film.scenes[first].layers.push(l);
        }
        if !over.is_empty() {
            film.whole_mut().layers = over;
        }
        for c in film.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
            if let Some(l) = c.on.and_then(|h| passes.get(&h.layer()?)) {
                c.on = Some(Hook::Scene(l.id));
                c.nudge += l.end - l.seam();
            }
        }
        Rolled { film, passes, long, order }
    }
}

impl Rolled {
    /// Remet les parties bout à bout.
    pub fn flat(self) -> Project {
        let Rolled { film: mut p, passes, long, order } = self;
        let ends: Vec<(u64, f64, f64)> = p.scenes.iter().enumerate().map(|(i, s)| (s.id, p.scene_start(i), p.scene_start(i) + s.duration)).collect();
        let total = p.duration();
        let mut all: Vec<Layer> = Vec::new();
        let n = p.scenes.len();
        let mut parts = std::mem::take(&mut p.scenes);
        let mut late = BTreeMap::new();
        for (k, s) in parts.iter_mut().enumerate() {
            let (id, from, to) = ends[k];
            let (t, own) = (&s.transition, std::mem::take(&mut s.layers));
            all.extend(own.into_iter().map(|l| Layer { start: l.start + from, end: l.end + from, ..l }));
            // La copie d'un plan emporte sa transition.
            let like = passes.get(&id).or_else(|| passes.values().find(|l| matches!(&l.kind, Kind::Pass(x) if x.kind == t.kind)));
            if let Some(l) = like.filter(|_| k + 1 < n && t.kind != TransitionKind::Cut) {
                let after = if t.late { 0.0 } else { t.dur as f64 / 2.0 };
                late.insert(id, after);
                all.push(Layer { id, start: to + after - t.dur as f64, end: to + after, kind: Kind::Pass(t.clone()), ..l.clone() });
            }
        }
        for mut l in p.whole.take().map_or(Vec::new(), |w| w.layers) {
            if let Some((_, a, b)) = long.iter().find(|x| x.0 == l.id) {
                let known = |id: u64| ends.iter().find(|e| e.0 == id);
                let start = known(a.0).map_or(l.start, |e| (e.1 + a.1).min(e.2));
                let mut end = known(b.0).map_or(total, |e| (e.2 - b.1).max(e.1)).max(start + 0.1);
                // Une vidéo ne se prolonge pas après sa fin.
                if let (Some(t), Kind::Image(i)) = (l.take().filter(|t| !t.looped), &l.kind)
                    && let Some(v) = p.videos.get(&i.asset)
                {
                    end = end.min(start + t.left(v.duration).max(l.len()));
                }
                (l.start, l.end) = (start, end);
            }
            all.push(l);
        }
        all.sort_by_key(|l| order.get(&l.id).copied().unwrap_or(usize::MAX));
        if all.iter().all(|l| l.track.is_some()) {
            all.sort_by_key(|l| l.track);
        }
        let mut s = parts.remove(0);
        (s.transition, s.duration, s.layers) = (Transition { kind: TransitionKind::Cut, ..Transition::default() }, total, all);
        for c in p.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
            if let Some(Hook::Scene(id)) = c.on
                && let Some(after) = late.get(&id)
            {
                c.on = Some(Hook::Enter(id));
                c.nudge -= after;
            }
        }
        if s.layers.iter().any(|l| l.id == s.id) {
            s.id = p.new_id();
        }
        p.scenes.push(s);
        p.fit_length();
        p.place_cues();
        p.tidy_links();
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates;

    fn all() -> impl Iterator<Item = (&'static str, Project)> {
        templates::ALL.iter().map(|t| (t.name, (t.build)(Aspect::Wide)))
    }

    #[test]
    fn a_film_cut_and_put_back_is_the_same() {
        for (name, p) in all() {
            let p = p.unrolled();
            for spoken in [false, true] {
                let r = p.rolled(spoken);
                let q = r.flat();
                assert_eq!(q.layers().map(|l| l.id).collect::<Vec<_>>(), p.layers().map(|l| l.id).collect::<Vec<_>>(), "{name}");
                for (a, b) in p.layers().zip(q.layers()) {
                    assert!((a.start - b.start).abs() < 1e-4 && (a.end - b.end).abs() < 1e-4 && a.track == b.track, "{name} : {} {} {} {} {}", a.name, a.start, a.end, b.start, b.end);
                }
                assert_eq!(p.sounds.len(), q.sounds.len(), "{name}");
                for (a, b) in p.sounds.iter().zip(&q.sounds) {
                    assert!((a.start - b.start).abs() < 1e-4 && a.cue.map(|c| c.on) == b.cue.map(|c| c.on), "{name}");
                }
            }
        }
    }

    #[test]
    fn a_film_is_cut_where_its_scenes_were() {
        for (name, p) in all() {
            let n = p.scenes.iter().filter(|s| s.background.mode != FillMode::None).count();
            let q = p.clone().unrolled();
            // Un film déjà monté sur une timeline n'a pas de scènes à retrouver.
            let laid = p.layers().any(|l| matches!(l.kind, Kind::Pass(_)));
            if n == p.scenes.len() && !laid {
                assert_eq!(q.rolled(false).film.scenes.len(), n, "{name}");
            }
        }
    }

    #[test]
    fn a_camera_is_cut_trimmed_and_stretched() {
        let clip = |c: crate::Camera| Layer::new(1, "Caméra", Kind::Camera(Rig { camera: Some(c), ..Rig::default() }), 2.0, 6.0);
        let pose = |l: &Layer, t: f64| l.filming().unwrap().camera.unwrap().steady(t - l.start, l.len());
        let near = |a: crate::Pose, b: crate::Pose| (a.x - b.x).abs() + (a.z - b.z).abs() + (a.pan - b.pan).abs() < 2e-2;
        let whole = clip(crate::Move::Orbit.into());
        let mut a = whole.clone();
        let mut b = a.split(3.5, 2).unwrap();
        assert_eq!((a.start, a.end, b.start, b.end, b.id), (2.0, 3.5, 3.5, 6.0, 2));
        assert!(near(pose(&whole, 2.0), pose(&a, 2.0)) && near(pose(&whole, 3.5), pose(&a, 3.5)));
        assert!(near(pose(&whole, 3.5), pose(&b, 3.5)) && near(pose(&whole, 6.0), pose(&b, 6.0)));
        // Rogné au début, le trajet reste à sa place dans le film ; tiré à la fin, il va jusqu'au bout.
        let was = pose(&b, 5.0);
        b.trim_start(4.5);
        assert!(near(was, pose(&b, 5.0)));
        let end = pose(&b, 6.0);
        b.stretch_to(9.0);
        assert!(near(end, pose(&b, 9.0)));
        // Une avancée lente ne se coupe pas.
        let mut d = Layer::new(1, "Caméra", Kind::Camera(Rig { drift: 0.1, ..Rig::default() }), 0.0, 4.0);
        assert!(d.split(2.0, 2).is_none());
    }

    #[test]
    fn a_film_lasts_until_its_last_picture() {
        let mut p = Project::fresh(Aspect::Wide);
        p.fit_length();
        assert_eq!((p.duration(), p.is_unrolled()), (EMPTY, true));
        let id = p.new_id();
        p.scenes[0].layers.push(Layer::new(id, "Fond", Kind::Ground, 1.0, 9.0));
        p.scenes[0].layers.push(Layer::new(id + 1, "", Kind::Camera(Rig::default()), 5.0, 12.0));
        p.fit_length();
        assert_eq!((p.duration(), p.ground_at(2.0).is_some(), p.ground_at(0.5).is_some()), (9.0, true, false));
        p.scenes[0].layers.clear();
        p.fit_length();
        assert_eq!(p.duration(), EMPTY);
    }
}
