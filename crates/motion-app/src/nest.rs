//! Fusionner des calques en un bloc, l'ouvrir pour changer ce qu'il contient, et le défaire.
//!
//! Un bloc ouvert prend la place du film : la timeline, l'image et les réglages ne montrent plus que lui. Refermé, il
//! rend ce qu'on y a changé, en une seule étape d'annulation.

use motion_core::Within;
use crate::app::App;
use crate::doc::Doc;
use crate::many::With;
use motion_core::{Hook, Kind, Layer, Project, Sound, WHOLE, follow};
use std::borrow::Cow;

/// Le film qu'on a quitté en ouvrant un bloc.
pub(crate) struct Outer {
    /// Le bloc ouvert.
    id: u64,
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    scene: usize,
    with: With,
    /// Son contenu, tel qu'à l'ouverture.
    seen: Project,
}

impl Outer {
    pub(crate) fn steps(&mut self) -> impl Iterator<Item = &mut Project> {
        self.undo.iter_mut().chain(&mut self.redo).chain([&mut self.project, &mut self.seen])
    }
}

/// Pourquoi rien n'a été fusionné.
pub const FEW: &str = "Choisis d'abord plusieurs calques : clique dessus en tenant Maj, ou tire un cadre autour";

impl Doc {
    // ------------------------------------------------------------ fusionner

    /// Calques qui seraient fusionnés.
    fn mergeable(&self) -> Vec<u64> {
        let free = |id: &u64| self.project.layer(*id).is_some_and(|l| !l.locked);
        self.with_passes(self.chosen().into_iter().filter(free).collect())
    }

    pub fn can_merge(&self) -> bool {
        self.mergeable().len() > 1
    }

    /// Fusionne les calques choisis en un seul bloc, à la place du plus haut. Les sons et les sous-titres choisis avec
    /// eux lui sont liés.
    pub fn merge(&mut self) -> Result<u64, &'static str> {
        let ids = self.mergeable();
        if ids.len() < 2 {
            return Err(FEW);
        }
        let rest: Vec<u64> = self.chosen().into_iter().filter(|id| self.project.layer(*id).is_none()).collect();
        let mut parts: Vec<usize> = ids.iter().filter_map(|id| self.project.part_of(*id)).collect();
        parts.sort();
        parts.dedup();
        // Ceux qui restent ne tombent pas dans le vide.
        for i in &parts {
            self.scene = *i;
            self.keep_rows();
        }
        if parts.len() > 1 {
            // Pris dans plusieurs scènes, ils vont ensemble là où tout le film passe, derrière ce qui y est déjà.
            for from in parts.into_iter().rev().filter(|i| *i != WHOLE) {
                let own: Vec<u64> = ids.iter().copied().filter(|id| self.project.part_of(*id) == Some(from)).collect();
                self.shift_parts(&own, from, WHOLE);
                self.project.whole_mut().layers.rotate_right(own.len());
            }
        }
        let id = self.project.merge(&ids).ok_or(FEW)?;
        if !rest.is_empty() {
            self.project.link(&[&[id], &rest[..]].concat());
        }
        self.project.place_cues();
        self.sel = Some(id);
        self.choose(Some(id));
        Ok(id)
    }

    /// Les blocs parmi ce qui est choisi.
    pub fn blocks(&self) -> Vec<u64> {
        let block = |id: &u64| self.project.layer(*id).is_some_and(|l| !l.locked && l.block().is_some());
        self.chosen().into_iter().filter(block).collect()
    }

    /// Défait les blocs choisis. Vrai si l'un d'eux avait des effets ou des animations, perdus avec lui.
    pub fn unmerge(&mut self) -> Option<bool> {
        let list = self.blocks();
        let rest: Vec<u64> = self.chosen().into_iter().filter(|id| !list.contains(id)).collect();
        let mut free: Vec<u64> = Vec::new();
        let mut lost = false;
        for id in &list {
            lost |= self.project.layer(*id).is_some_and(dressed);
            free.extend(self.project.unmerge(*id)?);
        }
        if list.is_empty() {
            return None;
        }
        self.project.place_cues();
        self.sel = None;
        free.extend(rest);
        self.choose_many(free);
        Some(lost)
    }

    /// Ces calques et tout ce qu'ils contiennent.
    pub(crate) fn deep(&self, ids: &[u64]) -> Vec<u64> {
        let mut all: Vec<&Layer> = Vec::new();
        ids.iter().filter_map(|id| self.project.layer(*id)).for_each(|l| l.deep(&mut all));
        all.into_iter().map(|l| l.id).collect()
    }

    /// Donne de nouveaux numéros à la seconde moitié d'un bloc coupé à l'instant `at` de la vidéo. Rend les paires
    /// (ancien, nouveau). `late` : les bruitages qui tombent après la coupe, à accrocher à ses copies.
    pub(crate) fn part_ways(&mut self, half: &mut Layer, late: &[u64]) {
        let pairs = half.renumber(&mut || self.project.new_id());
        follow::remap(half, &pairs);
        let new = |id: u64| pairs.iter().find(|p| p.0 == id).map_or(id, |p| p.1);
        for s in self.project.sounds.iter_mut().filter(|s| late.contains(&s.id)) {
            let Some(c) = &mut s.cue else { continue };
            c.on = c.on.map(|h| match h {
                Hook::Enter(id) => Hook::Enter(new(id)),
                Hook::Exit(id) => Hook::Exit(new(id)),
                h => h,
            });
        }
        self.project.copy_links(&pairs[1..]);
    }

    /// Bruitages attachés à ce que contient ce bloc, et qui tombent à l'instant `at` de la vidéo ou plus tard.
    pub(crate) fn late_cues(&self, id: u64, at: f64) -> Vec<u64> {
        let own = &self.deep(&[id]);
        let hooked = |s: &&Sound| {
            let on = s.cue.and_then(|c| c.on);
            let member = on.and_then(|h| h.layer()).is_some_and(|m| m != id && own.contains(&m));
            member && on.and_then(|h| self.project.moment(h)).is_some_and(|t| t >= at - 1e-6)
        };
        self.project.sounds.iter().filter(hooked).map(|s| s.id).collect()
    }

    // ------------------------------------------------------------ ouvrir

    /// Vrai si c'est l'intérieur d'un bloc qu'on voit.
    pub fn inside(&self) -> bool {
        !self.outer.is_empty()
    }

    /// Noms des blocs ouverts, l'un dans l'autre.
    pub fn trail(&self) -> Vec<String> {
        self.outer.iter().map(|o| o.project.layer(o.id).map_or(String::new(), |l| l.name.clone())).collect()
    }

    /// Ouvre un bloc : le document ne montre plus que son contenu. Rend l'instant de la vidéo où il commence.
    pub fn open_block(&mut self, id: u64) -> Option<f64> {
        self.settle_captions();
        self.commit();
        let zero = self.zero(id)?;
        let inner = self.project.inside(id)?;
        let clean = !self.dirty();
        let project = std::mem::replace(&mut self.project, inner);
        let (scene, with) = (self.scene, std::mem::take(&mut self.with));
        (self.scene, self.sel) = (0, None);
        self.tidy();
        self.absorb();
        let (undo, redo) = self.swap_history((Vec::new(), Vec::new()));
        self.outer.push(Outer { id, project, undo, redo, scene, with, seen: self.project.clone() });
        self.kept = clean.then(|| self.project.clone());
        Some(zero)
    }

    /// Referme le bloc ouvert et y remet ce qu'on a changé. Rend l'instant de la vidéo où il commence.
    pub fn close_block(&mut self) -> Option<f64> {
        if !self.inside() {
            return None;
        }
        self.commit();
        let clean = !self.dirty();
        let o = self.outer.pop()?;
        let inner = std::mem::replace(&mut self.project, o.project);
        self.absorb();
        self.swap_history((o.undo, o.redo));
        (self.scene, self.sel, self.with) = (o.scene, Some(o.id), o.with);
        if inner != o.seen {
            self.project.put_back(o.id, &inner);
        }
        self.tidy();
        self.commit();
        self.kept = (clean && self.inside()).then(|| self.project.clone());
        if clean && !self.inside() {
            self.settle_saved();
        }
        self.zero(o.id).or(Some(0.0))
    }

    /// Instant de la vidéo où commence le contenu d'un bloc.
    fn zero(&self, id: u64) -> Option<f64> {
        let l = self.project.layer(id)?;
        Some(self.project.scene_start(self.project.part_of(id)?) + l.start - l.block()?.from)
    }

    /// Le film entier, avec ce qu'on est en train de changer dans un bloc ouvert.
    pub fn full(&self) -> Cow<'_, Project> {
        let mut p = Cow::Borrowed(&self.project);
        for o in self.outer.iter().rev() {
            p = if *p == o.seen {
                Cow::Borrowed(&o.project)
            } else {
                let mut out = o.project.clone();
                out.put_back(o.id, &p);
                Cow::Owned(out)
            };
        }
        p
    }
}

/// Vrai si ce bloc a une allure que ses calques ne peuvent pas reprendre.
fn dressed(l: &Layer) -> bool {
    let Kind::Block(b) = &l.kind else { return false };
    let mut plain = l.clone();
    (plain.pos, plain.scale, plain.rot, plain.opacity) = (b.pivot.into(), motion_core::vec2(1.0, 1.0).into(), 0.0.into(), 1.0.into());
    let moving = l.pos.animated() || l.scale.animated() || l.rot.animated() || l.opacity.animated();
    moving || !plain.is_loose()
}

impl App {
    /// Fusionne ce qui est choisi.
    pub fn merge(&mut self) {
        match self.doc.merge() {
            Ok(_) => self.say("Fusionnés en un seul bloc. Double-clique dessus pour l'ouvrir."),
            Err(why) => self.fail(why),
        }
    }

    pub fn unmerge(&mut self) {
        match self.doc.unmerge() {
            None => self.fail("Choisis d'abord un bloc : des calques fusionnés"),
            Some(true) => self.say("Défusionnés. Les effets et les animations du bloc s'en vont avec lui."),
            Some(false) => self.say("Défusionnés : chaque calque retrouve sa piste"),
        }
    }

    /// Montre l'intérieur d'un bloc, au même instant de la vidéo.
    pub fn open_block(&mut self, id: u64) {
        let Some(l) = self.doc.project.layer(id).filter(|l| l.block().is_some()) else { return };
        if l.locked {
            return self.fail("Ce bloc est verrouillé");
        }
        let (from, len) = (l.block().map_or(0.0, |b| b.from), l.len());
        self.play = None;
        self.player.hush();
        let Some(zero) = self.doc.open_block(id) else { return };
        self.views.push(std::mem::take(&mut self.timeline));
        self.new_ground();
        // Hors du bloc, on va là où tout est en place.
        let (here, last) = (self.time - zero, (from + len - self.frame_len()).max(from));
        let to = if (from..=from + len).contains(&here) { here } else { crate::app::pose(self.doc.scene()) };
        self.seek(to.within(from, last));
        self.land();
    }

    /// Revient dans ce qui contient le bloc ouvert, au même instant de la vidéo. Rend le décalage du temps.
    pub fn close_block(&mut self) -> f64 {
        self.play = None;
        let Some(zero) = self.doc.close_block() else { return 0.0 };
        self.player.hush();
        self.timeline = self.views.pop().unwrap_or_default();
        self.new_ground();
        self.seek(self.time + zero);
        zero
    }

    /// Revient au film entier : ce qu'on demande le concerne tout entier. Rend le décalage du temps.
    pub fn outside(&mut self) -> f64 {
        let mut by = 0.0;
        while self.doc.inside() {
            by += self.close_block();
        }
        by
    }

    /// Ce qu'on voit vient de changer du tout au tout.
    fn new_ground(&mut self) {
        self.stage = Default::default();
        self.forget_seen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Element;
    use motion_core::{cue::ready, sfx::Sfx};
    use motion_core::render::{Options, render};
    use motion_core::{Aspect, ShapeKind};

    /// Trois formes, une seconde après l'autre, et un bruitage attaché à la deuxième.
    fn doc() -> (Doc, [u64; 3], u64) {
        let mut d = Doc::new(Project::blank(Aspect::Wide), None);
        d.project.scenes[0].duration = 12.0;
        let ids = [0.0, 1.0, 2.0].map(|t| {
            let id = d.insert(Element::Shape(ShapeKind::Rect), Some(motion_core::vec2(500.0 + 200.0 * t as f32, 500.0)), t);
            d.scene_mut().layer_mut(id).unwrap().end = t + 4.0;
            id
        });
        let (a, hit) = ready(Sfx::ALL[0]);
        let cue = d.add_cue(a, hit, Some(Hook::Enter(ids[1])), 0.0);
        d.sel = None;
        d.tidy();
        d.commit();
        d.mark_saved("x.motion".into());
        (d, ids, cue)
    }

    fn at(p: &Project, t: f64) -> Vec<u8> {
        render(p, t, &Options::fit(p, 320)).data().to_vec()
    }

    #[test]
    fn chosen_layers_become_one_clip_and_come_back() {
        let (mut d, ids, cue) = doc();
        let old = d.project.clone();
        d.choose(Some(ids[0]));
        assert_eq!((d.merge(), d.can_merge()), (Err(FEW), false));
        d.choose_many(vec![ids[1], ids[2], cue]);
        let id = d.merge().unwrap();
        assert_eq!((d.scene().layers.len(), d.sel, d.project.linked(cue)), (2, Some(id), &[id, cue][..]));
        [0.5, 1.5, 3.0, 5.5].iter().for_each(|t| assert!(at(&d.project, *t) == at(&old, *t), "à {t}"));
        assert!(d.commit());
        assert_eq!((d.unmerge(), d.chosen()), (Some(false), vec![ids[1], ids[2], cue]));
        [0.5, 1.5, 3.0, 5.5].iter().for_each(|t| assert!(at(&d.project, *t) == at(&old, *t), "à {t}"));
        d.undo();
        d.undo();
        assert_eq!(d.project, old);
        assert_eq!(d.unmerge(), None);
    }

    #[test]
    fn layers_of_two_scenes_merge_across_the_cut() {
        let (mut d, ids, _) = doc();
        d.add_scene(1);
        let far = d.insert(Element::Shape(ShapeKind::Ellipse), None, 0.0);
        let long = d.project.duration();
        d.commit();
        let old = d.project.clone();
        d.choose_many(vec![ids[2], far]);
        let id = d.merge().unwrap();
        assert_eq!((d.project.part_of(id), d.project.duration()), (Some(WHOLE), long));
        [1.5, 3.0, 5.5, 13.0].iter().for_each(|t| assert!(at(&d.project, *t) == at(&old, *t), "à {t}"));
    }

    #[test]
    fn an_opened_block_is_changed_in_one_step() {
        let (mut d, ids, cue) = doc();
        d.choose_many(vec![ids[1], ids[2]]);
        let id = d.merge().unwrap();
        d.commit();
        d.mark_saved("x.motion".into());
        let old = d.project.clone();
        assert_eq!((d.open_block(id), d.inside(), d.trail()), (Some(1.0), true, vec!["Bloc 1".to_string()]));
        assert_eq!((d.scene().layers.len(), d.project.duration(), d.can_undo(), d.dirty()), (2, 5.0, false, false));
        assert_eq!(*d.full(), old);
        // Refermé sans rien changer, il ne s'est rien passé.
        d.close_block();
        assert_eq!((&d.project == &old, d.dirty(), d.sel), (true, false, Some(id)));
        d.open_block(id);
        d.scene_mut().layer_mut(ids[1]).unwrap().start = 0.5;
        d.commit();
        d.scene_mut().layer_mut(ids[2]).unwrap().pos.v.y = 200.0;
        d.commit();
        assert!(d.can_undo() && d.dirty());
        let full = d.full().into_owned();
        assert_eq!(full.find(ids[2]).unwrap().pos.v.y, 200.0);
        assert_eq!(d.close_block(), Some(1.0));
        let struck = d.project.sounds.iter().find(|s| s.id == cue).unwrap().struck().unwrap();
        assert!(d.project == full && !d.inside() && (struck - 1.5).abs() < 1e-6, "{struck}");
        d.undo();
        assert_eq!(d.project, old);
    }

    #[test]
    fn saving_inside_a_block_saves_the_whole_film() {
        let (mut d, ids, _) = doc();
        d.choose_many(vec![ids[1], ids[2]]);
        let small = d.merge().unwrap();
        d.choose_many(vec![ids[0], small]);
        let big = d.merge().unwrap();
        d.commit();
        d.open_block(big);
        d.open_block(small);
        assert_eq!(d.trail(), ["Bloc 2", "Bloc 1"]);
        d.scene_mut().layer_mut(ids[2]).unwrap().pos.v.y = 200.0;
        assert!(d.dirty());
        d.mark_saved("x.motion".into());
        assert!(!d.dirty());
        assert_eq!(d.full().find(ids[2]).unwrap().pos.v.y, 200.0);
        d.close_block();
        assert!(!d.dirty() && d.inside());
        d.close_block();
        assert!(!d.dirty() && !d.inside());
        assert_eq!(d.project.find(ids[2]).unwrap().pos.v.y, 200.0);
    }

    #[test]
    fn a_film_can_be_resized_and_recoloured_with_its_blocks() {
        let (mut d, ids, _) = doc();
        let mut plain = d.project.clone();
        d.choose_many(vec![ids[1], ids[2]]);
        d.merge().unwrap();
        for p in [&mut plain, &mut d.project] {
            p.set_size(1080, 1920);
        }
        [1.5, 3.0, 5.5].iter().for_each(|t| assert!(at(&d.project, *t) == at(&plain, *t), "à {t}"));
    }

    #[test]
    fn a_block_is_copied_with_new_numbers_for_all_it_holds() {
        let (mut d, ids, _) = doc();
        d.choose_many(vec![ids[1], ids[2]]);
        let id = d.merge().unwrap();
        d.commit();
        let alone = |d: &Doc| {
            let mut all: Vec<u64> = d.project.every().iter().map(|l| l.id).collect();
            let n = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), n);
            n
        };
        assert_eq!((alone(&d), d.project.sounds.len()), (4, 1));
        d.duplicate();
        assert_eq!((alone(&d), d.project.sounds.len()), (7, 2));
        d.copy(0.0);
        d.paste(8.0);
        assert_eq!((alone(&d), d.project.sounds.len()), (10, 3));
        d.choose_many(vec![ids[0], id]);
        d.double(true);
        assert_eq!((alone(&d), d.project.sounds.len()), (14, 4));
    }

    #[test]
    fn a_block_is_cut_in_two_halves_that_live_apart() {
        let (mut d, ids, cue) = doc();
        // Son bruitage tombe quand la troisième arrive, après la coupe.
        d.hook(cue, Some(Hook::Enter(ids[2])));
        d.choose_many(vec![ids[1], ids[2]]);
        let id = d.merge().unwrap();
        d.commit();
        let old = d.project.clone();
        d.choose(Some(id));
        assert!(d.split(1.6));
        let half = d.sel.unwrap();
        assert!(half != id && d.project.sounds.len() == 1);
        [1.2, 1.8, 3.0, 5.5].iter().for_each(|t| assert!(at(&d.project, *t) == at(&old, *t), "à {t}"));
        d.commit();
        // La seconde moitié s'en va, avec le bruitage qui tombe pendant elle.
        d.move_clip(half, 5.6, None);
        d.commit();
        let s = d.project.sounds[0].struck().unwrap();
        assert!((s - 6.0).abs() < 1e-6 && !d.project.unheard(&d.project.sounds[0]), "{s}");
        // Changer l'une ne touche pas l'autre.
        d.open_block(half);
        let inner = d.scene().layers[0].id;
        d.scene_mut().layer_mut(inner).unwrap().pos.v.y = 100.0;
        d.close_block();
        assert_eq!(d.project.find(ids[1]).unwrap().pos.v.y, 500.0);
    }

    #[test]
    fn a_block_pulled_longer_lasts_longer() {
        let (mut d, ids, _) = doc();
        d.choose_many(vec![ids[1], ids[2]]);
        let id = d.merge().unwrap();
        d.commit();
        d.stretch_clip(id, motion_core::captions::Edge::End, 9.0);
        d.commit();
        assert_eq!(d.project.find(ids[2]).unwrap().end, 8.0);
        d.stretch_clip(id, motion_core::captions::Edge::Start, 0.5);
        let b = d.project.layer(id).unwrap();
        assert_eq!((b.start, b.end, b.block().unwrap().from), (0.5, 9.0, 0.0));
    }
}
