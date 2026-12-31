//! Un bloc : plusieurs calques fusionnés en un seul clip de la timeline.
//!
//! Le bloc garde ses calques tels quels, comptés depuis le début de son contenu, et en montre un passage, comme un
//! clip vidéo montre un passage de son fichier. On le déplace, on le coupe, on l'anime d'un seul geste ; on peut
//! toujours l'ouvrir pour changer ce qu'il contient, ou le défaire.
//!
//! Pour dessiner et faire entendre, ses calques reprennent leur place dans la scène : voir [`Project::flat`].

use crate::Within;
use crate::model::*;
use crate::scene::{self, View};
use crate::geom::Box2;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub layers: Vec<Layer>,
    /// Instant du contenu montré au début du bloc.
    #[serde(default)]
    pub from: f64,
    /// Point de l'image autour duquel il tourne et grandit. À sa place d'origine, `pos` y est.
    pub pivot: Vec2,
    /// Étendue de son contenu depuis ce point : gauche, haut, droite, bas.
    pub area: [f32; 4],
    /// Il fait lui-même la mise en page de ce qu'il contient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<Box<crate::List>>,
}

/// Ce que le bloc d'un calque laisse voir de lui. N'existe que le temps du dessin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub from: f64,
    pub to: f64,
    /// Bloc dessiné d'une pièce, dont il fait partie. Rien : il est dessiné avec le reste de la scène.
    pub by: Option<u64>,
}

/// Plus petit passage montré par un bloc.
const LEAST: f64 = 0.1;
const EPS: f64 = 1e-3;

impl Block {
    /// Durée de son contenu.
    pub fn long(&self) -> f64 {
        self.layers.iter().map(|l| l.end).fold(0.0, f64::max)
    }

    /// Quand ses premiers calques sont arrivés, en secondes après le début du bloc.
    pub(crate) fn settled(&self) -> f32 {
        let first = self.layers.iter().filter(|l| l.end > self.from + EPS).map(|l| l.start).fold(f64::MAX, f64::min);
        let early = self.layers.iter().filter(|l| l.start < first + 0.5 && l.end > self.from + EPS);
        (early.map(|l| l.rest_time() - self.from).fold(0.0, f64::max)) as f32
    }

    pub(crate) fn sanitize(&mut self) {
        let fine = |v: f32| if v.is_finite() { v.within(-1e5, 1e5) } else { 0.0 };
        self.from = if self.from.is_finite() { self.from.clamp(0.0, 36_000.0) } else { 0.0 };
        self.pivot = vec2(fine(self.pivot.x), fine(self.pivot.y));
        self.area = self.area.map(fine);
        self.list.iter_mut().for_each(|l| l.sanitize());
    }

    /// Mesure à nouveau la place que prend son contenu. `p` sert à lire les images.
    pub(crate) fn measure(&mut self, p: &Project) {
        let frame = (p.width as f32, p.height as f32);
        let b = spread(p, &self.layers).unwrap_or(Box2::new(0.0, 0.0, frame.0, frame.1));
        self.area = [b.x0 - self.pivot.x, b.y0 - self.pivot.y, b.x1 - self.pivot.x, b.y1 - self.pivot.y];
    }
}

/// Étendue de calques au repos, dans l'image s'ils s'y voient. Rien si aucun n'a de place à lui.
fn spread(p: &Project, layers: &[Layer]) -> Option<Box2> {
    let (w, h) = (p.width as f32, p.height as f32);
    let solid = layers.iter().filter(|l| !l.is_whole());
    let all = solid.map(|l| scene::place(p, l, l.rest_time() - l.start, View::new(p, 1.0))).reduce(|a, b| a.union(&b))?;
    let seen = Box2::new(all.x0.max(0.0), all.y0.max(0.0), all.x1.min(w), all.y1.min(h));
    Some(if seen.w() > 1.0 && seen.h() > 1.0 { seen } else { all })
}

impl Layer {
    pub fn block(&self) -> Option<&Block> {
        match &self.kind {
            Kind::Block(b) => Some(b),
            _ => None,
        }
    }

    pub fn block_mut(&mut self) -> Option<&mut Block> {
        match &mut self.kind {
            Kind::Block(b) => Some(b),
            _ => None,
        }
    }

    /// Un bloc auquel on n'a rien changé : ses calques se dessinent comme s'il n'était pas là.
    pub fn is_loose(&self) -> bool {
        let Kind::Block(b) = &self.kind else { return false };
        let flat = |m: &Layer| m.is_whole() || (m.away, m.depth, m.still) == (self.away, self.depth, self.still);
        self.pos == b.pivot.into()
            && self.scale == vec2(1.0, 1.0).into()
            && [&self.rot, &self.tilt_x, &self.tilt_y, &self.blur].into_iter().all(|a| *a == 0.0.into())
            && self.opacity == 1.0.into()
            && (&self.enter, &self.repeat, &self.exit) == (&None, &None, &None)
            && self.cutout.is_none()
            && self.shadow.is_none()
            && self.glow.is_none()
            && self.shine.is_none()
            && self.follow.is_none()
            && self.blend == Blend::Normal
            && (self.still || b.layers.iter().all(flat))
    }

    /// Tiré plus loin que son contenu, un bloc allonge ce qui allait jusqu'au bout.
    pub(crate) fn fit_block(&mut self) {
        let len = self.len();
        let Kind::Block(b) = &mut self.kind else { return };
        if b.from < -1e-9 {
            // Tiré plus tôt : ce qui était là dès le début y reste.
            let more = -b.from;
            for l in &mut b.layers {
                let first = l.start < EPS;
                (l.start, l.end) = (l.start + more, l.end + more);
                if first && !matches!(l.kind, Kind::Pass(_)) {
                    l.trim_start(l.start - more);
                }
            }
            b.from = 0.0;
        }
        let (old, new) = (b.long(), b.from + len);
        if b.list.is_some() {
            // Une liste s'en va toujours à la fin de son clip.
            b.layers.iter_mut().for_each(|l| l.end = new);
            return;
        }
        if new > old + 1e-9 {
            for l in b.layers.iter_mut().filter(|l| l.end > old - EPS && !matches!(l.kind, Kind::Pass(_))) {
                l.end = new;
                l.fit_block();
            }
        }
    }

    /// Lui et, s'il est un bloc, tout ce qu'il contient.
    pub fn deep<'a>(&'a self, out: &mut Vec<&'a Layer>) {
        out.push(self);
        if let Kind::Block(b) = &self.kind {
            b.layers.iter().for_each(|l| l.deep(out));
        }
    }

    /// Passe en revue le calque et, s'il est un bloc, tout ce qu'il contient.
    pub fn each_deep(&mut self, f: &mut dyn FnMut(&mut Layer)) {
        f(self);
        if let Kind::Block(b) = &mut self.kind {
            b.layers.iter_mut().for_each(|l| l.each_deep(f));
        }
    }

    /// Une copie : de nouveaux numéros pour lui et pour ce qu'il contient. Rend les paires (ancien, nouveau).
    pub fn renumber(&mut self, next: &mut dyn FnMut() -> u64) -> Vec<(u64, u64)> {
        let mut pairs = Vec::new();
        self.each_deep(&mut |l| {
            let id = next();
            pairs.push((std::mem::replace(&mut l.id, id), id));
        });
        // Une liste retrouve ses calques sous leurs nouveaux numéros.
        self.each_deep(&mut |l| {
            let Some(list) = l.block_mut().and_then(|b| b.list.as_mut()) else { return };
            for id in list.items.iter_mut().flat_map(|i| &mut i.ids).chain(&mut list.ids) {
                *id = pairs.iter().find(|p| p.0 == *id).map_or_else(&mut *next, |p| p.1);
            }
        });
        pairs
    }

    /// Ce que son bloc laisse voir de lui, comme s'il était coupé là. Pour ce qui a une durée : une voix, une vidéo.
    pub(crate) fn within(&self) -> Cow<'_, Layer> {
        let Some(h) = self.held.filter(|h| h.from > self.start || h.to < self.end) else { return Cow::Borrowed(self) };
        let mut l = self.clone();
        l.held = None;
        l.end = l.end.min(h.to);
        if h.from > l.start {
            l.trim_start(h.from);
        }
        Cow::Owned(l)
    }
}

/// Un calque, et ceux de son bloc, remis dans le temps de la scène.
fn lay(l: &Layer, zero: f64, held: Option<Held>, shown: bool, out: &mut Vec<Layer>) {
    let place = |l: &mut Layer| {
        (l.start, l.end) = (l.start + zero, l.end + zero);
        l.visible &= shown;
        l.held = held;
    };
    let Kind::Block(b) = &l.kind else {
        out.push(l.clone());
        return place(out.last_mut().unwrap());
    };
    let (a, z) = (l.start + zero, l.end + zero);
    let (from, to) = held.map_or((a, z), |h| (a.max(h.from), z.min(h.to)));
    let loose = l.is_loose();
    let own = Held { from, to, by: if loose { held.and_then(|h| h.by) } else { Some(l.id) } };
    b.layers.iter().for_each(|m| lay(m, a - b.from, Some(own), shown && l.visible, out));
    if !loose {
        let mut l = l.clone();
        l.block_mut().unwrap().layers.clear();
        place(&mut l);
        out.push(l);
    }
}

impl Scene {
    /// Ses calques, ceux des blocs remis à leur place.
    pub fn spread(&self) -> Cow<'_, [Layer]> {
        if !self.layers.iter().any(|l| l.block().is_some()) {
            return Cow::Borrowed(&self.layers);
        }
        let mut out = Vec::new();
        self.layers.iter().for_each(|l| lay(l, 0.0, None, true, &mut out));
        Cow::Owned(out)
    }
}

impl Project {
    /// Le même film, les calques des blocs remis à leur place dans les scènes.
    pub fn flat(&self) -> Cow<'_, Project> {
        if !self.layers().any(|l| l.block().is_some()) {
            return Cow::Borrowed(self);
        }
        let mut p = self.clone();
        for s in p.parts_mut() {
            if let Cow::Owned(all) = s.spread() {
                s.layers = all;
            }
        }
        Cow::Owned(p)
    }

    /// Tous les calques du film, ceux des blocs compris.
    pub fn every(&self) -> Vec<&Layer> {
        let mut out = Vec::new();
        self.layers().for_each(|l| l.deep(&mut out));
        out
    }

    /// Le calque `id`, même dans un bloc.
    pub fn find(&self, id: u64) -> Option<&Layer> {
        self.every().into_iter().find(|l| l.id == id)
    }

    /// Le bloc de la timeline qui contient ce calque, à n'importe quelle profondeur.
    pub fn block_of(&self, id: u64) -> Option<u64> {
        let holds = |l: &&Layer| {
            let mut all = Vec::new();
            l.deep(&mut all);
            all[1..].iter().any(|m| m.id == id)
        };
        self.layers().find(holds).map(|l| l.id)
    }

    /// Remet d'accord chaque bloc et ce qu'il contient.
    pub fn fit_blocks(&mut self) {
        self.parts_mut().flat_map(|s| &mut s.layers).for_each(Layer::fit_block);
    }

    /// Fusionne des calques d'une même partie en un bloc, à la place du plus haut. Rend son numéro.
    /// Ce qui suit un objet de l'un d'eux y entre aussi.
    pub fn merge(&mut self, ids: &[u64]) -> Option<u64> {
        let part = self.part_of(*ids.first()?)?;
        let s = self.part(part);
        let mut on: BTreeSet<u64> = ids.iter().copied().filter(|id| s.layer(*id).is_some()).collect();
        let tied = |l: &&Layer, on: &BTreeSet<u64>| !on.contains(&l.id) && l.follow.as_ref().is_some_and(|f| on.contains(&f.on));
        while let Some(l) = s.layers.iter().find(|l| tied(l, &on)) {
            on.insert(l.id);
        }
        let mut layers: Vec<Layer> = s.layers.iter().filter(|l| on.contains(&l.id)).cloned().collect();
        let top = layers.last()?;
        let (track, at) = (top.track, s.index_of(top.id)? + 1 - layers.len());
        let start = layers.iter().map(|l| l.start).fold(f64::MAX, f64::min);
        let end = layers.iter().map(|l| l.end).fold(f64::MIN, f64::max);
        let b = spread(self, &layers);
        let pivot = b.map_or(vec2(self.width as f32 / 2.0, self.height as f32 / 2.0), |b| {
            let (x, y) = b.center();
            vec2(x, y)
        });
        let mut plans = layers.iter().filter(|l| !l.is_whole()).map(|l| (l.away, l.depth, l.still));
        let first = plans.next().unwrap_or((0.0, None, false));
        let (away, depth, still) = if plans.all(|p| p == first) { first } else { (0.0, None, true) };
        let low = layers.iter().filter_map(|l| l.track).min().unwrap_or(0);
        let mut under = false;
        for l in &mut layers {
            // Dans le bloc, la piste la plus basse est la première.
            (l.start, l.end, l.track) = (l.start - start, l.end - start, l.track.map(|t| t - low));
            under |= std::mem::take(&mut l.low);
        }
        let mut b = Block { layers, from: 0.0, pivot, area: [0.0; 4], list: None };
        b.measure(self);
        let n = 1 + self.every().iter().filter_map(|l| l.block().and(l.name.strip_prefix("Bloc ")?.parse::<u32>().ok())).max().unwrap_or(0);
        let id = self.new_id();
        let mut l = Layer::new(id, &format!("Bloc {n}"), Kind::Block(b), start, end);
        (l.pos, l.track) = (pivot.into(), track);
        (l.away, l.depth, l.still, l.low) = (away, depth, still, under);
        let s = self.part_mut(part);
        s.layers.retain(|l| !on.contains(&l.id));
        s.layers.insert(at, l);
        // Ce qui était lié à l'un d'eux l'est au bloc. `tidy_links` ne l'y laisse qu'une fois.
        for g in self.links.iter_mut().filter(|g| !g.iter().all(|i| on.contains(i))) {
            g.iter_mut().filter(|i| on.contains(i)).for_each(|i| *i = id);
        }
        self.tidy_links();
        Some(id)
    }

    /// Défait un bloc : ses calques reviennent dans la timeline, tels qu'on les voyait. Rend leurs numéros.
    pub fn unmerge(&mut self, id: u64) -> Option<Vec<u64>> {
        let part = self.part_of(id)?;
        let s = self.part_mut(part);
        let i = s.index_of(id)?;
        s.layers[i].block()?;
        let l = s.layers.remove(i);
        let Kind::Block(b) = &l.kind else { unreachable!() };
        // Le plus haut reprend la piste du bloc.
        let high = b.layers.iter().filter_map(|m| m.track).max().unwrap_or(0);
        let mut out = Vec::new();
        for m in &b.layers {
            let mut m = m.clone();
            let zero = l.start - b.from;
            (m.start, m.end) = (m.start + zero, (m.end + zero).min(l.end));
            if m.end - m.start.max(l.start) < 0.02 {
                continue;
            }
            if m.start < l.start && !matches!(m.kind, Kind::Pass(_)) {
                // Déjà là quand le bloc commence, il n'arrive pas une seconde fois.
                m.trim_start(l.start);
                m.enter = None;
            }
            m.track = l.track.zip(m.track).map(|(a, b)| a.max(high) - (high - b));
            m.visible &= l.visible;
            m.locked |= l.locked;
            m.low = l.low;
            if !l.is_loose() {
                moved(&mut m, &l, b);
            }
            out.push(m);
        }
        let free: Vec<u64> = out.iter().map(|m| m.id).collect();
        s.layers.splice(i..i, out);
        for g in self.links.iter_mut().filter(|g| g.contains(&id)) {
            g.extend(&free);
        }
        self.tidy_links();
        Some(free)
    }

    /// Le contenu d'un bloc, comme un film à lui, avec les bruitages attachés à ses calques.
    pub fn inside(&self, id: u64) -> Option<Project> {
        let part = self.part_of(id)?;
        let l = self.layer(id)?;
        let b = l.block()?;
        let mut p = Project { scenes: Vec::new(), whole: None, sounds: Vec::new(), captions: None, tint: None, ..self.clone() };
        let mut s = Scene::new(0, &l.name, b.long().max(b.from + l.len()), self.part(part).background.clone());
        // Ouvert, on le voit sur le fond qu'il a dans le film.
        if let Some(l) = self.ground_at(self.scene_start(part) + l.start) {
            s.background = l.fill.clone();
        }
        s.layers = b.layers.clone();
        let own = ids(&s.layers);
        p.scenes.push(s);
        let zero = self.scene_start(part) + l.start - b.from;
        for c in &self.sounds {
            if c.cue.is_some_and(|c| c.on.is_some_and(|h| h.layer().is_some_and(|id| own.contains(&id)))) {
                p.sounds.push(crate::Sound { start: c.start - zero, ..c.clone() });
            }
        }
        p.place_cues();
        p.tidy_links();
        Some(p)
    }

    /// Remet dans son bloc ce qu'on a changé à son contenu. Vidé, le bloc disparaît.
    pub fn put_back(&mut self, id: u64, inner: &Project) {
        let Some(part) = self.part_of(id) else { return };
        for (id, a) in &inner.assets {
            self.assets.entry(*id).or_insert_with(|| a.clone());
        }
        for (id, a) in &inner.audios {
            self.audios.entry(*id).or_insert_with(|| a.clone());
        }
        self.videos.extend(inner.videos.iter().map(|(id, v)| (*id, v.clone())));
        self.care.clone_from(&inner.care);
        self.scripts.extend(inner.scripts.iter().map(|(id, s)| (*id, s.clone())));
        self.name.clone_from(&inner.name);
        self.next_id = self.next_id.max(inner.next_id);
        let layers = inner.folded();
        let Some(l) = self.part(part).layer(id) else { return };
        let Some(b) = l.block() else { return };
        // Ce qui allait jusqu'au bout de son contenu y va toujours.
        let (old, from, len) = (b.long(), b.from, l.len());
        let had = ids(&b.layers);
        let mut b = Block { layers, ..b.clone() };
        let new = b.long();
        if b.from > new - LEAST {
            b.from = 0.0;
        }
        let to = if from + len > old - EPS || b.from + len > new { new } else { b.from + len };
        b.measure(self);
        let zero = self.scene_start(part) + l.start - b.from;
        let s = self.part_mut(part);
        if b.layers.is_empty() {
            s.layers.retain(|l| l.id != id);
        } else if let Some(l) = s.layer_mut(id) {
            l.end = l.start + (to - b.from).max(LEAST);
            l.kind = Kind::Block(b);
        }
        // Ses bruitages reviennent avec lui, et ce qu'on y a posé d'autre rejoint les sons du film.
        let hooked = |s: &crate::Sound| s.cue.and_then(|c| c.on?.layer()).is_some_and(|id| had.contains(&id));
        self.sounds.retain(|s| !hooked(s));
        self.sounds.extend(inner.sounds.iter().map(|s| crate::Sound { start: (s.start + zero).max(0.0), ..s.clone() }));
        self.links.retain(|g| !g.iter().any(|id| had.contains(id)));
        self.links.extend(inner.links.iter().cloned());
        self.place_cues();
        self.tidy_links();
    }

    /// Tous ses calques à la suite, comptés depuis le début du film. Le fond de la première scène n'en est pas.
    fn folded(&self) -> Vec<Layer> {
        let mut out = Vec::new();
        for (i, s) in self.parts() {
            let zero = self.scene_start(i);
            if (1..self.scenes.len()).contains(&i) && s.background.mode != FillMode::None {
                let (w, h) = (self.width as f32, self.height as f32);
                let mut l = Layer::new(s.id, "Fond", Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h)), zero, zero + s.duration);
                (l.pos, l.fill) = (vec2(w / 2.0, h / 2.0).into(), s.background.clone());
                out.push(l);
            }
            out.extend(s.layers.iter().map(|l| Layer { start: l.start + zero, end: l.end + zero, ..l.clone() }));
        }
        out
    }
}

/// Donne à un calque libéré la place, la taille et l'opacité qu'avait son bloc, au repos.
fn moved(m: &mut Layer, l: &Layer, b: &Block) {
    let t = l.rest_time() - l.start;
    let (at, k, r, o) = (l.pos.at(t), l.scale.at(t), l.rot.at(t), l.opacity.at(t));
    let (sin, cos) = r.to_radians().sin_cos();
    let hooked = m.follow.is_some();
    m.pos.map(|p| {
        let q = if hooked { *p } else { vec2(p.x - b.pivot.x, p.y - b.pivot.y) };
        let (x, y) = (q.x * k.x, q.y * k.y);
        let q = vec2(x * cos - y * sin, x * sin + y * cos);
        *p = if hooked { q } else { vec2(at.x + q.x, at.y + q.y) };
    });
    m.scale.map(|s| *s = vec2(s.x * k.x, s.y * k.y));
    m.rot.map(|a| *a += r);
    m.opacity.map(|a| *a *= o);
}

/// Numéros de ces calques et de tout ce qu'ils contiennent.
fn ids(layers: &[Layer]) -> Vec<u64> {
    let mut all = Vec::new();
    layers.iter().for_each(|l| l.deep(&mut all));
    all.into_iter().map(|l| l.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, Mix, RATE, wav};
    use crate::presets::{Motion, Preset};
    use crate::render::{Options, render};
    use crate::{Camera, Cue, Hook, Sound, Transition, TransitionKind};
    use std::sync::Arc;
    use tiny_skia::Pixmap;

    fn shape(p: &mut Project, x: f32, y: f32, color: u32, a: f64, b: f64) -> u64 {
        let id = p.new_id();
        let mut l = Layer::new(id, "", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 400.0, 300.0)), a, b);
        (l.pos, l.fill) = (vec2(x, y).into(), Fill::solid(Color::hex(color)));
        p.scenes[0].layers.push(l);
        id
    }

    /// Un fond, un carré rouge, un titre, un carré bleu qui le chevauche.
    fn project() -> (Project, [u64; 4]) {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 10.0;
        let ground = shape(&mut p, 960.0, 900.0, 0x228844, 0.0, 10.0);
        let red = shape(&mut p, 700.0, 400.0, 0xDD2222, 1.0, 5.0);
        let id = p.new_id();
        let mut l = Layer::new(id, "Titre", Kind::Text(TextProps::new("Été à Tana", "Inter", 700, 120.0)), 2.0, 6.0);
        l.pos = vec2(900.0, 500.0).into();
        l.enter = Some(Motion::new(Preset::Slide, 0.6));
        l.shadow = Some(Shadow { color: Color::BLACK, offset: vec2(8.0, 8.0), blur: 12.0 });
        p.scenes[0].layers.push(l);
        let blue = shape(&mut p, 1000.0, 500.0, 0x2222DD, 3.0, 8.0);
        p.scenes[0].layer_mut(blue).unwrap().blend = Blend::Multiply;
        (p, [ground, red, id, blue])
    }

    const TIMES: [f64; 7] = [0.5, 1.2, 2.2, 3.5, 5.5, 7.0, 8.5];

    fn at(p: &Project, t: f64) -> Pixmap {
        render(p, t, &Options::fit(p, 480))
    }

    fn same(a: &Project, b: &Project) {
        for t in TIMES {
            assert!(at(a, t).data() == at(b, t).data(), "image différente à {t}");
        }
    }

    /// Plus grand écart entre deux images, et nombre de pixels qui en diffèrent nettement.
    fn gap(a: &Pixmap, b: &Pixmap) -> (u8, usize) {
        let d: Vec<u8> = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b)).collect();
        (d.iter().copied().max().unwrap(), d.iter().filter(|d| **d > 24).count())
    }

    #[test]
    fn merging_changes_nothing_on_screen() {
        let (mut p, [_, red, title, blue]) = project();
        let old = p.clone();
        let id = p.merge(&[blue, red, title]).unwrap();
        let l = p.layer(id).unwrap();
        assert_eq!((p.scenes[0].layers.len(), l.start, l.end, l.name.as_str()), (2, 1.0, 8.0, "Bloc 1"));
        assert!(l.is_loose());
        same(&old, &p);
        // Un bloc dans un bloc non plus.
        let ground = p.scenes[0].layers[0].id;
        p.merge(&[ground, id]).unwrap();
        assert_eq!(p.scenes[0].layers.len(), 1);
        same(&old, &p);
        assert_eq!((p.every().len(), p.find(title).unwrap().name.as_str(), p.block_of(title)), (6, "Titre", Some(p.scenes[0].layers[0].id)));
        // Ni une fois relu d'un fichier.
        same(&old, &Project::from_json(&p.to_json().unwrap()).unwrap());
    }

    #[test]
    fn merging_under_a_camera_or_a_transition_changes_nothing_either() {
        let (mut p, [ground, red, title, blue]) = project();
        p.scenes[0].camera = Some(Camera::default());
        p.scenes[0].camera.as_mut().unwrap().path.v.x = 120.0;
        for (id, away) in [(red, 0.5), (title, -0.2)] {
            p.scenes[0].layer_mut(id).unwrap().away = away;
        }
        let id = p.new_id();
        p.scenes[0].layers.push(Layer::new(id, "", Kind::Pass(Transition::of(TransitionKind::Spin)), 3.0, 4.2));
        p.scenes[0].layer_mut(id).unwrap().still = true;
        let old = p.clone();
        p.merge(&[red, title, blue, id]).unwrap();
        same(&old, &p);
        let (mut p, _) = (old.clone(), p);
        p.merge(&[ground, red, title, blue]).unwrap();
        same(&old, &p);
    }

    #[test]
    fn a_moved_block_is_as_sharp_as_its_layers() {
        let (mut p, [_, red, title, blue]) = project();
        p.scenes[0].layer_mut(blue).unwrap().blend = Blend::Normal;
        let mut by_hand = p.clone();
        for id in [red, title, blue] {
            by_hand.scenes[0].layer_mut(id).unwrap().pos.map(|q| *q = vec2(q.x + 101.3, q.y - 47.9));
        }
        let id = p.merge(&[red, title, blue]).unwrap();
        p.scenes[0].layer_mut(id).unwrap().pos.map(|q| *q = vec2(q.x + 101.3, q.y - 47.9));
        for t in TIMES {
            let (max, many) = gap(&at(&p, t), &at(&by_hand, t));
            assert!(max < 8 && many == 0, "à {t} : {max}, {many}");
        }
        // Deux fois plus petit, il l'est encore ; ce qui dépasse de l'image y revient.
        let l = p.scenes[0].layer_mut(id).unwrap();
        let q = l.block().unwrap().pivot;
        (l.pos, l.scale) = (q.into(), vec2(0.5, 0.5).into());
        for id in [red, title, blue] {
            let l = by_hand.scenes[0].layer_mut(id).unwrap();
            l.pos.map(|v| *v = vec2(q.x + (v.x - 101.3 - q.x) * 0.5, q.y + (v.y + 47.9 - q.y) * 0.5));
            l.scale = vec2(0.5, 0.5).into();
            l.shadow.iter_mut().for_each(|s| (s.offset, s.blur) = (vec2(4.0, 4.0), 6.0));
        }
        let (max, many) = gap(&at(&p, 5.5), &at(&by_hand, 5.5));
        assert!(max < 40 && many < 60, "{max}, {many}");
    }

    #[test]
    fn a_block_fades_as_one_piece() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].background = Fill::solid(Color::WHITE);
        let a = shape(&mut p, 900.0, 500.0, 0xFF0000, 0.0, 5.0);
        let b = shape(&mut p, 960.0, 540.0, 0x0000FF, 0.0, 5.0);
        let id = p.merge(&[a, b]).unwrap();
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.opacity = 0.5.into();
        // Le bleu, à moitié transparent, ne laisse pas voir le rouge.
        let c = at(&p, 1.0).pixel(240, 135).unwrap();
        assert!(c.red().abs_diff(128) < 3 && c.green().abs_diff(128) < 3 && c.blue() > 252, "{c:?}");
        // Tourné d'un quart de tour, il tourne autour de son milieu.
        let l = p.scenes[0].layer_mut(id).unwrap();
        (l.opacity, l.rot) = (1.0.into(), 180.0.into());
        let c = at(&p, 1.0).pixel(240, 135).unwrap();
        assert!(c.blue() > 250 && c.red() < 4, "{c:?}");
        let q = l_center(&p, id);
        assert!((q.0 - 930.0).abs() < 1.0 && (q.1 - 520.0).abs() < 1.0, "{q:?}");
    }

    fn l_center(p: &Project, id: u64) -> (f32, f32) {
        scene::place(p, p.layer(id).unwrap(), 1.0, View::new(p, 1.0)).center()
    }

    #[test]
    fn a_block_enters_glows_and_leaves_like_any_layer() {
        let (mut p, [_, red, title, blue]) = project();
        let id = p.merge(&[red, title, blue]).unwrap();
        let bare = p.clone();
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.enter = Some(Motion::new(Preset::Pop, 0.8));
        l.glow = Some(Glow { color: Color::hex(0xFFFF00), radius: 30.0, strength: 1.0 });
        assert!(!l.is_loose());
        assert!(gap(&at(&p, 1.05), &at(&bare, 1.05)).1 > 1000 && gap(&at(&p, 4.0), &at(&bare, 4.0)).1 > 100);
        for (x, y) in [(5, 5), (470, 200)] {
            assert_eq!(at(&p, 4.0).pixel(x, y), at(&bare, 4.0).pixel(x, y));
        }
    }

    #[test]
    fn a_block_is_trimmed_moved_and_cut_like_a_film() {
        let (mut p, [_, red, title, blue]) = project();
        let old = p.clone();
        let id = p.merge(&[red, title, blue]).unwrap();
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.trim_start(2.5);
        l.end = 6.0;
        assert_eq!((l.start, l.end, l.block().unwrap().from, l.block().unwrap().long()), (2.5, 6.0, 1.5, 7.0));
        for t in [2.6, 3.5, 5.9] {
            assert!(at(&old, t).data() == at(&p, t).data(), "à {t}");
        }
        let hidden = |p: &Project, t: f64| assert_eq!(at(p, t).pixel(175, 100), at(p, 9.5).pixel(175, 100), "à {t}");
        [1.5, 2.4, 6.1].iter().for_each(|t| hidden(&p, *t));
        // Coupé, chaque moitié montre la sienne ; déplacé, son contenu le suit.
        let l = p.scenes[0].layer_mut(id).unwrap();
        let mut half = l.split(4.0, 900).unwrap();
        half.renumber(&mut { let mut n = 900; move || { n += 1; n } });
        (half.start, half.end) = (half.start + 3.0, half.end + 3.0);
        p.scenes[0].layers.push(half);
        for (t, was) in [(3.5, 3.5), (7.1, 4.1), (8.9, 5.9)] {
            assert!(at(&old, was).data() == at(&p, t).data(), "{t}");
        }
        hidden(&p, 5.0);
    }

    #[test]
    fn pulled_past_its_end_a_block_makes_its_layers_last() {
        let (mut p, [_, red, title, blue]) = project();
        let id = p.merge(&[red, title, blue]).unwrap();
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.end = 9.0;
        p.fit_blocks();
        let ends = |p: &Project| -> Vec<(f64, f64)> { p.layer(id).unwrap().block().unwrap().layers.iter().map(|l| (l.start, l.end)).collect() };
        assert_eq!(ends(&p), [(0.0, 4.0), (1.0, 5.0), (2.0, 8.0)]);
        // Tiré plus tôt, ce qui était là au début y reste.
        p.scenes[0].layer_mut(id).unwrap().trim_start(0.5);
        assert_eq!(ends(&p), [(0.0, 4.5), (1.5, 5.5), (2.5, 8.5)]);
        assert_eq!(p.layer(id).unwrap().block().unwrap().from, 0.0);
    }

    #[test]
    fn a_block_is_opened_changed_and_closed() {
        let (mut p, [_, red, title, blue]) = project();
        let id = p.merge(&[red, title, blue]).unwrap();
        let mut q = p.inside(id).unwrap();
        assert_eq!((q.scenes.len(), q.duration(), q.scenes[0].layers.len(), q.scenes[0].layers[0].start), (1, 7.0, 3, 0.0));
        p.put_back(id, &q);
        assert_eq!(p, { let (mut o, ids) = project(); o.merge(&ids[1..]); o });
        // Un calque ajouté plus loin allonge le bloc.
        let more = shape(&mut q, 300.0, 300.0, 0, 6.0, 9.0);
        let l = Layer { id: 77, start: 1.0, end: 2.0, ..q.scenes[0].layers[0].clone() };
        q.whole_mut().layers.push(l);
        p.put_back(id, &q);
        let l = p.layer(id).unwrap();
        assert_eq!((l.start, l.end, l.block().unwrap().layers.len()), (1.0, 10.0, 5));
        assert!(p.find(more).is_some() && p.new_id() > more);
        // Vidé, il disparaît.
        q.scenes[0].layers.clear();
        q.whole = None;
        p.put_back(id, &q);
        assert!(p.layer(id).is_none());
    }

    #[test]
    fn a_block_comes_apart_as_it_was_seen() {
        let (mut p, [_, red, title, blue]) = project();
        p.scenes[0].layer_mut(blue).unwrap().blend = Blend::Normal;
        let old = p.clone();
        let id = p.merge(&[red, title, blue]).unwrap();
        assert_eq!(p.unmerge(id), Some(vec![red, title, blue]));
        assert!(p.scenes == old.scenes);
        // Sur leurs pistes aussi.
        for (id, t) in [(red, 2), (title, 3), (blue, 4)] {
            p.scenes[0].layer_mut(id).unwrap().track = Some(t);
        }
        let old = p.clone();
        let id = p.merge(&[red, title, blue]).unwrap();
        assert_eq!((p.layer(id).unwrap().track, p.find(red).unwrap().track), (Some(4), Some(0)));
        p.unmerge(id);
        assert_eq!((p.scenes == old.scenes, p.unmerge(red)), (true, None));
        let id = p.merge(&[red, title, blue]).unwrap();
        let l = p.scenes[0].layer_mut(id).unwrap();
        l.trim_start(2.5);
        l.end = 6.0;
        l.pos.map(|q| q.x += 100.0);
        let seen = p.clone();
        p.unmerge(id).unwrap();
        for t in [2.0, 2.6, 5.0, 6.5] {
            assert_eq!(gap(&at(&p, t), &at(&seen, t)).1, 0, "à {t}");
        }
        let (l, m) = (p.layer(red).unwrap(), old.layer(red).unwrap());
        assert_eq!((l.start, l.end, l.pos.v.x), (2.5, 5.0, m.pos.v.x + 100.0));
    }

    #[test]
    fn what_follows_an_object_goes_in_with_it() {
        let (mut p, [_, red, title, blue]) = project();
        p.scenes[0].layer_mut(red).unwrap().kind = Kind::Image(ImageProps::new(5, vec2(400.0, 300.0)));
        p.scenes[0].layer_mut(blue).unwrap().follow = Some(crate::Follow { on: red, marks: vec![crate::video::Mark { at: 0.0, x: 0.5, y: 0.5 }], grow: false });
        p.merge(&[red, title]).unwrap();
        assert_eq!(p.scenes[0].layers.len(), 2);
        assert!(p.find(blue).unwrap().follow.is_some());
        p.scenes[0].layers.iter_mut().for_each(|l| crate::follow::remap(l, &[(red, 500)]));
        assert_eq!(p.find(blue).unwrap().follow.as_ref().unwrap().on, 500);
    }

    #[test]
    fn sounds_stay_with_the_layers_of_a_block() {
        let (mut p, [_, red, title, blue]) = project();
        let a = Arc::new(Audio::decode("clap", wav(&vec![[9000; 2]; RATE as usize / 2], RATE)).unwrap());
        let audio = p.keep_audio(a.clone());
        for (id, on) in [(50, Hook::Enter(blue)), (51, Hook::Exit(red))] {
            let mut s = Sound::cue(id, audio, &a, 0.1, 0.0);
            s.cue = Some(Cue { on: Some(on), ..s.cue.unwrap() });
            p.sounds.push(s);
        }
        p.place_cues();
        let struck = |p: &Project| p.sounds.iter().map(|s| (s.struck().unwrap() * 100.0).round() / 100.0).collect::<Vec<_>>();
        assert_eq!(struck(&p), [3.0, 5.0]);
        p.link(&[red, title]);
        p.link(&[blue, 50]);
        let id = p.merge(&[red, title, blue]).unwrap();
        p.place_cues();
        assert_eq!(struck(&p), [3.0, 5.0]);
        // Deux calques liés le restent dedans ; ce qui était lié au dehors l'est au bloc.
        assert_eq!((p.linked(title), p.linked(50)), (&[red, title][..], &[id, 50][..]));
        let l = p.scenes[0].layer_mut(id).unwrap();
        (l.start, l.end) = (l.start + 1.0, l.end + 1.0);
        p.place_cues();
        assert_eq!(struck(&p), [4.0, 6.0]);
        // Ouvert, le bloc a ses bruitages ; refermé, ils reviennent.
        let mut q = p.inside(id).unwrap();
        assert_eq!((struck(&q), q.linked(red)), (vec![2.0, 4.0], &[red, title][..]));
        q.scenes[0].layer_mut(blue).unwrap().start += 0.5;
        p.put_back(id, &q);
        assert_eq!(struck(&p), [4.5, 6.0]);
        assert_eq!((p.linked(title).len(), p.sounds.len()), (2, 2));
        // Rogné hors du bloc, un calque se tait.
        let heard = |p: &Project| p.sounds.iter().filter(|s| !p.unheard(s)).count();
        assert_eq!(heard(&p), 2);
        p.scenes[0].layer_mut(id).unwrap().end = 4.2;
        assert_eq!(heard(&p), 1);
        let l = p.scenes[0].layers.pop().unwrap();
        p.scenes[0].layers.retain(|m| m.id != l.id);
        p.place_cues();
        assert_eq!(p.sounds.len(), 0);
        assert!(!Mix::new(&p).is_silent() || p.sounds.is_empty());
    }

    #[test]
    fn a_block_follows_a_change_of_format() {
        let (mut p, [_, red, title, blue]) = project();
        let id = p.merge(&[red, title, blue]).unwrap();
        let (mut apart, _) = project();
        [&mut p, &mut apart].into_iter().for_each(|p| p.set_size(1080, 1920));
        assert!(p.layer(id).unwrap().is_loose());
        same(&apart, &p);
    }

    #[test]
    fn copies_of_a_scene_do_not_share_the_layers_of_a_block() {
        let (mut p, [_, red, title, blue]) = project();
        p.merge(&[red, title, blue]).unwrap();
        let s = p.clone_scene(0);
        p.scenes.push(s);
        let mut all: Vec<u64> = p.every().iter().map(|l| l.id).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!((n, all.len()), (10, 10));
    }
}
