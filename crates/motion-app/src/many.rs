//! Plusieurs clips choisis à la fois : les déplacer, les copier, les couper et les supprimer ensemble, et les lier.
//!
//! `sel` reste le clip qu'on règle à droite. Les autres l'accompagnent, et s'oublient dès qu'on choisit autre chose.

use motion_core::Within;
use crate::doc::{Doc, Media};
use crate::track::{Place, places};
use motion_core::audio::MIN_SOUND;
use motion_core::captions::{Edge, Look};
use motion_core::*;
use std::sync::Arc;

/// Ce qui est choisi avec le clip `of`.
#[derive(Clone, Debug, Default)]
pub struct With {
    of: Option<u64>,
    ids: Vec<u64>,
}

/// Plusieurs clips copiés, avec les fichiers dont ils ont besoin. Leurs instants se comptent depuis le premier.
#[derive(Clone, Default)]
pub struct Bundle {
    /// Chaque calque, sa piste, et ce qu'il montre, ou ce que montre chaque calque d'un bloc.
    layers: Vec<(Layer, usize, Vec<(u64, Media)>)>,
    sounds: Vec<(Sound, Arc<Audio>)>,
    /// Numéro, texte, style, début et fin de chaque sous-titre.
    texts: Vec<(u64, String, Option<Look>, f64, f64)>,
    links: Vec<Vec<u64>>,
}

/// Deux instants plus proches que ça sont le même.
const SAME: f64 = 0.02;

/// Accompagne ce calque ou ce bruitage.
fn owner(h: Hook) -> u64 {
    match h {
        Hook::Enter(id) | Hook::Exit(id) | Hook::Scene(id) => id,
    }
}

/// Début et fin d'un clip dans cette vidéo. `piece` : le morceau d'un sous-titre dont la voix est coupée.
fn span_in(p: &Project, id: u64, piece: usize) -> Option<(f64, f64)> {
    if let Some(i) = p.part_of(id) {
        let (l, from) = (p.layer(id)?, p.scene_start(i));
        return Some((from + l.start, from + l.end));
    }
    if let Some(s) = p.sounds.iter().find(|s| s.id == id) {
        return Some((s.start, s.end().min(p.duration())));
    }
    p.subtitles().iter().find(|s| s.id == id && s.piece == piece).map(|s| (s.start, s.end))
}

impl Doc {
    // ------------------------------------------------------------ choisir

    /// Tout ce qui est choisi, en commençant par le clip qu'on règle.
    pub fn chosen(&self) -> Vec<u64> {
        let more = self.with.ids.iter().filter(|_| self.with.of == self.sel).filter(|id| Some(**id) != self.sel);
        self.sel.into_iter().chain(more.copied()).collect()
    }

    /// Vrai si ce clip est choisi, seul ou avec d'autres.
    pub fn has(&self, id: u64) -> bool {
        self.sel == Some(id) || self.with.of == self.sel && self.with.ids.contains(&id)
    }

    /// Vrai si plusieurs clips sont choisis.
    pub fn many(&self) -> bool {
        self.chosen().len() > 1
    }

    /// Vrai si on a choisi soi-même plusieurs clips : ils ne sont pas là seulement parce qu'ils sont liés.
    pub fn crowd(&self) -> bool {
        let Some(id) = self.sel else { return false };
        let with = self.project.linked(id);
        self.chosen().iter().any(|o| *o != id && !with.contains(o))
    }

    /// Ce que change un effet ou une flèche du clavier : tous les calques choisis, mais pas ceux qui ne sont que liés.
    pub fn flock(&self) -> Vec<u64> {
        let all = if self.crowd() { self.chosen() } else { self.sel.into_iter().collect() };
        all.into_iter().filter(|id| self.project.layer(*id).is_some()).collect()
    }

    /// Choisit ce clip-là, sans ceux auxquels il est lié.
    pub fn choose_only(&mut self, id: u64) {
        (self.sel, self.with) = (Some(id), With::default());
        self.enter(id);
    }

    /// Règle ce clip-là parmi ceux qui sont choisis.
    pub fn lead(&mut self, id: u64) {
        if self.has(id) {
            let ids = self.chosen();
            self.sel = Some(id);
            self.choose_many(ids);
        }
    }

    /// Choisit tous ces clips. Le premier est celui qu'on règle, sauf si l'un d'eux l'était déjà.
    pub fn choose_many(&mut self, ids: Vec<u64>) {
        let main = self.sel.filter(|id| ids.contains(id)).or(ids.first().copied());
        self.sel = main;
        main.iter().for_each(|id| self.enter(*id));
        self.with = With { of: main, ids };
    }

    /// Ces clips et tous ceux auxquels ils sont liés.
    pub fn family(&self, ids: &[u64]) -> Vec<u64> {
        let mut out: Vec<u64> = Vec::new();
        for id in ids {
            for id in [*id].iter().chain(self.project.linked(*id)) {
                if !out.contains(id) {
                    out.push(*id);
                }
            }
        }
        out
    }

    /// Ajoute un clip à ce qui est choisi, ou l'en retire. Ceux qui lui sont liés font comme lui.
    pub fn toggle(&mut self, id: u64) {
        let own = self.family(&[id]);
        let mut all = self.chosen();
        all.retain(|x| *x != crate::camera::CAMERA);
        if self.has(id) {
            all.retain(|x| !own.contains(x));
            if self.sel.is_some_and(|x| own.contains(&x)) {
                self.sel = None;
            }
        } else {
            all.retain(|x| !own.contains(x));
            all.splice(0..0, own);
            self.sel = Some(id);
        }
        self.choose_many(all);
    }

    /// Vrai si ce clip est verrouillé : un geste sur tout ce qui est choisi ne le touche pas.
    pub fn held(&self, id: u64) -> bool {
        self.project.layer(id).is_some_and(|l| l.locked) || self.is_caption(id) && self.captions_locked()
    }

    fn is_caption(&self, id: u64) -> bool {
        self.project.captions.as_ref().is_some_and(|t| t.get(id).is_some())
    }

    /// Tous les clips qu'on peut toucher, avec leur piste (rien : ce n'est pas un calque) et leur début dans la vidéo.
    fn clips(&self) -> Vec<(u64, Option<usize>, f64)> {
        let mut out: Vec<_> = places(&self.project).iter().map(|o| (o.id, Some(o.row), o.start)).collect();
        out.extend(self.project.sounds.iter().map(|s| (s.id, None, s.start)));
        let mut texts: Vec<_> = self.project.subtitles().iter().map(|s| (s.id, None, s.start)).collect();
        texts.sort_by_key(|t| t.0);
        texts.dedup_by_key(|t| t.0);
        out.extend(texts);
        out.retain(|c| !self.held(c.0));
        out
    }

    pub fn choose_all(&mut self) {
        let all = self.clips().iter().map(|c| c.0).collect();
        self.choose_many(all);
    }

    /// Choisit ce qui commence à l'instant `t` de la vidéo ou plus tard, sur cette piste ou sur toutes.
    pub fn choose_after(&mut self, t: f64, row: Option<usize>) {
        let all = self.clips().into_iter().filter(|c| c.2 > t - SAME && (row.is_none() || c.1 == row)).map(|c| c.0).collect();
        self.choose_many(all);
    }

    /// Début et fin d'un clip dans la vidéo.
    pub fn span_of(&self, id: u64) -> Option<(f64, f64)> {
        span_in(&self.project, id, if self.sel == Some(id) { self.piece } else { 0 })
    }

    /// Du premier début à la dernière fin de ces clips.
    pub fn span(&self, ids: &[u64]) -> Option<(f64, f64)> {
        ids.iter().filter_map(|id| self.span_of(*id)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Bords de tous les autres clips : là où ceux qu'on glisse s'aimantent. Une transition suit ses plans.
    pub fn edges(&self, but: &[u64]) -> Vec<f64> {
        let p = &self.project;
        let plain = |o: &&Place| p.layer(o.id).is_some_and(|l| !matches!(l.kind, Kind::Pass(_)));
        let mut out: Vec<(u64, f64, f64)> = places(p).iter().filter(plain).map(|o| (o.id, o.start, o.end)).collect();
        out.extend(p.sounds.iter().map(|s| (s.id, s.start, self.sound_end(s))));
        out.extend(p.subtitles().iter().map(|s| (s.id, s.start, s.end)));
        let cuts = (0..p.scenes.len()).map(|i| p.scene_start(i)).chain([p.duration()]);
        out.iter().filter(|o| !but.contains(&o.0)).flat_map(|o| [o.1, o.2]).chain(cuts).collect()
    }

    // ------------------------------------------------------------ déplacer

    /// Remet la vidéo comme avant le geste en cours, puis décale ces clips de `by` secondes et de `rows` pistes.
    /// `copy` : ce sont leurs copies qui partent. Renvoie le décalage obtenu.
    pub fn carry(&mut self, ids: &[u64], by: f64, rows: i32, copy: bool) -> f64 {
        self.rewind_all();
        self.sel = None;
        self.choose_many(ids.to_vec());
        if !copy {
            return self.shift(by, rows);
        }
        let own = |s: &captions::Shown| ids.contains(&s.id);
        let texts: Vec<_> = self.project.subtitles().into_iter().filter(own).collect();
        let mut pairs = self.double(false);
        let by = self.shift(by, rows);
        for s in texts {
            let look = self.project.captions.as_ref().and_then(|t| t.get(s.id)).and_then(|c| c.look.clone());
            let new = self.write_at(&s.text, look, s.start + by, s.end + by);
            pairs.extend(new.map(|id| (s.id, id)));
        }
        self.link_like(&self.project.links.clone(), &pairs);
        let main = self.sel;
        self.choose_copies(&pairs);
        main.into_iter().for_each(|id| self.lead(id));
        by
    }

    /// Choisit des copies. Ce que contient un bloc ne se choisit pas : c'est le bloc.
    fn choose_copies(&mut self, pairs: &[(u64, u64)]) {
        let inner = |id: &u64| self.project.block_of(*id).is_some();
        let all = pairs.iter().map(|p| p.1).filter(|id| !inner(id)).collect();
        self.choose_many(all);
    }

    /// Un sous-titre de plus, avec ce texte et ce style, de `a` à `b`. Rien s'il n'y a pas la place.
    fn write_at(&mut self, text: &str, look: Option<Look>, a: f64, b: f64) -> Option<u64> {
        // Les sous-titres sont ceux du film, pas d'un bloc.
        if self.inside() {
            return None;
        }
        let id = self.project.add_caption(a)?;
        self.project.write_caption(id, 0, text);
        self.project.trim_caption(id, 0, Edge::End, b);
        self.project.captions.as_mut()?.get_mut(id)?.look = look;
        Some(id)
    }

    /// Lie des copies entre elles comme l'étaient leurs modèles, d'après ces groupes.
    fn link_like(&mut self, groups: &[Vec<u64>], pairs: &[(u64, u64)]) {
        for g in groups {
            let new: Vec<u64> = pairs.iter().filter(|p| g.contains(&p.0)).map(|p| p.1).collect();
            self.project.link(&new);
        }
    }

    /// Décale ce qui est choisi. Rien ne passe avant le début de la vidéo ni sous la première piste.
    pub fn shift(&mut self, by: f64, rows: i32) -> f64 {
        let all = self.chosen();
        let ids: Vec<u64> = all.iter().copied().filter(|id| !self.held(*id)).collect();
        let Some((first, _)) = self.span(&ids) else { return 0.0 };
        let by = by.max(-first.max(0.0));
        let where_ = places(&self.project);
        let row = |id: u64| where_.iter().find(|p| p.id == id).map(|p| p.row as i32);
        let low = ids.iter().filter_map(|id| row(*id)).min().unwrap_or(0);
        let rows = rows.max(-low);

        let layers: Vec<u64> = ids.iter().copied().filter(|id| row(*id).is_some()).collect();
        let layers = self.with_passes(layers);
        let mut texts: Vec<(u64, usize, f64)> = Vec::new();
        for id in ids.iter().filter(|id| self.is_caption(**id)) {
            let piece = if self.sel == Some(*id) { self.piece } else { 0 };
            texts.extend(self.span_of(*id).map(|s| (*id, piece, s.0 + by)));
        }
        let moves: Vec<_> = layers
            .iter()
            .filter_map(|id| Some((*id, self.span_of(*id)?.0 + by, Some((row(*id)? + rows) as usize))))
            .collect();
        self.put_clips(&moves);
        let layers = self.deep(&layers);
        self.shift_sounds(&ids, &layers, by);
        // Ceux d'une voix qui vient de bouger l'ont déjà suivie. Les autres avancent sans se bousculer.
        texts.sort_by(|a, b| a.2.total_cmp(&b.2));
        if by > 0.0 {
            texts.reverse();
        }
        for (id, piece, to) in texts {
            let now = self.project.subtitles().iter().find(|s| s.id == id && s.piece == piece).map(|s| s.start);
            if now.is_some_and(|t| (t - to).abs() > 1e-3) {
                self.project.move_caption(id, piece, to);
            }
        }
        self.project.place_cues();
        self.sel.iter().copied().collect::<Vec<_>>().into_iter().for_each(|id| self.enter(id));
        by
    }

    /// Les bruitages attachés à ce qui vient de bouger l'ont déjà suivi.
    fn shift_sounds(&mut self, ids: &[u64], moved: &[u64], by: f64) {
        let last = (self.project.duration() - MIN_SOUND).max(0.0);
        for id in ids {
            let Some(s) = self.project.sounds.iter_mut().find(|s| s.id == *id) else { continue };
            match s.cue {
                Some(c) if c.on.is_some_and(|h| moved.contains(&owner(h))) => {}
                Some(_) => {
                    let hit = s.struck().unwrap_or(s.start);
                    self.strike(*id, hit + by);
                }
                None => s.start = (s.start + by).within(0.0, last),
            }
        }
    }

    /// Les calques qui partent, avec leurs transitions : une transition ne quitte sa coupe que si tous les plans
    /// qu'elle relie s'en vont, choisie ou non.
    pub(crate) fn with_passes(&self, mut ids: Vec<u64>) -> Vec<u64> {
        for (_, s) in self.project.parts() {
            for p in s.layers.iter().filter(|l| matches!(l.kind, Kind::Pass(_)) && !l.locked) {
                let sides: Vec<u64> = crate::join::sides(s, p).map(|l| l.id).collect();
                let goes = if sides.is_empty() { ids.contains(&p.id) } else { sides.iter().all(|id| ids.contains(id)) };
                ids.retain(|id| *id != p.id);
                if goes {
                    ids.push(p.id);
                }
            }
        }
        ids
    }

    /// Fait la même chose sur chacun des clips choisis, l'un après l'autre.
    pub(crate) fn each(&mut self, ids: &[u64], mut f: impl FnMut(&mut Doc)) {
        let (main, with, piece) = (self.sel, self.with.clone(), self.piece);
        for id in ids {
            (self.sel, self.piece) = (Some(*id), if main == Some(*id) { piece } else { 0 });
            self.enter(*id);
            f(self);
        }
        (self.sel, self.with, self.piece) = (main, with, piece);
        main.iter().for_each(|id| self.enter(*id));
    }

    /// Change tous les calques choisis.
    pub fn each_layer(&mut self, f: impl Fn(&mut Layer)) {
        for id in self.chosen() {
            for s in self.project.parts_mut() {
                s.layer_mut(id).into_iter().for_each(&f);
            }
        }
    }

    /// Les autres calques choisis, avec leur place à cet instant de la vidéo : sur l'image, ils bougent avec celui
    /// qu'on tient. Ce qui est accroché à l'un d'eux le suit déjà.
    pub fn followers_of_hand(&self, now: f64) -> Vec<(u64, Vec2)> {
        let ids = self.flock();
        let place = |id: &u64| {
            let l = self.project.layer(*id).filter(|l| !l.locked && !matches!(l.kind, Kind::Pass(_)))?;
            let led = l.follow.as_ref().is_some_and(|f| ids.contains(&f.on));
            let t = now - self.project.scene_start(self.project.part_of(*id)?) - l.start;
            (!led).then(|| (*id, l.pos.at(t)))
        };
        ids.iter().filter(|id| Some(**id) != self.sel).filter_map(place).collect()
    }

    /// Pose un calque à cet endroit de l'image, à cet instant de la vidéo.
    pub fn place(&mut self, id: u64, to: Vec2, now: f64, rec: bool) {
        let Some(i) = self.project.part_of(id) else { return };
        let from = self.project.scene_start(i);
        if let Some(l) = self.project.part_mut(i).layer_mut(id) {
            l.pos.set(now - from - l.start, to, rec);
        }
    }

    // ------------------------------------------------------------ copier

    /// Double ce qui est choisi, au même instant. Les copies restent liées entre elles, et deviennent ce qui est choisi.
    /// `apart` : un peu plus loin sur l'image, pour qu'on les voie.
    pub fn double(&mut self, apart: bool) -> Vec<(u64, u64)> {
        let ids = self.chosen();
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        for id in self.deep(&ids) {
            pairs.push((id, self.project.new_id()));
        }
        for s in self.project.parts_mut() {
            let own = |l: &Layer| pairs.iter().find(|p| p.0 == l.id).map(|p| p.1);
            let Some(top) = s.layers.iter().rposition(|l| own(l).is_some()) else { continue };
            let mut new: Vec<Layer> = Vec::new();
            for l in &s.layers {
                let Some(id) = own(l) else { continue };
                let mut c = Layer { locked: false, ..l.clone() };
                let mut next = pairs.iter().skip_while(|p| p.0 != l.id).map(|p| p.1);
                c.renumber(&mut || next.next().unwrap_or(id));
                let led = c.follow.as_ref().is_some_and(|f| pairs.iter().any(|p| p.0 == f.on));
                follow::remap(&mut c, &pairs);
                if apart && !led {
                    crate::doc::step_aside(&mut c);
                }
                new.push(c);
            }
            s.layers.splice(top + 1..top + 1, new);
        }
        self.project.copy_cues(&pairs);
        // Un bruitage attaché à un calque copié vient de l'être avec lui.
        let own = |s: &Sound| ids.contains(&s.id) && !s.cue.and_then(|c| c.on).is_some_and(|h| pairs.iter().any(|p| p.0 == owner(h)));
        let mut sounds: Vec<Sound> = self.project.sounds.iter().filter(|s| own(s)).cloned().collect();
        for s in &mut sounds {
            let id = self.project.new_id();
            pairs.push((std::mem::replace(&mut s.id, id), id));
            s.cue.iter_mut().for_each(|c| c.on = None);
        }
        self.project.sounds.extend(sounds);
        self.project.copy_links(&pairs);
        let new = |id: &u64| pairs.iter().find(|p| p.0 == *id).map(|p| p.1);
        let main = self.sel.and_then(|id| new(&id));
        let all: Vec<u64> = ids.iter().filter_map(new).collect();
        if !all.is_empty() {
            self.sel = main;
            self.choose_many(all);
        }
        pairs
    }

    pub(crate) fn bundle(&self) -> Option<Bundle> {
        let ids = self.chosen();
        let (first, _) = self.span(&ids)?;
        let mut b = Bundle { links: self.project.links.clone(), ..Default::default() };
        for o in places(&self.project).iter().filter(|o| ids.contains(&o.id)) {
            let mut l = self.project.layer(o.id)?.clone();
            // Ce qu'il suivait n'est pas copié avec lui : il reste là où il était.
            if l.follow.as_ref().is_some_and(|f| !ids.contains(&f.on)) {
                let at = follow::anchor(&self.project, &l, l.rest_time() - l.start);
                at.into_iter().for_each(|a| l.unhook(a));
            }
            let by = self.project.scene_start(o.part) - first;
            (l.start, l.end) = (l.start + by, l.end + by);
            let mut all = Vec::new();
            l.deep(&mut all);
            let media = all.iter().filter_map(|l| Some((l.id, self.media_of(l)?))).collect();
            b.layers.push((l, o.row, media));
        }
        let deep = self.deep(&ids);
        for s in &self.project.sounds {
            let led = s.cue.and_then(|c| c.on).is_some_and(|h| deep.contains(&owner(h)));
            if (led || ids.contains(&s.id)) && let Some(a) = self.project.audios.get(&s.audio) {
                b.sounds.push((Sound { start: s.start - first, ..s.clone() }, a.clone()));
            }
        }
        for s in self.project.subtitles().into_iter().filter(|s| ids.contains(&s.id)) {
            let look = self.project.captions.as_ref()?.get(s.id)?.look.clone();
            b.texts.push((s.id, s.text, look, s.start - first, s.end - first));
        }
        Some(b)
    }

    /// Pose des clips copiés, le premier à l'instant `at` de la vidéo, chacun sur sa piste. S'il y a déjà du monde,
    /// ils se mettent tous plus haut.
    pub(crate) fn unpack(&mut self, b: Bundle, at: f64) {
        let there = places(&self.project);
        let free = |up: usize| !b.layers.iter().any(|(l, row, _)| there.iter().any(|o| o.row == row + up && o.meets(at + l.start, at + l.end)));
        let up = (0..=there.iter().map(|o| o.row + 1).max().unwrap_or(0)).find(|n| free(*n)).unwrap_or(0);
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        let mut layers = Vec::new();
        for (mut l, row, media) in b.layers {
            self.adopt_all(&mut l, &media);
            pairs.extend(l.renumber(&mut || self.project.new_id()));
            layers.push((l, row));
        }
        let from = self.project.scene_start(self.scene);
        let mut moves = Vec::new();
        for (mut l, row) in layers {
            follow::remap(&mut l, &pairs);
            moves.push((l.id, at + l.start, Some(row + up)));
            let start = at + l.start - from;
            (l.end, l.start) = (start + l.len(), start);
            self.scene_mut().layers.push(l);
        }
        self.put_clips(&moves);
        for (mut s, a) in b.sounds {
            let id = self.project.new_id();
            pairs.push((s.id, id));
            (s.id, s.audio, s.start) = (id, self.keep_audio(a), at + s.start);
            if let Some(c) = &mut s.cue {
                let new = |h: Hook| pairs.iter().find(|p| p.0 == owner(h)).map(|p| p.1);
                c.on = c.on.and_then(|h| match h {
                    Hook::Enter(_) => new(h).map(Hook::Enter),
                    Hook::Exit(_) => new(h).map(Hook::Exit),
                    Hook::Scene(_) => None,
                });
            }
            self.project.sounds.push(s);
        }
        for (old, text, look, a, z) in b.texts {
            let new = self.write_at(&text, look, at + a, at + z);
            pairs.extend(new.map(|id| (old, id)));
        }
        self.link_like(&b.links, &pairs);
        self.project.place_cues();
        self.sel = None;
        self.choose_copies(&pairs);
    }

    // ------------------------------------------------------------ couper, rogner, supprimer

    /// Coupe ces clips à l'instant `t` de la vidéo, et choisit ce qui suit la coupe. Faux si rien n'a pu l'être.
    /// Des clips liés coupés ensemble donnent deux groupes : ce qui est avant, et ce qui est après.
    pub fn cut_all(&mut self, ids: &[u64], t: f64) -> bool {
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        for id in ids.iter().filter(|id| !self.held(**id)).copied().collect::<Vec<_>>() {
            if self.is_caption(id) {
                let piece = if self.sel == Some(id) { self.piece } else { 0 };
                pairs.extend(self.project.split_caption(id, piece, t).map(|new| (id, new)));
                continue;
            }
            self.enter(id);
            let new = self.split_other(id, t - self.project.scene_start(self.scene));
            pairs.extend(new.map(|new| (id, new)));
        }
        if pairs.is_empty() {
            return false;
        }
        let mut more: Vec<Vec<u64>> = Vec::new();
        for g in self.project.links.clone() {
            let halves: Vec<u64> = g.iter().filter_map(|id| pairs.iter().find(|p| p.0 == *id)).map(|p| p.1).collect();
            if halves.is_empty() {
                continue;
            }
            let span = |id: &u64| self.span_of(*id).unwrap_or((0.0, 0.0));
            // L'un d'eux passe encore par là, entier : tous les morceaux restent ensemble.
            if g.iter().map(span).any(|(a, b)| a < t - SAME && b > t + SAME) {
                more.push(halves.into_iter().chain(g.first().copied()).collect());
                continue;
            }
            let late: Vec<u64> = g.iter().filter(|id| span(id).0 > t - SAME).copied().collect();
            self.project.unlink(&late);
            more.push(halves.into_iter().chain(late).collect());
        }
        more.iter().for_each(|g| self.project.link(g));
        self.piece = 0;
        self.sel = self.sel.map(|id| pairs.iter().find(|p| p.0 == id).map_or(id, |p| p.1));
        self.choose_many(pairs.iter().map(|p| p.1).collect());
        true
    }

    /// Coupe tout ce qu'on voit et qu'on entend à l'instant `t` de la vidéo.
    pub fn cut_through(&mut self, t: f64) -> bool {
        let ids: Vec<u64> = self.clips().iter().map(|c| c.0).collect();
        self.cut_all(&ids, t)
    }

    /// Remet la vidéo comme avant le geste en cours, puis tire un bord d'un son jusqu'à l'instant `t`, avec ce qui
    /// lui est lié.
    pub fn stretch_sound(&mut self, id: u64, edge: Edge, t: f64) {
        self.rewind_all();
        self.each(&[id], |d| d.trim_one(edge, t));
        self.trim_linked(id, edge);
    }

    /// Tire le même bord des clips liés à celui-ci et choisis avec lui, s'ils commençaient ou finissaient ensemble
    /// avant le geste.
    pub fn trim_linked(&mut self, id: u64, edge: Edge) {
        let side = |s: (f64, f64)| if edge == Edge::Start { s.0 } else { s.1 };
        let old = self.before();
        let was = |id: u64| span_in(old, id, 0).map(side);
        let Some((from, to)) = was(id).zip(self.span_of(id).map(side)) else { return };
        let mates = self.project.linked(id).iter().copied().filter(|o| *o != id && self.has(*o) && !self.held(*o));
        let same: Vec<u64> = mates.filter(|o| was(*o).is_some_and(|t| (t - from).abs() < SAME)).collect();
        self.each(&same, |d| d.trim_one(edge, to));
    }

    /// Le clip choisi a pu disparaître, ou n'être plus le même.
    pub(crate) fn settle_chosen(&mut self) {
        self.project.tidy_links();
        if self.with.of != self.sel {
            self.with = With::default();
        }
        if !self.with.ids.is_empty() {
            let (ids, p) = (std::mem::take(&mut self.with.ids), &self.project);
            let known = |id: &u64| p.layer(*id).is_some() || p.sounds.iter().any(|s| s.id == *id) || self.is_caption(*id);
            self.with.ids = ids.into_iter().filter(known).collect();
        }
    }

    /// Supprime tout ce qui est choisi. `t` : instant affiché de la vidéo.
    pub(crate) fn delete_many(&mut self, t: f64) {
        let ids = self.chosen();
        if !self.captions_locked() {
            self.project.captions.iter_mut().for_each(|t| t.items.retain(|c| !ids.contains(&c.id)));
        }
        let parts: Vec<usize> = self.project.parts().filter(|(_, s)| s.layers.iter().any(|l| ids.contains(&l.id))).map(|p| p.0).collect();
        for i in parts {
            self.scene = i;
            self.keep_rows();
            self.project.unhook_from(i, &ids, t - self.project.scene_start(i));
            let s = self.project.part_mut(i);
            s.layers.retain(|l| !ids.contains(&l.id));
            s.camera.iter_mut().for_each(|c| c.focus.retain(|f| !ids.contains(&f.on)));
        }
        self.project.sounds.retain(|s| !ids.contains(&s.id));
        self.project.tidy_links();
        self.sel = None;
    }

    // ------------------------------------------------------------ lier

    /// Lie ce qui est choisi, ou le délie si ce n'est qu'un seul groupe. Rien si un seul clip est choisi.
    pub fn link(&mut self) -> Option<bool> {
        let ids = self.chosen();
        let one = ids.first().is_some_and(|id| {
            let g = self.project.linked(*id);
            !g.is_empty() && ids.iter().all(|id| g.contains(id))
        });
        if one {
            self.project.unlink(&ids);
            // On garde en main celui qu'on règle.
            self.with = With::default();
            return Some(false);
        }
        let ids: Vec<u64> = ids.into_iter().filter(|id| *id != crate::camera::CAMERA).collect();
        if ids.len() < 2 {
            return None;
        }
        self.project.link(&ids);
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Drag, Effect, Element};

    /// Deux scènes de 4 s. Dans la première, un fond, un titre de 1 à 2 s et un autre de 2 à 3 s ; et un son de 1 à 2 s.
    fn doc() -> (Doc, [u64; 4]) {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 4.0;
        let id = p.new_id();
        p.scenes.push(Scene::new(id, "deux", 4.0, Fill::solid(Color::WHITE)));
        let mut d = Doc::new(p, None);
        let [a, b, c] = [0.0, 1.0, 2.0].map(|t| d.insert(Element::Shape(ShapeKind::Rect), None, t));
        d.scene_mut().layer_mut(b).unwrap().end = 2.0;
        d.scene_mut().layer_mut(c).unwrap().end = 3.0;
        let tone: Vec<[i16; 2]> = (0..48_000 * 3).map(|i| [((i % 100) * 80) as i16; 2]).collect();
        let s = d.add_sound(Arc::new(Audio::decode("voix.wav", audio::wav(&tone, 48_000)).unwrap()), None, 1.0);
        d.sound_mut(s).unwrap().len = 1.0;
        d.sel = None;
        d.absorb();
        (d, [a, b, c, s])
    }

    fn at(d: &Doc, id: u64) -> (f64, f64) {
        let (a, b) = d.span_of(id).unwrap();
        ((a * 100.0).round() / 100.0, (b * 100.0).round() / 100.0)
    }

    fn row(d: &Doc, id: u64) -> (usize, usize) {
        places(&d.project).iter().find(|p| p.id == id).map(|p| (p.part, p.row)).unwrap()
    }

    #[test]
    fn a_cut_that_cuts_nothing_is_not_a_step() {
        let mut d = Doc::new(Project::blank(Aspect::Wide), None);
        let id = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        d.scene_mut().layer_mut(id).unwrap().end = 2.0;
        d.tidy();
        d.commit();
        let old = d.project.clone();
        d.choose(Some(id));
        d.split(3.0);
        assert!(!d.commit() && d.project == old);
        d.undo();
        assert!(d.project.layer(id).is_none());
    }

    #[test]
    fn a_choice_grows_shrinks_and_is_forgotten_with_its_anchor() {
        let (mut d, [a, b, c, s]) = doc();
        d.choose(Some(b));
        d.toggle(s);
        assert_eq!((d.chosen(), d.sel, d.crowd()), (vec![s, b], Some(s), true));
        d.toggle(s);
        assert_eq!((d.chosen(), d.many()), (vec![b], false));
        d.choose_all();
        assert_eq!(d.chosen().len(), 4);
        assert!([a, b, c, s].iter().all(|id| d.has(*id)));
        // Choisir autre chose, même sans passer par ici, oublie les autres.
        d.sel = Some(a);
        assert_eq!((d.chosen(), d.has(b)), (vec![a], false));
        d.tidy();
        d.sel = Some(b);
        assert_eq!(d.chosen(), [b]);
        d.choose_after(1.0, None);
        assert_eq!((d.chosen().len(), d.has(a)), (3, false));
        d.choose_after(2.0, Some(1));
        assert_eq!(d.chosen(), [c]);
        // Ce qui est verrouillé ne se prend pas avec le reste.
        d.each_layer(|l| l.locked = true);
        d.choose_all();
        assert!(!d.has(c) && d.chosen().len() == 3);
    }

    #[test]
    fn clips_move_together_and_keep_their_distances() {
        let (mut d, [a, b, c, s]) = doc();
        assert_eq!((row(&d, b), row(&d, c)), ((0, 1), (0, 1)));
        let ids = vec![b, c, s];
        // Le geste se refait depuis le début à chaque image : rien ne s'ajoute.
        for by in [0.3, 0.9, 0.5] {
            assert_eq!(d.carry(&ids, by, 0, false), by);
        }
        assert_eq!(([b, c, s].map(|i| at(&d, i)), at(&d, a)), ([(1.5, 2.5), (2.5, 3.5), (1.5, 2.5)], (0.0, 4.0)));
        assert_eq!((row(&d, b), row(&d, c), d.chosen()), ((0, 1), (0, 1), ids.clone()));
        // Jusqu'au début de la vidéo, pas avant ; et d'une piste, l'une ne pousse pas l'autre.
        assert_eq!(d.carry(&ids, -5.0, 1, false), -1.0);
        assert_eq!(([b, c, s].map(|i| at(&d, i))), [(0.0, 1.0), (1.0, 2.0), (0.0, 1.0)]);
        assert_eq!((row(&d, b), row(&d, c)), ((0, 2), (0, 2)));
        // D'une scène à l'autre.
        d.carry(&ids, 4.0, 0, false);
        assert_eq!(([b, c, s].map(|i| at(&d, i)), row(&d, b).0, row(&d, c).0), ([(5.0, 6.0), (6.0, 7.0), (5.0, 6.0)], 1, 1));
        d.commit();
        d.undo();
        assert_eq!([b, c, s].map(|i| at(&d, i)), [(1.0, 2.0), (2.0, 3.0), (1.0, 2.0)]);
    }

    #[test]
    fn a_follower_still_follows_when_both_change_scene() {
        let (mut d, [_, b, c, _]) = doc();
        let v = d.import(crate::doc::Media::Image(templates::logo()), None, None, 1.0);
        for id in [b, c] {
            d.scene_mut().layer_mut(id).unwrap().follow = Some(Follow { on: v, marks: vec![video::Mark { at: 0.0, x: 0.5, y: 0.5 }], grow: false });
        }
        d.absorb();
        d.carry(&[v, b], 4.0, 0, false);
        let f = |d: &Doc, id: u64| d.project.layer(id).unwrap().follow.as_ref().map(|f| f.on);
        assert_eq!((d.project.part_of(v), f(&d, b), f(&d, c)), (Some(1), Some(v), None));
        // Copiés ensemble, la copie suit la copie.
        d.carry(&[v, b], 0.0, 0, true);
        let new = d.chosen();
        assert!(!new.contains(&v) && f(&d, new[1]) == Some(new[0]) && f(&d, b) == Some(v));
    }

    #[test]
    fn copies_leave_and_the_models_stay() {
        let (mut d, [_, b, _, s]) = doc();
        d.project.link(&[b, s]);
        d.absorb();
        let n = d.project.layers().count();
        for by in [1.0, 4.5, 5.0] {
            d.carry(&[b, s], by, 0, true);
        }
        let new = d.chosen();
        assert_eq!((d.project.layers().count(), d.project.sounds.len(), new.len()), (n + 1, 2, 2));
        assert_eq!((at(&d, b), at(&d, s), at(&d, new[0]), at(&d, new[1])), ((1.0, 2.0), (1.0, 2.0), (6.0, 7.0), (6.0, 7.0)));
        assert_eq!((d.project.linked(b).len(), d.project.linked(new[0])), (2, &new[..]));
    }

    #[test]
    fn a_caption_is_copied_with_what_it_is_linked_to() {
        let (mut d, [_, b, ..]) = doc();
        let t = d.project.add_caption(1.0).unwrap();
        d.project.write_caption(t, 0, "Bonjour");
        d.project.trim_caption(t, 0, Edge::End, 1.8);
        d.project.link(&[b, t]);
        d.absorb();
        for by in [2.5, 3.0] {
            d.carry(&[b, t], by, 0, true);
        }
        let new = d.chosen();
        assert_eq!((new.len(), d.project.subtitles().len(), d.project.linked(new[0]).len()), (2, 2, 2));
        assert_eq!((at(&d, t), at(&d, new[1]), at(&d, new[0])), ((1.0, 1.8), (4.0, 4.8), (4.0, 5.0)));
        assert_eq!(d.project.subtitles()[1].text, "Bonjour");
        // Sans copie, il se déplace avec le reste.
        d.carry(&[b, t], 1.0, 0, false);
        assert_eq!((at(&d, t), d.project.subtitles().len()), ((2.0, 2.8), 1));
    }

    #[test]
    fn linked_clips_are_taken_cut_and_trimmed_together() {
        let (mut d, [_, b, c, s]) = doc();
        d.choose(Some(b));
        assert_eq!(d.link(), None);
        d.toggle(s);
        assert_eq!(d.link(), Some(true));
        d.choose(Some(c));
        assert!(!d.many());
        d.choose(Some(b));
        // Choisir une vidéo liée à son son règle toujours la vidéo.
        assert_eq!((d.chosen(), d.crowd(), d.flock()), (vec![b, s], false, vec![b]));
        assert!(d.split(1.5));
        let half = d.chosen();
        assert_eq!((half.len(), half.iter().map(|i| at(&d, *i)).collect::<Vec<_>>()), (2, vec![(1.5, 2.0); 2]));
        assert_eq!((d.project.linked(b), d.project.linked(half[0]).len(), d.project.linked(half[0]).contains(&s)), (&[s, b][..], 2, false));
        d.absorb();
        d.choose(Some(b));
        d.stretch_clip(b, Edge::Start, 1.2);
        assert_eq!((at(&d, b), at(&d, s), d.chosen()), ((1.2, 1.5), (1.2, 1.5), vec![b, s]));
        d.stretch_sound(s, Edge::Start, 1.1);
        assert_eq!((at(&d, b), at(&d, s)), ((1.1, 1.5), (1.1, 1.5)));
        // Lui seul, avec Alt.
        d.choose_only(b);
        d.stretch_clip(b, Edge::Start, 1.3);
        assert_eq!((at(&d, b), at(&d, s)), ((1.3, 1.5), (1.0, 1.5)));
        // Délier rend chacun à lui-même.
        d.choose(Some(s));
        assert_eq!((d.link(), d.chosen()), (Some(false), vec![s]));
        assert!(d.project.linked(b).is_empty());
    }

    #[test]
    fn a_single_cut_leaves_every_piece_linked() {
        let (mut d, [a, b, _, s]) = doc();
        d.project.link(&[b, s]);
        d.choose_only(b);
        d.split(1.5);
        let new = d.sel.unwrap();
        assert_eq!(d.project.linked(s).len(), 3);
        assert!(d.project.linked(new).contains(&b));
        // Rien de choisi : la coupe traverse tout.
        d.sel = None;
        d.split(1.25);
        assert_eq!((at(&d, a), at(&d, b), at(&d, s)), ((0.0, 1.25), (1.0, 1.25), (1.0, 1.25)));
    }

    #[test]
    fn what_is_chosen_goes_away_in_one_step_or_is_doubled_in_place() {
        let (mut d, [a, b, c, s]) = doc();
        d.choose_many(vec![b, c, s]);
        d.duplicate();
        assert_eq!((d.project.layers().count(), d.project.sounds.len(), d.chosen().len()), (5, 2, 3));
        assert_eq!(at(&d, d.sel.unwrap()), (1.0, 2.0));
        d.undo();
        d.choose_many(vec![b, c, s]);
        d.delete(0.0);
        assert_eq!((d.project.layers().map(|l| l.id).collect::<Vec<_>>(), d.project.sounds.len(), d.sel), (vec![a], 0, None));
        d.commit();
        d.undo();
        assert_eq!((d.project.layers().count(), d.project.sounds.len()), (3, 1));
    }

    #[test]
    fn keys_work_on_everything_chosen() {
        let (mut d, [a, b, c, s]) = doc();
        d.choose_many(vec![b, c, s]);
        assert_eq!(d.extent(), Some((1.0, 3.0)));
        d.bring(Edge::Start, 0.5);
        assert_eq!([b, c, s].map(|i| at(&d, i)), [(0.5, 1.5), (1.5, 2.5), (0.5, 1.5)]);
        // Rogner la fin : ce qui commence après ne bouge pas.
        d.trim(Edge::End, 1.0);
        assert_eq!([b, c, s].map(|i| at(&d, i)), [(0.5, 1.0), (1.5, 2.5), (0.5, 1.0)]);
        d.choose_many(vec![a, b]);
        d.stack(true, true);
        assert_eq!(d.scene().layers.iter().map(|l| l.id).collect::<Vec<_>>(), [c, a, b]);
        d.stack(false, false);
        assert_eq!(d.scene().layers.iter().map(|l| l.id).collect::<Vec<_>>(), [a, b, c]);
        assert_eq!(d.flock().len(), 2);
        for id in d.flock() {
            assert_eq!(d.apply(id, Drag::Effect(Effect::Shadow), 0.0), None);
        }
    }

    #[test]
    fn a_group_is_pasted_whole_even_in_another_project() {
        let (mut d, [a, b, c, s]) = doc();
        d.project.link(&[b, s]);
        d.absorb();
        d.choose_many(vec![b, c, s]);
        assert_eq!(d.copy(0.0).as_deref(), Some("3 clips"));
        // Par-dessus eux-mêmes : une piste plus haut, sans rien écraser.
        d.enter(a);
        d.paste(1.5);
        let new = d.chosen();
        assert_eq!(new.iter().map(|i| at(&d, *i)).collect::<Vec<_>>(), [(1.5, 2.5), (2.5, 3.5), (1.5, 2.5)]);
        assert_eq!((row(&d, new[0]), row(&d, new[1]), row(&d, b)), ((0, 2), (0, 2), (0, 1)));
        assert_eq!((d.project.linked(new[0]), d.project.linked(b)), (&[new[0], new[2]][..], &[b, s][..]));
        // Là où il y a la place, sur les mêmes pistes ; au-delà de la fin, la vidéo s'allonge.
        d.paste(7.0);
        let new = d.chosen();
        assert_eq!((row(&d, new[0]), at(&d, new[1]), d.project.duration()), ((1, 1), (8.0, 9.0), 9.0));
        let (mut other, _) = doc();
        other.unpack(d.bundle().unwrap(), 3.0);
        assert_eq!((other.project.layers().count(), other.project.audios.len()), (5, 1));
    }

    #[test]
    fn a_transition_leaves_with_both_of_its_shots() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 4.0;
        let id = p.new_id();
        p.scenes.push(Scene::new(id, "deux", 6.0, Fill::solid(Color::WHITE)));
        let mut d = Doc::new(p, None);
        let [x, y] = [0.0, 0.0].map(|t| d.import(crate::doc::Media::Image(templates::logo()), None, None, t));
        d.scene_mut().layer_mut(x).unwrap().end = 2.0;
        d.scene_mut().layer_mut(y).unwrap().start = 2.0;
        d.join(TransitionKind::Whip, crate::join::Joint::Cut(2.0), false);
        let pass = d.sel.unwrap();
        d.absorb();
        let mid = |d: &Doc| d.span_of(pass).map(|s| (s.0 + s.1) / 2.0);
        d.carry(&[x, y], 5.0, 0, false);
        d.tidy();
        assert_eq!((mid(&d), d.project.part_of(pass)), (Some(7.0), Some(1)));
        // Un seul des deux plans : elle reste sur la coupe.
        d.carry(&[x], 0.0, 0, false);
        d.tidy();
        assert_eq!(mid(&d), Some(2.0));
    }
}
