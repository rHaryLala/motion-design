//! Poser une transition : un calque sur la coupe entre deux clips.

use motion_core::Within;
use crate::doc::Doc;
use motion_core::*;

/// Deux instants plus proches que ça sont le même.
const SAME: f64 = 0.02;
/// Une coupe à moins de ça du bord de la vidéo n'en est pas une.
const EDGE: f64 = 0.1;

/// Les plans dont cette transition recouvre la coupe.
pub(crate) fn sides<'a>(s: &'a Scene, pass: &Layer) -> impl Iterator<Item = &'a Layer> {
    let cut = pass.seam();
    s.layers.iter().filter(move |l| is_shot(l) && ((l.start - cut).abs() < 0.02 || (l.end - cut).abs() < 0.02))
}

/// Image, vidéo, décor ou fond : ce dont le début ou la fin fait un changement de plan.
pub(crate) fn is_shot(l: &Layer) -> bool {
    l.visible && matches!(l.kind, Kind::Image(_) | Kind::Decor(_) | Kind::Ground)
}

/// Un plan, et pas une vignette posée dans un coin : même debout dans une vidéo couchée, il tient de la place.
fn full(p: &Project, l: &Layer) -> bool {
    if matches!(l.kind, Kind::Ground) {
        return true;
    }
    let t = l.rest_time() - l.start;
    let b = scene::content_area(l, t).mapped(&scene::layer_proj(p, l, t));
    let (w, h) = (p.width as f32, p.height as f32);
    (b.x1.min(w) - b.x0.max(0.0)).max(0.0) * (b.y1.min(h) - b.y0.max(0.0)).max(0.0) >= w * h * 0.25
}

/// Vrai si ce calque commence ou finit à cet instant.
fn turns(l: &Layer, t: f64) -> bool {
    !l.is_tool() && ((l.start - t).abs() < SAME || (l.end - t).abs() < SAME)
}

/// Donne une durée à un calque de transition, sans bouger la coupe : au milieu, ou à la fin pour celles d'un modèle.
pub fn spread(l: &mut Layer, long: f64, film: f64) {
    let t = l.seam();
    let least = *PASSAGE.start() as f64;
    if matches!(&l.kind, Kind::Pass(p) if p.late) {
        l.start = t - long.min(t).max(least);
        return;
    }
    let half = (long / 2.0).min(t).min(film - t).max(least / 2.0);
    (l.start, l.end) = (t - half, t + half);
}

impl Doc {
    /// Les coupes de la vidéo, dans l'ordre.
    pub fn inner_cuts(&self) -> Vec<f64> {
        let s = self.scene();
        let mut all: Vec<f64> = s.layers.iter().filter(|l| is_shot(l)).flat_map(|l| [l.start, l.end]).collect();
        all.retain(|t| (EDGE..=s.duration - EDGE).contains(t));
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < SAME);
        all
    }

    /// La coupe la plus proche de cet instant. À égalité, la suivante.
    pub fn near_cut(&self, t: f64) -> Option<f64> {
        self.inner_cuts().into_iter().rev().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
    }

    /// Pose une transition sur la coupe à l'instant `t`, ou change celle qui y est déjà. `heard` : avec son bruitage.
    pub fn join(&mut self, kind: TransitionKind, t: f64, heard: bool) -> Hook {
        let mut new = Transition::of(kind);
        let long = self.scene().duration;
        let old = self.scene().layers.iter().position(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked && (l.seam() - t).abs() < 0.15);
        let (id, was) = match old {
            Some(i) => {
                let l = &mut self.scene_mut().layers[i];
                let Kind::Pass(p) = &mut l.kind else { unreachable!() };
                new.late = p.late;
                let was = std::mem::replace(p, new.clone()).kind;
                if l.name == was.label() {
                    l.name = kind.label().into();
                }
                (l.id, Some(was))
            }
            None => {
                let id = self.project.new_id();
                let l = Layer::new(id, kind.label(), Kind::Pass(new.clone()), t, t);
                // Au-dessus de tout ce qui change à cette coupe, et des plans qui la cachent. Sous les titres qui durent.
                let (p, s) = (&self.project, self.scene());
                let hides = |l: &Layer| is_shot(l) && l.active_at(t) && full(p, l);
                let top = s.layers.iter().rposition(|l| turns(l, t) || hides(l)).or_else(|| s.layers.iter().rposition(|l| is_shot(l) && l.active_at(t)));
                let slot = top.map_or(s.layers.len(), |i| i + 1);
                self.scene_mut().layers.insert(slot, l);
                (id, None)
            }
        };
        let l = self.scene_mut().layer_mut(id).unwrap();
        spread(l, new.dur as f64, long);
        l.still = true;
        self.sel = Some(id);
        let hook = Hook::Enter(id);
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
        let own = |name: &str| was.and_then(TransitionKind::sound).is_some_and(|s| s.label() == name || s.former() == Some(name));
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
        // Une suite d'écrans qu'on range place elle-même ses transitions.
        let ranged: Vec<f64> = if now.series == before.series { Vec::new() } else {
            before.series.iter().flat_map(|s| &s.screens).filter_map(|c| before.screen_span(c)).flat_map(|(a, b)| [a, b]).collect()
        };
        let (Some(s), Some(old)) = (now.scenes.first_mut(), before.scenes.first()) else { return };
        let edges = |l: &Layer| [l.start, l.end];
        let mut moves = Vec::new();
        for p in old.layers.iter().filter(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked && !own.contains(&l.id)) {
            let t = p.seam();
            if ranged.iter().any(|r| (r - t).abs() < SAME) {
                continue;
            }
            let by = old.layers.iter().filter(|l| is_shot(l)).find_map(|l| {
                let now = edges(s.layer(l.id)?);
                let then = edges(l);
                (0..2).find(|i| (then[*i] - t).abs() < SAME && (now[*i] - then[*i]).abs() > 1e-6).map(|i| now[i] - then[i])
            });
            moves.extend(by.map(|d| (p.id, t + d, p.len())));
        }
        let long = s.layers.iter().filter(|l| !l.is_tool()).map(|l| l.end).fold(0.0, f64::max);
        for (id, t, len) in moves {
            if let Some(l) = s.layer_mut(id) {
                let t = t.within(0.0, long);
                (l.start, l.end) = (t, t);
                spread(l, len, long);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Drag, Effect, Element, Media};

    /// Deux photos l'une après l'autre, un titre par-dessus.
    fn doc() -> (Doc, u64, u64) {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let mut photo = |from: f64, to: f64| {
            let id = d.import(Media::Image(templates::sample()), None, None, 0.0);
            let l = d.scene_mut().layer_mut(id).unwrap();
            (l.start, l.end, l.track) = (from, to, Some(0));
            id
        };
        let (a, b) = (photo(0.0, 2.5), photo(2.5, 6.0));
        let id = d.insert(Element::Title, None, 0.0);
        let l = d.scene_mut().layer_mut(id).unwrap();
        (l.start, l.end) = (0.0, 6.0);
        d.tidy();
        d.commit();
        (d, a, b)
    }

    fn passes(d: &Doc) -> Vec<&Layer> {
        d.scene().layers.iter().filter(|l| matches!(l.kind, Kind::Pass(_))).collect()
    }

    fn row(d: &Doc, id: u64) -> usize {
        crate::track::places(&d.project).iter().find(|o| o.id == id).unwrap().row
    }

    #[test]
    fn a_transition_goes_to_the_nearest_cut() {
        let (mut d, _, b) = doc();
        assert_eq!((d.inner_cuts(), d.near_cut(1.0)), (vec![2.5], Some(2.5)));
        let id = d.import(Media::Image(templates::sample()), None, None, 0.0);
        d.lay_clip(id, 6.0, Some(0));
        d.tidy();
        assert_eq!((d.inner_cuts(), d.near_cut(5.0)), (vec![2.5, 6.0], Some(6.0)));
        // Un fond fait aussi un plan.
        d.scene_mut().layers.clear();
        assert_eq!(d.near_cut(1.0), None);
        for t in [0.0, 5.0] {
            let id = d.insert(Element::Ground, None, 0.0);
            d.lay_clip(id, t, Some(0));
        }
        assert_eq!((d.inner_cuts(), b > 0), (vec![5.0], true));
    }

    #[test]
    fn a_transition_sits_on_its_cut_above_the_shots_and_below_the_titles() {
        for kind in [TransitionKind::Fire, TransitionKind::Fade, TransitionKind::Whip] {
            let (mut d, _, b) = doc();
            d.join(kind, 2.5, true);
            let s = d.scene();
            let i = s.layers.iter().position(|l| matches!(l.kind, Kind::Pass(_))).unwrap();
            assert_eq!(s.layers[i - 1].id, b);
            assert!(matches!(s.layers[i + 1].kind, Kind::Text(_)));
            assert_eq!((s.layers[i].seam(), row(&d, s.layers[i].id)), (2.5, 1));
        }
        let (mut d, ..) = doc();
        let h = d.join(TransitionKind::Fire, 2.5, true);
        let l = passes(&d)[0];
        assert!((l.start - 1.85).abs() < 1e-6 && (l.end - 3.15).abs() < 1e-6 && l.name == "Feu");
        assert_eq!(d.sel, Some(l.id));
        // Son bruitage tombe sur la coupe.
        assert!((d.sound_on(h).unwrap().struck().unwrap() - 2.5).abs() < 1e-6);
        // Une autre, posée au même endroit, prend sa place, et son bruitage aussi.
        d.join(TransitionKind::Glitch, 2.5, true);
        assert_eq!((passes(&d).len(), d.project.sounds.len()), (1, 1));
        assert_eq!((passes(&d)[0].name.as_str(), d.project.sounds[0].name.as_str()), ("Glitch", Sfx::Glitch.label()));
        // Tout près du début, elle est plus courte plutôt que décalée.
        d.join(TransitionKind::Fire, 0.3, false);
        let l = passes(&d).into_iter().find(|l| l.start < 0.1).unwrap();
        assert!(l.start.abs() < 1e-6 && (l.end - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_title_that_changes_with_the_shot_goes_through_the_transition() {
        let (mut d, ..) = doc();
        let id = d.insert(Element::Text, None, 0.0);
        let l = d.scene_mut().layer_mut(id).unwrap();
        (l.start, l.end) = (2.5, 4.0);
        d.join(TransitionKind::Fade, 2.5, false);
        assert!(row(&d, id) < row(&d, d.sel.unwrap()));
    }

    #[test]
    fn a_transition_can_be_moved_above_a_video() {
        let (mut d, a, b) = doc();
        let c = d.import(Media::Image(templates::sample()), None, None, 0.0);
        d.put_clip(c, 0.0, Some(3));
        d.join(TransitionKind::Roll, 2.5, false);
        let pass = d.sel.unwrap();
        d.commit();
        assert!(row(&d, pass) > row(&d, a).max(row(&d, b)));
        let start = d.project.layer(pass).unwrap().start;
        d.move_clip(pass, start, Some(7));
        assert_eq!((row(&d, pass), d.project.layer(pass).unwrap().start), (7, start));
    }

    #[test]
    fn a_chosen_sound_is_never_replaced() {
        let (mut d, ..) = doc();
        let h = d.join(TransitionKind::Fire, 2.5, true);
        assert_eq!(d.sound_on(h).unwrap().name, "Feu");
        d.join(TransitionKind::Fade, 2.5, true);
        assert!(d.project.sounds.is_empty());
        let (a, hit) = cue::ready(Sfx::Ding);
        d.add_cue(a, hit, Some(h), 0.0);
        d.join(TransitionKind::Tear, 2.5, true);
        assert_eq!(d.project.sounds.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), [Sfx::Ding.label()]);
        d.hush(h, TransitionKind::Tear, false);
        assert!(d.project.sounds.is_empty());
        d.hush(h, TransitionKind::Tear, true);
        assert_eq!(d.sound_on(h).unwrap().name, Sfx::Tear.label());
        // Un projet d'avant garde les anciens sons : celui de sa transition change encore avec elle.
        d.project.sounds[0].name = "Papier déchiré".into();
        d.join(TransitionKind::Glitch, 2.5, true);
        assert_eq!(d.project.sounds.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), [Sfx::Glitch.label()]);
        // Sans bruitage demandé, rien ne s'ajoute.
        d.hush(h, TransitionKind::Tear, false);
        d.join(TransitionKind::Fire, 2.5, false);
        assert!(d.project.sounds.is_empty());
    }

    #[test]
    fn a_transition_follows_its_cut_and_undo_brings_both_back() {
        for late in [false, true] {
            let (mut d, a, b) = doc();
            let id = { d.join(TransitionKind::Fire, 2.5, true); d.sel.unwrap() };
            if late {
                let l = d.layer_mut().unwrap();
                l.end = 2.5;
                let Kind::Pass(p) = &mut l.kind else { panic!() };
                p.late = true;
                d.tidy();
            }
            d.commit();
            let at = |d: &Doc| d.project.layer(id).unwrap().seam();
            let long = d.project.layer(id).unwrap().len();
            d.sel = Some(a);
            // Le geste avance image par image, sans dérive.
            for t in [2.4, 2.2, 2.0] {
                d.scene_mut().layer_mut(a).unwrap().end = t;
                d.scene_mut().layer_mut(b).unwrap().start = t;
                d.tidy();
                assert!((at(&d) - t).abs() < 1e-6 && (d.project.layer(id).unwrap().len() - long).abs() < 1e-6);
            }
            // Le bruitage frappe au milieu de la transition.
            let want = if late { 2.0 - long / 2.0 } else { 2.0 };
            assert!((d.project.sounds[0].struck().unwrap() - want).abs() < 1e-6, "{late} {:?}", d.project.sounds[0].struck());
            d.commit();
            d.undo();
            assert!((at(&d) - 2.5).abs() < 1e-6);
            // Déplacée elle-même, elle reste où on la met.
            d.sel = Some(id);
            let l = d.layer_mut().unwrap();
            (l.start, l.end) = (3.0, 4.0);
            d.tidy();
            d.commit();
            let here = at(&d);
            d.sel = Some(b);
            d.scene_mut().layer_mut(b).unwrap().start = 2.0;
            d.tidy();
            assert_eq!(at(&d), here);
        }
    }

    #[test]
    fn a_transition_takes_no_effect_and_stays_whole() {
        let (mut d, ..) = doc();
        d.join(TransitionKind::Fire, 2.5, false);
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
    }

    #[test]
    fn a_camera_still_spreads_the_layers_under_a_transition() {
        let (mut d, ..) = doc();
        d.join(TransitionKind::Fire, 2.5, false);
        d.sel = None;
        d.film(Some(Move::ALL[0].0)).unwrap();
        assert!(d.scene().layers.iter().any(|l| l.away != 0.0));
        let l = passes(&d)[0];
        assert!(l.still && l.away == 0.0);
    }
}
