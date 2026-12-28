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
    /// Calque de tout le film qui passe sous ceux des scènes.
    pub low: bool,
}

impl Place {
    pub(crate) fn meets(&self, a: f64, b: f64) -> bool {
        self.start < b - TOUCH && self.end > a + TOUCH
    }
}

/// Place de tous les calques. Un calque est toujours plus haut que ceux qu'il recouvre.
pub fn places(p: &Project) -> Vec<Place> {
    if p.has_low() {
        return mixed(p);
    }
    let mut out: Vec<Place> = Vec::new();
    for (part, s) in p.parts() {
        let from = p.scene_start(part);
        for l in &s.layers {
            let (start, end) = (from + l.start.max(0.0), from + l.end.min(s.duration));
            let under = out.iter().filter(|o| (part == WHOLE || o.part == part) && o.meets(start, end)).map(|o| o.row + 1).max();
            let row = under.unwrap_or(0).max(l.track.unwrap_or(0) as usize);
            out.push(Place { part, id: l.id, row, start, end, low: false });
        }
    }
    out
}

/// La même chose quand des calques de tout le film passent sous ceux des scènes : chacun est au-dessus de ce qu'il
/// recouvre dans toutes les scènes qu'il traverse.
fn mixed(p: &Project) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for (part, s) in p.parts() {
        let from = p.scene_start(part);
        out.extend(s.layers.iter().map(|l| {
            let (start, end) = (from + l.start.max(0.0), from + l.end.min(s.duration));
            Place { part, id: l.id, row: l.track.unwrap_or(0) as usize, start, end, low: part == WHOLE && l.low }
        }));
    }
    let film: usize = p.scenes.iter().map(|s| s.layers.len()).sum();
    // Dans chaque scène, l'ordre du dessin.
    let mut first = 0;
    let mut piles: Vec<Vec<usize>> = Vec::new();
    for (i, s) in p.scenes.iter().enumerate() {
        let mut pile: Vec<usize> = (first..first + s.layers.len()).collect();
        let (from, to) = (p.scene_start(i), p.scene_start(i) + s.duration);
        for (n, at) in p.slots(i).into_iter().rev().filter(|(n, _)| out[film + n].meets(from, to)) {
            pile.insert(at, film + n);
        }
        first += s.layers.len();
        piles.push(pile);
    }
    // Ce qui pousse un calque dans une scène le pousse aussi dans les autres.
    for _ in 0..=out.len() {
        let mut moved = false;
        for pile in &piles {
            for (k, i) in pile.iter().enumerate() {
                let under = pile[..k].iter().map(|j| out[*j]).filter(|o| o.meets(out[*i].start, out[*i].end)).map(|o| o.row + 1).max();
                if under.is_some_and(|r| r > out[*i].row) {
                    out[*i].row = under.unwrap();
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    for i in film..out.len() {
        let me = out[i];
        if !me.low {
            let under = out[..].iter().enumerate().filter(|(j, o)| (*j < i || o.low) && o.meets(me.start, me.end));
            out[i].row = under.map(|(_, o)| o.row + 1).max().unwrap_or(0).max(me.row);
        }
    }
    out
}

/// Les calques de tout le film à faire passer sous ceux des scènes avec celui qu'on met là sur la piste `row` : ceux
/// qu'il recouvre, et ceux qu'ils recouvrent.
fn sunk(all: &[Place], a: f64, b: f64, row: Option<usize>) -> Vec<u64> {
    let mut out: Vec<Place> = Vec::new();
    let under = |a: f64, b: f64, row: usize| all.iter().filter(move |o| o.part == WHOLE && !o.low && o.row <= row && o.meets(a, b));
    let mut next: Vec<Place> = row.map_or(Vec::new(), |r| under(a, b, r).copied().collect());
    while let Some(o) = next.pop() {
        if !out.contains(&o) {
            out.push(o);
            next.extend(under(o.start, o.end, o.row).copied());
        }
    }
    out.iter().map(|o| o.id).collect()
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
            low: bool,
        }
        let all = places(&self.project);
        let mut list: Vec<Move> = Vec::new();
        for (id, start, row) in moves {
            let Some(me) = all.iter().find(|p| p.id == *id) else { continue };
            let Some(len) = self.project.layer(*id).map(Layer::len) else { continue };
            let a = start.max(0.0);
            list.push(Move { id: *id, part: me.part, to: 0, row: *row, a, b: a + len, low: false });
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
        let mut sink: Vec<u64> = Vec::new();
        for m in &mut list {
            // Posé au-dessus d'un calque de tout le film, il en devient un aussi.
            let over = set.iter().any(|o| o.part == WHOLE && !o.low && o.meets(m.a, m.b) && m.row.is_some_and(|r| o.row <= r));
            m.to = if over { WHOLE } else { self.home(m.a, m.b) };
            // Une transition va où vont les plans qu'elle relie.
            if let Some(to) = shots.iter().find(|s| s.0 == m.id).and_then(|s| went.iter().find(|w| w.0 == s.1)).map(|w| w.1) {
                m.to = to;
            }
            went.push((m.id, m.to));
            // Sous un calque d'une scène, il passe derrière elle au lieu de passer devant tout.
            let above = |o: &Place| (o.part != WHOLE || o.low) && o.meets(m.a, m.b) && m.row.is_none_or(|r| o.row > r);
            m.low = m.to == WHOLE && set.iter().any(above);
            if m.low {
                for id in sunk(&set, m.a, m.b, m.row) {
                    set.iter_mut().filter(|o| o.id == id).for_each(|o| o.low = true);
                    sink.push(id);
                }
            }
            set.push(Place { part: m.to, id: m.id, row: m.row.unwrap_or(0), start: m.a, end: m.b, low: m.low });
        }
        let mixed = self.project.has_low() || list.iter().any(|m| m.low);
        self.hold_rows(&all, |p| mixed || list.iter().any(|m| m.part == p || m.to == p));
        for id in sink.iter().filter(|id| !list.iter().any(|m| m.id == **id)) {
            self.project.whole_mut().layer_mut(*id).into_iter().for_each(|l| l.low = true);
        }
        for m in list.iter_mut() {
            m.low |= m.to == WHOLE && sink.contains(&m.id);
        }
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
            // Une piste déjà prise par un calque qui passe sous la scène : juste au-dessus de lui.
            let busy = here.iter().filter(|o| o.low && !m.low && o.meets(m.a, m.b) && m.row.is_some_and(|r| o.row <= r)).map(|o| o.row + 1).max();
            let track = Some(m.row.unwrap_or(0).max(busy.unwrap_or(0)).min(250) as u8);
            (l.start, l.end, l.low) = (m.a - from, m.b - from, m.low);
            // Tout en bas, il est même sous la première piste.
            l.track = track.filter(|_| !(m.low && m.row.is_none()));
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
        self.sort_rows();
    }

    /// Quand un calque de tout le film passe sous ceux des scènes, l'ordre du dessin y est celui des pistes.
    /// Entre calques qui se recouvrent, c'était déjà le même.
    pub(crate) fn sort_rows(&mut self) {
        if self.project.has_low() {
            self.project.scenes.iter_mut().for_each(|s| s.layers.sort_by_key(|l| l.track.unwrap_or(u8::MAX)));
        }
    }

    /// Fait passer un calque de tout le film, posé sur la piste `row`, sous ceux des scènes qui sont plus haut.
    fn sink(&mut self, all: &[Place], id: u64, a: f64, b: f64, row: usize) {
        let more = sunk(all, a, b, Some(row));
        for l in self.project.whole_mut().layers.iter_mut().filter(|l| l.id == id || more.contains(&l.id)) {
            l.low = true;
        }
    }

    /// Un calque allongé sous les scènes n'y cache pas les titres posés sur sa piste ou plus bas : ils montent.
    /// `was` : le passage où il était déjà.
    fn make_way(&mut self, id: u64, was: (f64, f64)) {
        let all = places(&self.project);
        let Some(me) = all.iter().find(|o| o.id == id).copied().filter(|o| o.low) else { return };
        let mine = self.project.layer(id).and_then(|l| l.track).unwrap_or(0) as usize;
        for i in 0..self.project.scenes.len() {
            let p = &self.project;
            let back = |id: u64| p.layer(id).is_some_and(|l| scene::covers(p, l, l.rest_time() - l.start));
            let hid = all.iter().filter(|o| o.part == i && o.row <= me.row && o.meets(me.start, me.end) && !o.meets(was.0, was.1) && !back(o.id));
            let Some(first) = hid.map(|o| o.row).min() else { continue };
            // Un autre calque du film est déjà pris entre eux, ou lui-même passe devant l'un d'eux : on n'y touche pas.
            let (from, to) = (p.scene_start(i), p.scene_start(i) + p.scenes[i].duration);
            if all.iter().any(|o| o.low && o.id != id && o.row >= first && o.meets(from, to) || o.part == i && (first..=me.row).contains(&o.row) && o.meets(was.0, was.1)) {
                continue;
            }
            for l in &mut self.project.scenes[i].layers {
                l.track = l.track.map(|t| if t as usize >= first { (t as usize + (mine + 1).saturating_sub(first)).min(250) as u8 } else { t });
            }
        }
        self.sort_rows();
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
            l.low &= to == WHOLE;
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
        let (all, here, mixed) = (places(&self.project), self.scene, self.project.has_low());
        self.hold_rows(&all, |p| mixed || p == here);
        self.sort_rows();
    }

    /// Remet la vidéo comme avant le geste en cours, puis tire un bord d'un calque jusqu'à l'instant `t` de la vidéo.
    /// Il peut passer d'une scène à l'autre : ce qui est devant lui reste devant.
    pub fn stretch_clip(&mut self, id: u64, edge: Edge, t: f64) {
        let with = (self.sel, self.with.clone());
        self.rewind_all();
        self.trim_clip(id, edge, t);
        if with.0 == Some(id) {
            self.with = with.1;
        }
        self.trim_linked(id, edge);
    }

    pub fn trim_clip(&mut self, id: u64, edge: Edge, t: f64) {
        let Some(part) = self.project.part_of(id) else { return };
        let last = self.project.scenes.len() - 1;
        let from = self.project.scene_start(part);
        let to = from + self.project.part(part).duration;
        let l = self.project.layer(id).unwrap();
        let (a, b) = (from + l.start, from + l.end);
        let t = if edge == Edge::Start { t.within(0.0, b - 0.1) } else { t.max(a + 0.1) };
        let out = part != WHOLE && (t < from - TOUCH || t > to + TOUCH && part != last);
        if out {
            let all = places(&self.project);
            let me = *all.iter().find(|o| o.id == id).unwrap();
            let (na, nb) = if edge == Edge::Start { (t, b) } else { (a, t) };
            let met = |o: &&Place| o.id != id && o.meets(na, nb);
            // Sous un calque de sa scène, il reste dessous. Une image qui remplit l'écran ne cache pas non plus ce que
            // montrent les scènes voisines ; un logo ou un titre, lui, passe devant.
            let held = all.iter().filter(met).any(|o| (o.part == part || o.low) && o.row > me.row);
            let l = self.project.layer(id).unwrap();
            let full = matches!(l.kind, Kind::Image(_) | Kind::Decor(_)) && scene::covers(&self.project, l, l.rest_time() - l.start);
            let low = held || full && all.iter().filter(met).any(|o| o.part != part && o.part != WHOLE);
            let mixed = low || self.project.has_low();
            self.hold_rows(&all, |p| mixed || p == part || p == WHOLE);
            self.shift_part(id, WHOLE);
            // Derrière ce qui passe déjà plus haut sur tout le film.
            let row = |l: &Layer| all.iter().find(|o| o.id == l.id).map_or(0, |o| o.row);
            self.project.whole_mut().layers.sort_by_key(row);
            if low {
                self.sink(&all, id, na, nb, me.row);
            }
            self.sort_rows();
        } else if part == WHOLE || self.project.has_low() {
            // Ce qu'il va rencontrer reste au-dessus ou en dessous de lui, selon les pistes.
            let (all, mixed) = (places(&self.project), self.project.has_low());
            self.hold_rows(&all, |p| mixed || p == part);
            let row = |l: &Layer| all.iter().find(|o| o.id == l.id).map_or(0, |o| o.row);
            if let Some(w) = &mut self.project.whole {
                w.layers.sort_by_key(row);
            }
            self.sort_rows();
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
        if self.project.has_low() {
            self.make_way(id, (a, b));
        }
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
    fn an_edge_can_be_pulled_over_the_next_scene() {
        let (mut d, [a, b, c]) = doc();
        // Le titre est devant le rectangle du haut : il y reste.
        d.stretch_clip(b, Edge::End, 6.0);
        assert_eq!([a, b, c].map(|i| at(&d, i)), [(0, 0, 0.0, 4.0), (WHOLE, 1, 0.0, 6.0), (0, 2, 1.0, 2.0)]);
        d.rewind();
        d.scene_mut().layers.pop();
        d.absorb();
        d.stretch_clip(b, Edge::End, 6.0);
        assert_eq!((at(&d, b), at(&d, a)), ((WHOLE, 1, 0.0, 6.0), (0, 0, 0.0, 4.0)));
        d.stretch_clip(b, Edge::Start, 1.0);
        assert_eq!(at(&d, b), (0, 1, 1.0, 4.0));
        // Le bout du film recule avec le dernier calque.
        d.scene = 2;
        let e = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        d.absorb();
        d.stretch_clip(e, Edge::End, 13.5);
        assert_eq!((at(&d, e), d.project.duration()), ((2, 0, 8.0, 13.5), 13.5));
    }

    /// Les calques du film, de l'arrière à l'avant, scène par scène.
    fn drawn(d: &Doc, scene: usize) -> Vec<u64> {
        let p = &d.project;
        let mut all: Vec<u64> = p.scenes[scene].layers.iter().map(|l| l.id).collect();
        let whole: Vec<&Layer> = p.whole.iter().flat_map(|w| &w.layers).collect();
        p.slots(scene).into_iter().rev().for_each(|(n, at)| all.insert(at, whole[n].id));
        all.extend(whole.iter().filter(|l| !l.low).map(|l| l.id));
        all
    }

    #[test]
    fn a_long_video_goes_under_the_titles_of_every_scene_without_being_cut() {
        let (mut d, [a, b, c]) = doc();
        // Un titre dans la deuxième scène, sur la première piste.
        d.scene = 1;
        let e = d.insert(Element::Title, None, 0.0);
        d.absorb();
        // Tirée depuis la première scène, la vidéo passe dessous.
        d.stretch_clip(a, Edge::End, 11.0);
        assert_eq!([a, b, c, e].map(|i| at(&d, i)), [(WHOLE, 0, 0.0, 11.0), (0, 1, 0.0, 4.0), (0, 2, 1.0, 2.0), (1, 1, 4.0, 8.0)]);
        assert_eq!((drawn(&d, 0), drawn(&d, 1)), (vec![a, b, c], vec![a, e]));
        // Revenue dans sa scène, elle en fait de nouveau partie.
        d.move_clip(a, 0.0, None);
        assert_eq!(at(&d, a), (0, 0, 0.0, 4.0));
        // Glissée tout en bas à cheval sur deux scènes, elle passe aussi dessous.
        d.move_clip(a, 2.0, None);
        assert_eq!((at(&d, a), at(&d, e).1), ((WHOLE, 0, 2.0, 6.0), 1));
        assert_eq!((drawn(&d, 0), drawn(&d, 1)), (vec![a, b, c], vec![a, e]));
        // Posée au-dessus de tout, elle passe devant.
        d.move_clip(a, 2.0, Some(6));
        assert_eq!((drawn(&d, 0), drawn(&d, 1)), (vec![b, c, a], vec![e, a]));
    }

    #[test]
    fn above_and_under_a_long_video_layers_go_where_they_are_put() {
        let (mut d, [a, b, c]) = doc();
        d.stretch_clip(a, Edge::End, 11.0);
        d.commit();
        // Un titre posé sur la piste de la vidéo se met juste au-dessus d'elle.
        d.scene = 1;
        let e = d.insert(Element::Title, None, 0.0);
        d.absorb();
        d.lay_clip(e, 5.0, Some(0));
        d.commit();
        assert_eq!((at(&d, e).0, at(&d, e).1, drawn(&d, 1)), (1, 1, vec![a, e]));
        // En dessous, il est caché.
        d.move_clip(e, 5.0, None);
        assert_eq!((at(&d, e).1, at(&d, a).1, drawn(&d, 1)), (0, 1, vec![e, a]));
        assert_eq!(drawn(&d, 0), [a, b, c]);
        // « Avancer » et « Reculer » d'un rang.
        d.commit();
        d.sel = Some(a);
        d.enter(a);
        d.stack(true, false);
        assert_eq!(drawn(&d, 0), [b, a, c]);
        d.stack(false, false);
        assert_eq!(drawn(&d, 0), [a, b, c]);
        d.stack(true, true);
        assert_eq!(drawn(&d, 0), [b, c, a]);
        d.stack(false, true);
        assert_eq!((drawn(&d, 0), drawn(&d, 1)), (vec![a, b, c], vec![a, e]));
    }

    #[test]
    fn whatever_is_moved_the_others_keep_their_order() {
        let mut seed = 7u64;
        let mut dice = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        // Vrai si le premier est dessiné sous le second, là où ils se voient ensemble.
        let pairs = |d: &Doc| {
            let mut out = std::collections::BTreeSet::new();
            let all = places(&d.project);
            for i in 0..d.project.scenes.len() {
                let (from, to) = (d.project.scene_start(i), d.project.scene_start(i) + d.project.scenes[i].duration);
                let seen: Vec<&Place> = drawn(d, i).into_iter().map(|id| all.iter().find(|o| o.id == id).unwrap()).filter(|o| o.meets(from, to)).collect();
                for (k, x) in seen.iter().enumerate() {
                    for y in seen[k + 1..].iter().filter(|y| x.start.max(y.start).max(from) < x.end.min(y.end).min(to) - 0.01) {
                        assert!(x.row < y.row, "{x:?} {y:?}");
                        assert!(!out.contains(&(y.id, x.id)));
                        out.insert((x.id, y.id));
                    }
                }
            }
            out
        };
        for round in 0..400 {
            let (mut d, ids) = doc();
            let mut ids = ids.to_vec();
            for s in [1, 1, 2, 2] {
                d.scene = s;
                ids.push(d.insert(Element::Shape(ShapeKind::Rect), None, 0.0));
            }
            d.absorb();
            for step in 0..25 {
                let was = pairs(&d);
                let id = ids[dice(ids.len() as u64) as usize];
                let (start, row) = (dice(20) as f64 * 0.5, dice(7).checked_sub(1).map(|r| r as usize));
                let before = places(&d.project);
                let edge = dice(3) == 0;
                if edge {
                    d.trim_clip(id, Edge::End, start + 1.0);
                } else {
                    d.put_clip(id, start, row);
                }
                d.commit();
                let now = pairs(&d);
                let me = *places(&d.project).iter().find(|o| o.id == id).unwrap();
                for (x, y) in was.iter().filter(|(x, y)| edge || *x != id && *y != id) {
                    assert!(!now.contains(&(*y, *x)), "{round} {step} : {x} passe devant {y} ; {id} vers {start} {row:?} {edge}\n{before:#?}\n{:#?}", places(&d.project));
                }
                if edge {
                    continue;
                }
                assert!((me.start - start).abs() < 1e-6);
                for o in before.iter().filter(|o| o.id != id && o.meets(me.start, me.end)) {
                    let over = row.is_some_and(|r| o.row <= r);
                    let key = if over { (o.id, id) } else { (id, o.id) };
                    assert!(now.contains(&key), "{round} {step} : {id} vers {start} {row:?}, et {o:?} ; {me:?}");
                }
            }
        }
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
    fn a_layer_of_the_whole_film_offers_no_place_for_a_transition_between_scenes() {
        let (mut d, [_, _, c]) = doc();
        d.move_clip(c, 3.5, Some(2));
        assert_eq!(d.scene, WHOLE);
        assert_eq!(d.joints(motion_core::TransitionKind::Fade), []);
        assert!(d.splittable(c).is_err());
    }
}
