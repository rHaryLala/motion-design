//! Poser une transition : entre deux scènes, ou en calque sur une coupe à l'intérieur d'une scène.

use motion_core::Within;
use crate::doc::Doc;
use motion_core::*;

/// Là où une transition peut aller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joint {
    /// Entre la scène de ce rang et la suivante.
    Scenes(usize),
    /// À cet instant de la scène affichée.
    Cut(f64),
}

/// Deux instants plus proches que ça sont le même.
const SAME: f64 = 0.02;
/// Une coupe à moins de ça du bord de la scène n'en est pas une.
const EDGE: f64 = 0.1;

/// Les plans dont cette transition recouvre la coupe.
pub(crate) fn sides<'a>(s: &'a Scene, pass: &Layer) -> impl Iterator<Item = &'a Layer> {
    let cut = mid(pass);
    s.layers.iter().filter(move |l| is_shot(l) && ((l.start - cut).abs() < 0.02 || (l.end - cut).abs() < 0.02))
}

/// Image, vidéo ou décor : ce dont le début ou la fin fait un changement de plan.
pub(crate) fn is_shot(l: &Layer) -> bool {
    l.visible && matches!(l.kind, Kind::Image(_) | Kind::Decor(_))
}

fn mid(l: &Layer) -> f64 {
    (l.start + l.end) / 2.0
}

/// Donne une durée à un calque de transition. Son milieu, où est la coupe, ne bouge pas.
pub fn spread(l: &mut Layer, long: f64, scene: f64) {
    let t = mid(l);
    let half = (long / 2.0).min(t).min(scene - t).max(*PASSAGE.start() as f64 / 2.0);
    (l.start, l.end) = (t - half, t + half);
}

impl Doc {
    /// Les coupes à l'intérieur de la scène affichée, dans l'ordre.
    pub fn inner_cuts(&self) -> Vec<f64> {
        let s = self.scene();
        let mut all: Vec<f64> = s.layers.iter().filter(|l| is_shot(l)).flat_map(|l| [l.start, l.end]).collect();
        all.retain(|t| (EDGE..=s.duration - EDGE).contains(t));
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < SAME);
        all
    }

    /// Les endroits où cette transition peut aller, et leur instant dans la scène affichée.
    pub fn joints(&self, kind: TransitionKind) -> Vec<(f64, Joint)> {
        let mut all: Vec<(f64, Joint)> = Vec::new();
        if self.scene == WHOLE {
            return all;
        }
        if self.scene > 0 {
            all.push((0.0, Joint::Scenes(self.scene - 1)));
        }
        if kind.is_pass() {
            all.extend(self.inner_cuts().into_iter().map(|t| (t, Joint::Cut(t))));
        }
        if self.scene + 1 < self.project.scenes.len() {
            all.push((self.scene().duration, Joint::Scenes(self.scene)));
        }
        all
    }

    /// Le plus proche de cet instant de la scène affichée. À égalité, le suivant.
    pub fn near_joint(&self, kind: TransitionKind, t: f64) -> Option<Joint> {
        self.joints(kind).into_iter().rev().min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())).map(|j| j.1)
    }

    /// Pose une transition, ou change celle qui est déjà là. `heard` : avec son bruitage.
    pub fn join(&mut self, kind: TransitionKind, at: Joint, heard: bool) -> Hook {
        let mut new = Transition::of(kind);
        let (hook, was) = match at {
            Joint::Scenes(i) => {
                let s = &mut self.project.scenes[i];
                new.dur = new.dur.min(s.duration as f32 * 0.7).max(*PASSAGE.start());
                let was = std::mem::replace(&mut s.transition, new).kind;
                (Hook::Scene(s.id), Some(was))
            }
            Joint::Cut(t) => {
                let long = self.scene().duration;
                let old = self.scene().layers.iter().position(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked && (mid(l) - t).abs() < 0.15);
                let (id, was) = match old {
                    Some(i) => {
                        let l = &mut self.scene_mut().layers[i];
                        let Kind::Pass(p) = &mut l.kind else { unreachable!() };
                        let was = std::mem::replace(p, new.clone()).kind;
                        if l.name == was.label() {
                            l.name = kind.label().into();
                        }
                        (l.id, Some(was))
                    }
                    None => {
                        let id = self.project.new_id();
                        let l = Layer::new(id, kind.label(), Kind::Pass(new.clone()), t, t);
                        // Au-dessus des plans qu'elle relie, sous les titres.
                        let s = self.scene();
                        let cut = |l: &Layer| is_shot(l) && ((l.start - t).abs() < SAME || (l.end - t).abs() < SAME);
                        let top = s.layers.iter().rposition(cut).or_else(|| s.layers.iter().rposition(|l| is_shot(l) && l.active_at(t)));
                        let slot = top.map_or(s.layers.len(), |i| i + 1);
                        self.scene_mut().layers.insert(slot, l);
                        (id, None)
                    }
                };
                let l = self.scene_mut().layer_mut(id).unwrap();
                spread(l, new.dur as f64, long);
                l.still = true;
                self.sel = Some(id);
                (Hook::Enter(id), was)
            }
        };
        self.dress(hook, was, kind, heard);
        hook
    }

    /// Bruitage qui accompagne une transition.
    pub fn sound_on(&self, h: Hook) -> Option<&Sound> {
        self.project.sounds.iter().find(|s| s.cue.is_some_and(|c| c.on == Some(h)))
    }

    /// Accorde le bruitage d'une transition qui change. Un son choisi par l'utilisateur ne bouge pas.
    pub fn dress(&mut self, on: Hook, was: Option<TransitionKind>, now: TransitionKind, add: bool) {
        let sel = self.sel;
        let old = self.sound_on(on).map(|s| (s.id, s.name.clone()));
        let own = |name: &str| was.and_then(TransitionKind::sound).is_some_and(|s| s.label() == name);
        match (old, now.sound()) {
            (Some((id, name)), Some(s)) if own(&name) && s.label() != name => {
                let (a, hit) = cue::ready(s);
                self.swap_cue(id, a, hit);
            }
            (Some((id, name)), None) if own(&name) => self.project.sounds.retain(|s| s.id != id),
            (None, Some(s)) if add => {
                let (a, hit) = cue::ready(s);
                self.add_cue(a, hit, Some(on), 0.0);
            }
            _ => {}
        }
        self.project.place_cues();
        self.sel = sel;
    }

    /// Met ou retire le bruitage d'une transition.
    pub fn hush(&mut self, on: Hook, kind: TransitionKind, heard: bool) {
        if heard {
            self.dress(on, None, kind, true);
        } else {
            self.project.sounds.retain(|s| s.cue.is_none_or(|c| c.on != Some(on)));
        }
    }

    /// Une transition posée sur une coupe la suit quand on déplace ou qu'on rogne un des deux plans.
    /// Tout se compte depuis l'état d'avant le geste.
    pub(crate) fn keep_joined(&mut self) {
        let own = self.chosen();
        let (now, before) = self.gesture();
        for s in &mut now.scenes {
            if !s.layers.iter().any(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked) {
                continue;
            }
            let Some(old) = before.scenes.iter().find(|o| o.id == s.id) else { continue };
            let edges = |l: &Layer| [l.start, l.end];
            let mut moves = Vec::new();
            for p in old.layers.iter().filter(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked && !own.contains(&l.id)) {
                let t = mid(p);
                let by = old.layers.iter().filter(|l| is_shot(l)).find_map(|l| {
                    let now = edges(s.layer(l.id)?);
                    let then = edges(l);
                    (0..2).find(|i| (then[*i] - t).abs() < SAME && (now[*i] - then[*i]).abs() > 1e-6).map(|i| now[i] - then[i])
                });
                moves.extend(by.map(|d| (p.id, t + d, p.len())));
            }
            let long = s.duration;
            for (id, t, len) in moves {
                if let Some(l) = s.layer_mut(id) {
                    let t = t.within(0.0, long);
                    (l.start, l.end) = (t, t);
                    spread(l, len, long);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Drag, Effect, Element, Media};

    /// Deux photos l'une après l'autre, un titre par-dessus, puis une seconde scène.
    fn doc() -> (Doc, u64, u64) {
        let mut p = Project::empty("Essai", 1920, 1080);
        p.scenes.push(Scene::new(1, "Un", 6.0, Fill::solid(Color::WHITE)));
        p.scenes.push(Scene::new(2, "Deux", 3.0, Fill::solid(Color::BLACK)));
        p.next_id = 3;
        let mut d = Doc::new(p, None);
        let mut photo = |from: f64, to: f64| {
            let id = d.import(Media::Image(templates::sample()), None, None, 0.0);
            let l = d.scene_mut().layer_mut(id).unwrap();
            (l.start, l.end) = (from, to);
            id
        };
        let (a, b) = (photo(0.0, 2.5), photo(2.5, 6.0));
        d.insert(Element::Title, None, 0.0);
        d.commit();
        (d, a, b)
    }

    fn passes(d: &Doc) -> Vec<&Layer> {
        d.scene().layers.iter().filter(|l| matches!(l.kind, Kind::Pass(_))).collect()
    }

    #[test]
    fn a_transition_goes_to_the_nearest_cut_or_between_scenes() {
        let (mut d, ..) = doc();
        assert_eq!(d.inner_cuts(), [2.5]);
        assert_eq!(d.near_joint(TransitionKind::Fire, 1.0), Some(Joint::Cut(2.5)));
        assert_eq!(d.near_joint(TransitionKind::Fire, 5.0), Some(Joint::Scenes(0)));
        // Une transition simple ne va qu'entre deux scènes.
        assert_eq!(d.near_joint(TransitionKind::Whip, 1.0), Some(Joint::Scenes(0)));
        d.scene = 1;
        assert_eq!(d.near_joint(TransitionKind::Fire, 2.9), Some(Joint::Scenes(0)));
        d.project.scenes.truncate(1);
        d.scene = 0;
        d.scene_mut().layers.clear();
        assert_eq!(d.near_joint(TransitionKind::Fire, 1.0), None);
    }

    #[test]
    fn a_layer_of_transition_sits_on_its_cut_above_the_shots_and_below_the_titles() {
        let (mut d, _, b) = doc();
        let h = d.join(TransitionKind::Fire, Joint::Cut(2.5), true);
        let s = d.scene();
        let i = s.layers.iter().position(|l| matches!(l.kind, Kind::Pass(_))).unwrap();
        assert_eq!(s.layers[i - 1].id, b);
        assert!(matches!(s.layers[i + 1].kind, Kind::Text(_)));
        let l = &s.layers[i];
        assert!((l.start - 1.85).abs() < 1e-6 && (l.end - 3.15).abs() < 1e-6 && l.name == "Feu");
        assert_eq!(d.sel, Some(l.id));
        // Son bruitage tombe sur la coupe.
        assert!((d.sound_on(h).unwrap().struck().unwrap() - 2.5).abs() < 1e-6);
        // Une autre, posée au même endroit, prend sa place, et son bruitage aussi.
        d.join(TransitionKind::Glitch, Joint::Cut(2.5), true);
        assert_eq!((passes(&d).len(), d.project.sounds.len()), (1, 1));
        assert_eq!((passes(&d)[0].name.as_str(), d.project.sounds[0].name.as_str()), ("Glitch", "Glitch"));
        // Tout près du début, elle est plus courte plutôt que décalée.
        d.join(TransitionKind::Fire, Joint::Cut(0.3), false);
        let l = passes(&d).into_iter().find(|l| l.start < 0.1).unwrap();
        assert!(l.start.abs() < 1e-6 && (l.end - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_chosen_sound_is_never_replaced() {
        let (mut d, ..) = doc();
        let h = d.join(TransitionKind::Fire, Joint::Scenes(0), true);
        assert_eq!(d.project.scenes[0].transition.kind, TransitionKind::Fire);
        assert_eq!(d.sound_on(h).unwrap().name, "Feu");
        d.join(TransitionKind::Fade, Joint::Scenes(0), true);
        assert!(d.project.sounds.is_empty());
        let (a, hit) = cue::ready(Sfx::Ding);
        d.add_cue(a, hit, Some(h), 0.0);
        d.join(TransitionKind::Tear, Joint::Scenes(0), true);
        assert_eq!(d.project.sounds.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Ding"]);
        d.hush(h, TransitionKind::Tear, false);
        assert!(d.project.sounds.is_empty());
        d.hush(h, TransitionKind::Tear, true);
        assert_eq!(d.sound_on(h).unwrap().name, "Papier déchiré");
        // Sans bruitage demandé, rien ne s'ajoute.
        d.hush(h, TransitionKind::Tear, false);
        d.join(TransitionKind::Fire, Joint::Scenes(0), false);
        assert!(d.project.sounds.is_empty());
    }

    #[test]
    fn a_transition_follows_its_cut_and_undo_brings_both_back() {
        let (mut d, a, b) = doc();
        d.join(TransitionKind::Fire, Joint::Cut(2.5), true);
        d.commit();
        let at = |d: &Doc| mid(passes(d)[0]);
        d.sel = Some(a);
        // Le geste avance image par image, sans dérive.
        for t in [2.4, 2.2, 2.0] {
            d.scene_mut().layer_mut(a).unwrap().end = t;
            d.scene_mut().layer_mut(b).unwrap().start = t;
            d.tidy();
            assert!((at(&d) - t).abs() < 1e-6);
        }
        assert!((d.project.sounds[0].struck().unwrap() - 2.0).abs() < 1e-6);
        d.commit();
        d.undo();
        assert!((at(&d) - 2.5).abs() < 1e-6);
        // Déplacée elle-même, elle reste où on la met.
        let id = passes(&d)[0].id;
        d.sel = Some(id);
        let l = d.layer_mut().unwrap();
        (l.start, l.end) = (3.0, 4.0);
        d.tidy();
        d.commit();
        assert_eq!(at(&d), 3.5);
        d.sel = Some(b);
        d.scene_mut().layer_mut(b).unwrap().start = 2.0;
        d.tidy();
        assert_eq!(at(&d), 3.5);
    }

    #[test]
    fn a_transition_takes_no_effect_and_stays_whole() {
        let (mut d, ..) = doc();
        d.join(TransitionKind::Fire, Joint::Cut(2.5), false);
        let id = d.sel.unwrap();
        let before = d.layer().unwrap().clone();
        assert!(d.apply(id, Drag::Effect(Effect::Shadow), 0.0).unwrap().contains("transition"));
        d.split(2.5);
        assert_eq!((d.layer(), passes(&d).len()), (Some(&before), 1));
        // Rogner un côté rapproche aussi l'autre : la coupe reste au milieu.
        d.trim(motion_core::captions::Edge::Start, 2.1);
        let l = d.layer().unwrap();
        assert!((l.start - 2.1).abs() < 1e-6 && (l.end - 2.9).abs() < 1e-6);
        d.trim(motion_core::captions::Edge::End, 3.0);
        let l = d.layer().unwrap();
        assert!((l.start - 2.0).abs() < 1e-6 && (l.end - 3.0).abs() < 1e-6);
        // Une scène plus longue ne l'étire pas.
        d.scene_mut().layers.iter_mut().find(|l| l.id == id).unwrap().end = 6.0;
        d.scene_mut().set_duration(8.0);
        assert_eq!(d.layer().unwrap().end, 6.0);
    }

    #[test]
    fn a_camera_still_spreads_the_layers_of_a_scene_with_a_transition() {
        let (mut d, ..) = doc();
        d.join(TransitionKind::Fire, Joint::Cut(2.5), false);
        d.film(Some(Move::ALL[0].0)).unwrap();
        assert!(d.scene().layers.iter().any(|l| l.away != 0.0));
        let l = passes(&d)[0];
        assert!(l.still && l.away == 0.0);
    }
}
