//! Les pistes de la timeline : où se range chaque calque du film, et ce qui change quand on le déplace.
//!
//! Le film est fait de scènes bout à bout, mais on ne voit qu'une timeline. Un calque déplacé change de scène
//! tout seul ; à cheval sur deux, il passe dans la partie qui couvre tout le film.

use motion_core::Within;
use crate::doc::{Doc, Media};
use motion_core::captions::Edge;
use motion_core::{Kind, Layer, Project, WHOLE, follow, scene};

/// Écart sous lequel deux passages ne font que se toucher.
const TOUCH: f64 = 1e-3;

/// Un calque dans la timeline : sa partie du film, sa piste, comptée depuis le bas, et son passage dans la vidéo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub part: usize,
    pub id: u64,
    pub row: usize,
    pub start: f64,
    pub end: f64,
}

impl Place {
    pub(crate) fn meets(&self, a: f64, b: f64) -> bool {
        self.start < b - TOUCH && self.end > a + TOUCH
    }
}

/// Place de tous les calques. Un calque est toujours plus haut que ceux qu'il recouvre.
pub fn places(p: &Project) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for (part, s) in p.parts() {
        let from = p.scene_start(part);
        for l in &s.layers {
            let (start, end) = (from + l.start.max(0.0), from + l.end.min(s.duration));
            let under = out.iter().filter(|o| (part == WHOLE || o.part == part) && o.meets(start, end)).map(|o| o.row + 1).max();
            let row = under.unwrap_or(0).max(l.track.unwrap_or(0) as usize);
            out.push(Place { part, id: l.id, row, start, end });
        }
    }
    out
}

/// Fait tenir le passage qui finit en `b` : la vidéo s'allonge s'il le faut, sans rien étirer.
fn make_room(p: &mut Project, b: f64) {
    let last = p.scenes.len() - 1;
    let from = p.scene_start(last);
    let s = &mut p.scenes[last];
    if b > from + s.duration + TOUCH {
        s.duration = b - from;
    }
}

impl Doc {
    /// Remet la vidéo comme avant le geste en cours, puis y déplace un calque : son début va à l'instant `start`
    /// de la vidéo, et lui sur la piste `row`, ou derrière tous les autres.
    pub fn move_clip(&mut self, id: u64, start: f64, row: Option<usize>) {
        self.rewind();
        self.put_clip(id, start, row);
    }

    /// Partie qui peut contenir tout le passage de `a` à `b`.
    fn home(&self, a: f64, b: f64) -> usize {
        let p = &self.project;
        let last = p.scenes.len() - 1;
        let holds = |i: &usize| {
            let from = p.scene_start(*i);
            a >= from - TOUCH && (*i == last || b <= from + p.scenes[*i].duration + TOUCH)
        };
        (0..=last).find(holds).unwrap_or(WHOLE)
    }

    pub fn put_clip(&mut self, id: u64, start: f64, row: Option<usize>) {
        self.put_clips(&[(id, start, row)]);
        self.choose_only(id);
    }

    /// Met chacun de ces calques à son instant et sur sa piste. Ils partent tous avant d'arriver : ils ne se gênent
    /// pas entre eux, et ce qui les accrochait l'un à l'autre tient toujours.
    pub(crate) fn put_clips(&mut self, moves: &[(u64, f64, Option<usize>)]) {
        struct Move {
            id: u64,
            part: usize,
            to: usize,
            row: Option<usize>,
            a: f64,
            b: f64,
        }
        let all = places(&self.project);
        let mut list: Vec<Move> = Vec::new();
        for (id, start, row) in moves {
            let Some(me) = all.iter().find(|p| p.id == *id) else { continue };
            let Some(len) = self.project.layer(*id).map(Layer::len) else { continue };
            let a = start.max(0.0);
            list.push(Move { id: *id, part: me.part, to: 0, row: *row, a, b: a + len });
        }
        // De bas en haut : chacun trouve déjà en place ce qu'il doit recouvrir. Les plans avant leurs transitions.
        let joins = |id: u64, part: usize| {
            let s = self.project.part(part);
            let l = s.layer(id).filter(|l| !roams(l))?;
            crate::join::sides(s, l).map(|l| l.id).find(|id| moves.iter().any(|m| m.0 == *id))
        };
        let shots: Vec<(u64, u64)> = list.iter().filter_map(|m| Some((m.id, joins(m.id, m.part)?))).collect();
        let mut went: Vec<(u64, usize)> = Vec::new();
        let late = |id: u64| shots.iter().any(|s| s.0 == id);
        list.sort_by(|x, y| late(x.id).cmp(&late(y.id)).then(x.row.cmp(&y.row)).then(x.a.total_cmp(&y.a)));
        let mut set: Vec<Place> = all.iter().filter(|o| !list.iter().any(|m| m.id == o.id)).copied().collect();
        let rest = set.len();
        for m in &mut list {
            // Posé au-dessus d'un calque de tout le film, il en devient un aussi.
            let over = set.iter().any(|o| o.part == WHOLE && o.meets(m.a, m.b) && m.row.is_some_and(|r| o.row <= r));
            m.to = if over { WHOLE } else { self.home(m.a, m.b) };
            // Une transition va où vont les plans qu'elle relie.
            if let Some(to) = shots.iter().find(|s| s.0 == m.id).and_then(|s| went.iter().find(|w| w.0 == s.1)).map(|w| w.1) {
                m.to = to;
            }
            went.push((m.id, m.to));
            set.push(Place { part: m.to, id: m.id, row: m.row.unwrap_or(0), start: m.a, end: m.b });
        }
        self.hold_rows(&all, |p| list.iter().any(|m| m.part == p || m.to == p));
        make_room(&mut self.project, list.iter().fold(0.0, |b, m| m.b.max(b)));
        let mut trips: Vec<(usize, usize)> = list.iter().filter(|m| m.part != m.to).map(|m| (m.part, m.to)).collect();
        trips.sort();
        trips.dedup();
        for (from, to) in trips {
            let ids: Vec<u64> = list.iter().filter(|m| (m.part, m.to) == (from, to)).map(|m| m.id).collect();
            self.shift_parts(&ids, from, to);
        }
        for (n, m) in list.iter().enumerate() {
            // Ceux qui sont déjà là : les autres sont encore en route.
            let here = &set[..rest + n];
            let place = |id: u64| here.iter().find(|p| p.id == id);
            self.scene = m.to;
            let from = self.project.scene_start(m.to);
            let ls = &mut self.scene_mut().layers;
            let was = ls.iter().position(|l| l.id == m.id).unwrap();
            let mut l = ls.remove(was);
            (l.start, l.end, l.track) = (m.a - from, m.b - from, Some(m.row.unwrap_or(0).min(250) as u8));
            let below = |o: &Place| m.row.is_some_and(|r| o.row <= r);
            let met = |l: &Layer| place(l.id).filter(|o| o.meets(m.a, m.b));
            // Devant tout ce qu'il recouvre plus bas, derrière tout ce qui le recouvre.
            let bounds = |ls: &[Layer]| {
                let low = ls.iter().rposition(|l| met(l).is_some_and(below)).map(|i| i + 1);
                (low, ls.iter().position(|l| met(l).is_some_and(|o| !below(o))))
            };
            if let (Some(low), Some(high)) = bounds(ls)
                && low > high
            {
                // L'ordre du dessin ne compte qu'entre calques qui se recouvrent : celui des pistes donne la même image.
                let row = |id: u64| place(id).or_else(|| all.iter().find(|p| p.id == id)).map_or(0, |o| o.row);
                ls.sort_by_key(|l| row(l.id));
            }
            let (low, high) = bounds(ls);
            // Sans personne à croiser, il garde son rang.
            let i = low.or(high).unwrap_or(if m.to == m.part { was } else { ls.len() }).min(ls.len());
            let away = l.away;
            ls.insert(i, l);
            if m.to != m.part || i != was {
                self.settle_away(i, away);
            }
        }
    }

    /// Passe un calque dans une autre partie, au même instant de la vidéo et devant tout le monde.
    fn shift_part(&mut self, id: u64, to: usize) {
        if let Some(from) = self.project.part_of(id) {
            self.shift_parts(&[id], from, to);
        }
    }

    /// Passe ces calques ensemble dans une autre partie, au même instant de la vidéo et devant tout le monde.
    /// Entre eux et les autres, plus rien ne se suit : ce qui était accroché reste où il est.
    pub(crate) fn shift_parts(&mut self, ids: &[u64], from: usize, to: usize) {
        if from == to {
            return;
        }
        if to == WHOLE {
            self.project.whole_mut();
        }
        let now = ids.first().and_then(|id| self.project.layer(*id)).map_or(0.0, |l| l.rest_time());
        self.project.unhook_from(from, ids, now);
        let away = |l: &&Layer| l.follow.as_ref().is_some_and(|f| !ids.contains(&f.on));
        let anchors: Vec<_> = ids
            .iter()
            .map(|id| {
                let l = self.project.layer(*id).filter(away)?;
                follow::anchor(&self.project, l, l.rest_time() - l.start)
            })
            .collect();
        let by = self.project.scene_start(from) - self.project.scene_start(to);
        let s = self.project.part_mut(from);
        if let Some(c) = &mut s.camera {
            c.focus.retain(|f| !ids.contains(&f.on));
        }
        let mut gone = Vec::new();
        for (id, at) in ids.iter().zip(anchors) {
            let i = s.index_of(*id).unwrap();
            let mut l = s.layers.remove(i);
            if let Some(at) = at {
                l.unhook(at);
            }
            (l.start, l.end) = (l.start + by, l.end + by);
            gone.push(l);
        }
        self.project.part_mut(to).layers.extend(gone);
    }

    /// Chaque calque de ces parties reste sur sa piste, même si ce qui le poussait s'en va.
    fn hold_rows(&mut self, all: &[Place], parts: impl Fn(usize) -> bool) {
        for o in all.iter().filter(|o| parts(o.part)) {
            if let Some(l) = self.project.part_mut(o.part).layer_mut(o.id) {
                l.track = Some(o.row.min(250) as u8);
            }
        }
    }

    /// Avant de retirer un calque : les autres ne tombent pas dans le vide qu'il laisse.
    pub fn keep_rows(&mut self) {
        let (all, here) = (places(&self.project), self.scene);
        self.hold_rows(&all, |p| p == here);
    }

    /// Remet la vidéo comme avant le geste en cours, puis tire un bord d'un calque jusqu'à l'instant `t` de la vidéo.
    /// Faux s'il a buté sur la fin de sa partie, retenu par ce qui passe devant lui.
    pub fn stretch_clip(&mut self, id: u64, edge: Edge, t: f64) -> bool {
        let with = (self.sel, self.with.clone());
        self.rewind_all();
        let ok = self.trim_clip(id, edge, t);
        if with.0 == Some(id) {
            self.with = with.1;
        }
        self.trim_linked(id, edge);
        ok
    }

    pub fn trim_clip(&mut self, id: u64, edge: Edge, t: f64) -> bool {
        let Some(part) = self.project.part_of(id) else { return true };
        let last = self.project.scenes.len() - 1;
        let from = self.project.scene_start(part);
        let to = from + self.project.part(part).duration;
        let l = self.project.layer(id).unwrap();
        let (a, b) = (from + l.start, from + l.end);
        let mut t = if edge == Edge::Start { t.within(0.0, b - 0.1) } else { t.max(a + 0.1) };
        let out = part != WHOLE && (t < from - TOUCH || t > to + TOUCH && part != last);
        // Rien devant lui : il peut passer par-dessus la scène voisine sans que l'image change ici.
        let i = self.project.part(part).index_of(id).unwrap();
        let free = !self.project.part(part).layers[i + 1..].iter().any(|o| from + o.start < b - TOUCH && from + o.end > a + TOUCH);
        if out && free {
            let all = places(&self.project);
            self.hold_rows(&all, |p| p == part || p == WHOLE);
            self.shift_part(id, WHOLE);
        } else if out {
            t = t.within(from, to);
        }
        if edge == Edge::End {
            make_room(&mut self.project, t);
        }
        self.enter(id);
        let from = self.project.scene_start(self.scene);
        self.sel = Some(id);
        if let Some(l) = self.layer_mut() {
            match edge {
                Edge::Start => l.trim_start(t - from),
                Edge::End => l.end = (t - from).max(l.start + 0.1),
            }
        }
        self.project.fit_blocks();
        !out || free
    }

    /// Calques d'une piste.
    fn on_row(&self, row: usize) -> Vec<Place> {
        places(&self.project).into_iter().filter(|o| o.row == row).collect()
    }

    /// Montre ou cache une piste entière, la verrouille ou la libère.
    pub fn set_row(&mut self, row: usize, change: impl Fn(&mut Layer)) {
        for o in self.on_row(row) {
            self.project.part_mut(o.part).layer_mut(o.id).into_iter().for_each(&change);
        }
    }
}

/// Durée d'un titre ou d'une photo qu'on pose sur la timeline.
pub const STAY: f64 = 5.0;

/// Dans une scène plus longue, ce qu'on ajoute commence à la tête de lecture ; dans une plus courte, il dure autant qu'elle.
const LONG: f64 = 10.0;

impl Doc {
    /// Pose un calque tout neuf à l'instant `t` de la vidéo : une vidéo dure ce qu'elle dure, le reste quelques secondes.
    pub fn lay_clip(&mut self, id: u64, t: f64, row: Option<usize>) {
        let rest = self.project.scene_start(self.scene) + self.scene().duration - t;
        let own = self.scene().layer(id).and_then(|l| self.video_of(l)).map(|v| v.duration);
        // Il s'arrête avec la scène, s'il a le temps d'y être vu.
        let len = own.unwrap_or(if rest < 1.0 { STAY } else { rest.min(STAY) });
        if let Some(l) = self.scene_mut().layer_mut(id) {
            l.end = l.start + len;
        }
        self.put_clip(id, t, row);
    }

    /// Un calque qu'on vient d'ajouter à une longue scène commence à la tête de lecture, devant ce qu'on y voit.
    pub fn settle_new(&mut self, id: u64, t: f64) {
        if self.scene().duration <= LONG {
            return;
        }
        let from = self.project.scene_start(self.scene);
        let video = self.scene().layer(id).is_some_and(|l| self.video_of(l).is_some());
        let last = from + self.scene().duration - if video { 0.0 } else { STAY };
        let t = t.within(from, last.max(from));
        self.lay_clip(id, t, self.over(id, t, video));
    }

    /// Piste juste au-dessus de ce qu'on voit à l'instant `t` : une vidéo passe devant les autres images, et derrière les titres.
    fn over(&self, id: u64, t: f64, video: bool) -> Option<usize> {
        let hides = |id: u64| {
            let p = &self.project;
            p.layer(id).is_some_and(|l| matches!(l.kind, Kind::Image(_)) && scene::covers(p, l, l.rest_time() - l.start))
        };
        let met = places(&self.project).into_iter().filter(|o| o.id != id && o.start <= t && o.end > t);
        let top = met.filter(|o| !video || hides(o.id)).map(|o| o.row).max();
        top.or((!video).then_some(0))
    }

    /// Dans une longue scène, ce qu'on colle va à la tête de lecture, avec sa durée.
    pub fn settle_pasted(&mut self, id: u64, t: f64) {
        if self.scene().duration > LONG {
            self.put_clip(id, t, self.over(id, t, false));
        }
    }

    /// Ajoute une photo ou une vidéo comme une scène à part, à cette place dans la suite.
    pub fn add_plan(&mut self, m: Media, at: usize) -> u64 {
        let (name, photo) = (m.name(), matches!(m, Media::Image(_)));
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let (iw, ih) = m.size();
        self.add_scene(at);
        let s = self.scene_mut();
        (s.name, s.duration) = (name, STAY);
        let id = self.import(m, None, None, 0.0);
        if photo && let Some(Kind::Image(p)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            // Au format de la vidéo, elle remplit l'image ; sinon elle tient en entier.
            let (kx, ky) = (w / iw, h / ih);
            let k = if (0.8..=1.25).contains(&(kx / ky)) { kx.max(ky) } else { kx.min(ky) };
            p.size = motion_core::vec2(iw * k, ih * k).into();
        }
        id
    }

    /// Pose une vidéo juste après la dernière de la scène ouverte, sur la même piste, s'il y reste de la place.
    pub fn chain(&mut self, m: &Media) -> Option<u64> {
        let Media::Video(v) = m else { return None };
        let (p, s) = (&self.project, self.scene());
        let backs = |l: &&Layer| self.video_of(l).is_some() && scene::covers(p, l, l.rest_time() - l.start);
        let last = s.layers.iter().filter(backs).max_by(|a, b| a.end.total_cmp(&b.end))?;
        // Au milieu du montage, elle ne déborde pas sur la scène d'après.
        let long = if self.scene + 1 == p.scenes.len() { 0.0 } else { v.duration };
        if self.scene == WHOLE || last.end + long.max(TOUCH) > s.duration {
            return None;
        }
        let (all, t) = (places(p), p.scene_start(self.scene) + last.end);
        let row = all.iter().find(|o| o.id == last.id)?.row;
        if all.iter().any(|o| o.row == row && o.id != last.id && o.meets(t, t + v.duration)) {
            return None;
        }
        let id = self.import(m.clone(), None, None, 0.0);
        self.lay_clip(id, t, Some(row));
        Some(id)
    }

    /// Vrai si la vidéo n'a encore rien dedans.
    pub fn bare(&self) -> bool {
        self.project.scenes.len() == 1 && self.project.layers().next().is_none()
    }
}

/// Un calque qu'on déplace librement dans la timeline. Une transition reste sur sa coupe.
pub fn roams(l: &Layer) -> bool {
    !matches!(l.kind, Kind::Pass(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Element;
    use motion_core::{Aspect, Color, Fill, Scene, ShapeKind};

    /// Trois scènes de 4 s ; dans la première, deux rectangles l'un sur l'autre et un titre court.
    fn doc() -> (Doc, [u64; 3]) {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 4.0;
        for n in ["deux", "trois"] {
            let id = p.new_id();
            p.scenes.push(Scene::new(id, n, 4.0, Fill::solid(Color::WHITE)));
        }
        let mut d = Doc::new(p, None);
        let ids = [0.0, 0.0, 1.0].map(|t| d.insert(Element::Shape(ShapeKind::Rect), None, t));
        d.scene_mut().layer_mut(ids[2]).unwrap().end = 2.0;
        d.absorb();
        (d, ids)
    }

    fn at(d: &Doc, id: u64) -> (usize, usize, f64, f64) {
        let p = places(&d.project).into_iter().find(|p| p.id == id).unwrap();
        (p.part, p.row, p.start, p.end)
    }

    #[test]
    fn a_layer_sits_above_what_it_covers() {
        let (mut d, [a, b, c]) = doc();
        assert_eq!([a, b, c].map(|i| at(&d, i).1), [0, 1, 2]);
        // Sans personne dessous, il descend, sauf si on l'a posé plus haut.
        d.scene_mut().layer_mut(b).unwrap().start = 2.0;
        assert_eq!(at(&d, c).1, 1);
        d.scene_mut().layer_mut(c).unwrap().track = Some(5);
        assert_eq!(at(&d, c).1, 5);
        // Une autre scène a ses propres piles : on repart d'en bas.
        d.scene = 1;
        let e = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        assert_eq!(at(&d, e), (1, 0, 4.0, 8.0));
    }

    #[test]
    fn a_layer_goes_from_one_scene_to_another() {
        let (mut d, [a, b, c]) = doc();
        d.move_clip(c, 5.5, Some(0));
        assert_eq!((at(&d, c), d.scene, d.sel), ((1, 0, 5.5, 6.5), 1, Some(c)));
        assert_eq!([a, b].map(|i| at(&d, i).1), [0, 1]);
        // Le même geste, plus loin : tout repart de l'état d'avant, rien ne traîne.
        d.move_clip(c, 1.0, Some(2));
        assert_eq!((at(&d, c), d.project.whole.is_none()), ((0, 2, 1.0, 2.0), true));
        assert_eq!(d.scene().index_of(c), Some(2));
    }

    #[test]
    fn across_a_cut_it_belongs_to_the_whole_film() {
        let (mut d, [_, _, c]) = doc();
        d.move_clip(c, 3.5, Some(2));
        assert_eq!((at(&d, c), d.scene), ((WHOLE, 2, 3.5, 4.5), WHOLE));
        d.commit();
        // Revenu dans une seule scène, il y retourne.
        d.move_clip(c, 9.0, Some(0));
        d.tidy();
        assert_eq!((at(&d, c), d.scene, d.project.whole.is_none()), ((2, 0, 9.0, 10.0), 2, true));
    }

    #[test]
    fn above_a_layer_of_the_whole_film_one_joins_it() {
        let (mut d, [_, b, c]) = doc();
        d.move_clip(c, 3.5, Some(2));
        d.commit();
        d.move_clip(b, 0.0, Some(3));
        assert_eq!((at(&d, b), at(&d, c).1), ((WHOLE, 3, 0.0, 4.0), 2));
        d.move_clip(b, 0.0, Some(1));
        assert_eq!(at(&d, b), (0, 1, 0.0, 4.0));
    }

    #[test]
    fn a_busy_track_puts_it_just_above_and_the_bottom_behind_everything() {
        let (mut d, [a, b, c]) = doc();
        d.move_clip(c, 1.0, Some(0));
        assert_eq!([a, c, b].map(|i| at(&d, i).1), [0, 1, 2]);
        assert_eq!([a, c, b].map(|i| d.scene().index_of(i)), [Some(0), Some(1), Some(2)]);
        d.move_clip(c, 1.0, None);
        assert_eq!([c, a, b].map(|i| at(&d, i).1), [0, 1, 2]);
        assert_eq!(d.scene().index_of(c), Some(0));
    }

    #[test]
    fn past_the_end_the_film_gets_longer_and_nothing_else_moves() {
        let (mut d, [a, _, c]) = doc();
        d.scene = 2;
        let e = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        d.absorb();
        d.move_clip(c, 14.0, Some(0));
        assert_eq!((at(&d, c), d.project.duration()), ((2, 0, 14.0, 15.0), 15.0));
        assert_eq!((at(&d, a).3, at(&d, e).3), (4.0, 12.0));
        d.move_clip(c, 1.0, Some(2));
        assert_eq!(d.project.duration(), 12.0);
    }

    #[test]
    fn an_edge_pulled_over_the_next_scene_needs_nothing_in_front() {
        let (mut d, [a, b, _]) = doc();
        // Le rectangle du haut n'a que le titre devant lui, et il gêne.
        assert!(!d.stretch_clip(b, Edge::End, 6.0));
        assert_eq!(at(&d, b), (0, 1, 0.0, 4.0));
        d.scene_mut().layers.pop();
        d.absorb();
        assert!(d.stretch_clip(b, Edge::End, 6.0));
        assert_eq!((at(&d, b), at(&d, a)), ((WHOLE, 1, 0.0, 6.0), (0, 0, 0.0, 4.0)));
        assert!(d.stretch_clip(b, Edge::Start, 1.0));
        assert_eq!(at(&d, b), (0, 1, 1.0, 4.0));
        // Le bout du film recule avec le dernier calque.
        d.scene = 2;
        let e = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        d.absorb();
        assert!(d.stretch_clip(e, Edge::End, 13.5));
        assert_eq!((at(&d, e), d.project.duration()), ((2, 0, 8.0, 13.5), 13.5));
    }

    #[test]
    fn what_followed_a_layer_that_leaves_stays_in_place() {
        let (mut d, [a, _, c]) = doc();
        let place = d.scene().layer(c).unwrap().pos.v;
        let l = d.scene_mut().layer_mut(c).unwrap();
        l.follow = Some(motion_core::Follow { on: a, marks: Vec::new(), grow: false });
        d.absorb();
        d.move_clip(c, 5.0, Some(0));
        let l = d.scene().layer(c).unwrap();
        // Faute d'objet à suivre, sa place était comptée depuis le milieu de l'image.
        assert_eq!((l.follow.is_none(), l.pos.v), (true, motion_core::vec2(place.x + 960.0, place.y + 540.0)));
    }

    #[test]
    fn a_whole_track_is_hidden_or_locked_at_once() {
        let (mut d, [a, _, c]) = doc();
        d.move_clip(c, 5.0, Some(0));
        d.set_row(0, |l| l.visible = false);
        assert_eq!([a, c].map(|i| d.project.layer(i).unwrap().visible), [false, false]);
        // Retirer celui du bas ne fait pas tomber les autres.
        let (mut d, [a, b, _]) = doc();
        d.sel = Some(a);
        d.delete(0.0);
        assert_eq!(at(&d, b).1, 1);
    }

    /// Une seule scène de 60 s, avec une vidéo qui la remplit.
    fn film() -> (Doc, u64) {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 60.0;
        let mut d = Doc::new(p, None);
        let back = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        d.absorb();
        (d, back)
    }

    #[test]
    fn in_a_long_scene_a_title_starts_at_the_playhead() {
        let (mut d, _) = film();
        let id = d.insert(Element::Title, None, 0.0);
        d.settle_new(id, 20.0);
        assert_eq!(at(&d, id), (0, 1, 20.0, 25.0));
        // Près de la fin, il tient encore en entier, et la vidéo ne s'allonge pas.
        let id = d.insert(Element::Title, None, 0.0);
        d.settle_new(id, 59.9);
        assert_eq!((at(&d, id), d.project.duration()), ((0, 1, 55.0, 60.0), 60.0));
        // Collé, il va aussi à la tête de lecture.
        d.copy(0.0);
        d.paste(30.0);
        assert_eq!(at(&d, d.sel.unwrap()), (0, 1, 30.0, 35.0));
    }

    #[test]
    fn in_a_short_scene_it_lasts_as_long_as_the_scene() {
        let (mut d, _) = doc();
        let id = d.insert(Element::Title, None, 0.0);
        d.settle_new(id, 2.0);
        assert_eq!(at(&d, id), (0, 3, 0.0, 4.0));
    }

    #[test]
    fn what_is_dropped_on_a_track_goes_there() {
        let (mut d, back) = film();
        let id = d.insert(Element::Title, None, 0.0);
        d.lay_clip(id, 12.5, Some(4));
        assert_eq!(at(&d, id), (0, 4, 12.5, 17.5));
        let id = d.insert(Element::Title, None, 0.0);
        d.lay_clip(id, 60.0, Some(0));
        assert_eq!((at(&d, id), d.project.duration()), ((0, 0, 60.0, 65.0), 65.0));
        assert_eq!(at(&d, back), (0, 0, 0.0, 60.0));
    }

    #[test]
    fn a_photo_or_a_video_becomes_a_scene_of_its_own() {
        let (mut d, _) = film();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/");
        let v = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mp4"));
        let v = v.map(|p| motion_core::Video::open(&p)).find_map(Result::ok).unwrap();
        let long = v.duration;
        d.add_plan(Media::Video(std::sync::Arc::new(v)), 1);
        assert_eq!((d.project.scenes.len(), d.scene), (2, 1));
        assert!((d.scene().duration - long).abs() < 1e-6);
        let mut px = motion_core::tiny_skia::Pixmap::new(1600, 900).unwrap();
        px.fill(motion_core::tiny_skia::Color::BLACK);
        let photo = motion_core::Asset::decode("Photo", px.encode_png().unwrap()).unwrap();
        let id = d.add_plan(Media::Image(std::sync::Arc::new(photo)), 0);
        assert_eq!((at(&d, id), d.scene().name.as_str()), ((0, 0, 0.0, 5.0), "Photo"));
        let Kind::Image(i) = &d.project.layer(id).unwrap().kind else { panic!() };
        assert_eq!((i.size.v.x.round(), i.size.v.y.round()), (1920.0, 1080.0));
    }

    #[test]
    fn a_layer_of_the_whole_film_offers_no_place_for_a_transition() {
        let (mut d, [_, _, c]) = doc();
        d.move_clip(c, 3.5, Some(2));
        assert_eq!(d.scene, WHOLE);
        assert_eq!(d.joints(motion_core::TransitionKind::Fade), []);
        assert!(d.splittable(c).is_err());
    }
}
