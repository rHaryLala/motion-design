//! Les pistes de la timeline : où se range chaque calque du film, et ce qui change quand on le déplace.

use motion_core::Within;
use crate::doc::{Doc, Media};
use motion_core::captions::Edge;
use motion_core::{Kind, Layer, Project, scene};

/// Écart sous lequel deux passages ne font que se toucher.
const TOUCH: f64 = 1e-3;

/// Un calque dans la timeline : sa piste, comptée depuis le bas, et son passage dans la vidéo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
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
    for l in p.scenes.first().iter().flat_map(|s| &s.layers) {
        let (start, end) = (l.start.max(0.0), l.end);
        let under = out.iter().filter(|o| o.meets(start, end)).map(|o| o.row + 1).max();
        let row = under.unwrap_or(0).max(l.track.unwrap_or(0) as usize);
        out.push(Place { id: l.id, row, start, end });
    }
    out
}

/// Vrai si ce calque remplit l'image : un fond, une vidéo ou une photo entière, un décor.
pub fn fills(p: &Project, l: &Layer) -> bool {
    match l.kind {
        Kind::Ground => true,
        Kind::Image(_) | Kind::Decor(_) => scene::covers(p, l, l.rest_time() - l.start),
        _ => false,
    }
}

impl Doc {
    /// Remet la vidéo comme avant le geste en cours, puis y déplace un calque : son début va à l'instant `start`
    /// de la vidéo, et lui sur la piste `row`, ou derrière tous les autres.
    pub fn move_clip(&mut self, id: u64, start: f64, row: Option<usize>) {
        self.rewind();
        self.put_clip(id, start, row);
    }

    pub fn put_clip(&mut self, id: u64, start: f64, row: Option<usize>) {
        self.put_clips(&[(id, start, row)]);
        self.choose_only(id);
    }

    /// Met chacun de ces calques à son instant et sur sa piste. Ils partent tous avant d'arriver : ils ne se gênent
    /// pas entre eux.
    pub(crate) fn put_clips(&mut self, moves: &[(u64, f64, Option<usize>)]) {
        struct Move {
            id: u64,
            row: Option<usize>,
            a: f64,
            b: f64,
        }
        let all = places(&self.project);
        let mut list: Vec<Move> = Vec::new();
        for (id, start, row) in moves {
            let Some(len) = self.project.layer(*id).map(Layer::len) else { continue };
            let a = start.max(0.0);
            list.push(Move { id: *id, row: *row, a, b: a + len });
        }
        // De bas en haut : chacun trouve déjà en place ce qu'il doit recouvrir. Les plans avant leurs transitions.
        let late = |id: u64| {
            let s = self.scene();
            s.layer(id).filter(|l| !roams(l)).is_some_and(|l| crate::join::sides(s, l).any(|l| moves.iter().any(|m| m.0 == l.id)))
        };
        let late: Vec<u64> = list.iter().map(|m| m.id).filter(|id| late(*id)).collect();
        list.sort_by(|x, y| late.contains(&x.id).cmp(&late.contains(&y.id)).then(x.row.cmp(&y.row)).then(x.a.total_cmp(&y.a)));
        let mut here: Vec<Place> = all.iter().filter(|o| !list.iter().any(|m| m.id == o.id)).copied().collect();
        self.hold_rows(&all);
        for m in &list {
            let ls = &mut self.scene_mut().layers;
            let was = ls.iter().position(|l| l.id == m.id).unwrap();
            let mut l = ls.remove(was);
            l.track = Some(m.row.unwrap_or(0).min(250) as u8);
            (l.start, l.end) = (m.a, m.b);
            let below = |o: &Place| m.row.is_some_and(|r| o.row <= r);
            let met = |l: &Layer| here.iter().find(|p| p.id == l.id).filter(|o| o.meets(m.a, m.b));
            // Devant tout ce qu'il recouvre plus bas, derrière tout ce qui le recouvre.
            let bounds = |ls: &[Layer]| {
                let low = ls.iter().rposition(|l| met(l).is_some_and(below)).map(|i| i + 1);
                (low, ls.iter().position(|l| met(l).is_some_and(|o| !below(o))))
            };
            if let (Some(low), Some(high)) = bounds(ls)
                && low > high
            {
                // L'ordre du dessin ne compte qu'entre calques qui se recouvrent : celui des pistes donne la même image.
                sort(ls, &[&here[..], &all[..]].concat());
            }
            let (low, high) = bounds(ls);
            // Sans personne à croiser, il garde son rang.
            let i = low.or(high).unwrap_or(was).min(ls.len());
            let away = l.away;
            ls.insert(i, l);
            here.push(Place { id: m.id, row: m.row.unwrap_or(0), start: m.a, end: m.b });
            if i != was {
                self.settle_away(i, away);
            }
        }
        self.project.fit_length();
    }

    /// Chaque calque reste sur sa piste, même si ce qui le poussait s'en va.
    fn hold_rows(&mut self, all: &[Place]) {
        for o in all {
            if let Some(l) = self.scene_mut().layer_mut(o.id) {
                l.track = Some(o.row.min(250) as u8);
            }
        }
    }

    /// Avant de retirer un calque : les autres ne tombent pas dans le vide qu'il laisse.
    pub fn keep_rows(&mut self) {
        self.hold_rows(&places(&self.project));
    }

    /// Remet la vidéo comme avant le geste en cours, puis tire un bord d'un calque jusqu'à l'instant `t` de la vidéo.
    pub fn stretch_clip(&mut self, id: u64, edge: Edge, t: f64) {
        let with = (self.sel, self.with.clone());
        self.rewind_all();
        self.trim_clip(id, edge, t);
        if with.0 == Some(id) {
            self.with = with.1;
        }
        self.trim_linked(id, edge);
    }

    /// Tire un bord d'un calque. Il reste sur sa piste, et tout ce qui est plus haut reste devant lui.
    pub fn trim_clip(&mut self, id: u64, edge: Edge, t: f64) {
        let Some((a, b)) = self.project.layer(id).map(|l| (l.start, l.end)) else { return };
        let t = if edge == Edge::Start { t.within(0.0, b - 0.1) } else { t.max(a + 0.1) };
        let all = places(&self.project);
        let (na, nb) = if edge == Edge::Start { (t, b) } else { (a, t) };
        if all.iter().any(|o| o.id != id && o.meets(na, nb) && !o.meets(a, b)) {
            self.hold_rows(&all);
            // Sur sa propre piste, une image entière passe derrière ce qu'elle rencontre ; un titre passe devant.
            let full = self.project.layer(id).is_some_and(|l| fills(&self.project, l));
            let ls = &mut self.scene_mut().layers;
            sort(ls, &all);
            let me = ls.iter().position(|l| l.id == id).unwrap();
            let l = ls.remove(me);
            let mate = |o: &Layer| o.track == l.track;
            let i = if full { ls.iter().position(mate) } else { ls.iter().rposition(mate).map(|i| i + 1) };
            ls.insert(i.unwrap_or(me), l);
        }
        self.sel = Some(id);
        if let Some(l) = self.layer_mut() {
            match edge {
                Edge::Start => l.trim_start(t),
                Edge::End => l.stretch_to(t),
            }
        }
        self.project.fit_blocks();
        self.project.fit_length();
    }

    /// Calques d'une piste.
    fn on_row(&self, row: usize) -> Vec<Place> {
        places(&self.project).into_iter().filter(|o| o.row == row).collect()
    }

    /// Montre ou cache une piste entière, la verrouille ou la libère.
    pub fn set_row(&mut self, row: usize, change: impl Fn(&mut Layer)) {
        for o in self.on_row(row) {
            self.scene_mut().layer_mut(o.id).into_iter().for_each(&change);
        }
    }
}

/// Range des calques dans l'ordre de leurs pistes.
fn sort(ls: &mut [Layer], all: &[Place]) {
    ls.sort_by_key(|l| all.iter().find(|p| p.id == l.id).map_or(0, |o| o.row));
}

/// Durée d'un titre ou d'une photo qu'on pose sur la timeline.
pub const STAY: f64 = 5.0;

impl Doc {
    /// Pose un calque tout neuf à l'instant `t` de la vidéo : une vidéo dure ce qu'elle dure, le reste quelques secondes.
    pub fn lay_clip(&mut self, id: u64, t: f64, row: Option<usize>) {
        self.lift(id);
        let Some(l) = self.scene().layer(id) else { return };
        let len = self.video_of(l).map_or(STAY, |v| v.duration);
        let l = self.scene_mut().layer_mut(id).unwrap();
        l.stretch_to(l.start + len);
        self.put_clip(id, t, row);
    }

    /// Un calque neuf ne pousse personne avant d'avoir trouvé sa piste.
    fn lift(&mut self, id: u64) {
        let ls = &mut self.scene_mut().layers;
        if let Some(i) = ls.iter().position(|l| l.id == id) {
            let l = ls.remove(i);
            ls.push(l);
        }
    }

    /// Un calque qu'on vient d'ajouter commence à la tête de lecture, devant ce qu'on y voit. Un fond ou un décor
    /// se range derrière.
    pub fn settle_new(&mut self, id: u64, t: f64) {
        let Some(l) = self.scene().layer(id) else { return };
        let len = self.video_of(l).map_or(STAY, |v| v.duration);
        let under = matches!(l.kind, Kind::Decor(_) | Kind::Ground);
        self.lift(id);
        let l = self.scene().layer(id).unwrap();
        match l.kind {
            Kind::Adjust(_) => {
                // Il agit sur ce qu'il recouvre : posé d'un clic, sur toute la vidéo.
                let rest = self.scene().layers.iter().filter(|l| l.id != id && !l.is_tool()).map(|l| l.end).fold(0.0, f64::max);
                let len = if rest > 0.0 { rest } else { STAY };
                let l = self.scene_mut().layer_mut(id).unwrap();
                l.stretch_to(l.start + len);
                self.put_clip(id, 0.0, self.over(id, 0.0, len, false));
            }
            _ if under => {
                // Sur un fond, il l'habille d'un bout à l'autre ; sinon il va tout en bas, sous tout le film.
                let on = places(&self.project).into_iter().filter(|o| o.id != id && o.start <= t && o.end > t);
                let ground = |o: &Place| self.project.layer(o.id).is_some_and(|l| matches!(l.kind, Kind::Ground));
                let on = on.filter(ground).max_by_key(|o| o.row);
                let rest = self.scene().layers.iter().filter(|l| l.id != id && !l.is_tool()).map(|l| l.end).fold(0.0, f64::max);
                let (a, b) = on.map_or((0.0, if rest > 0.0 { rest } else { STAY }), |o| (o.start, o.end));
                let l = self.scene_mut().layer_mut(id).unwrap();
                l.stretch_to(l.start + b - a);
                self.put_clip(id, a, on.map(|o| o.row));
            }
            _ => {
                let video = self.video_of(l).is_some();
                self.lay_clip(id, t, self.over(id, t, len, video));
            }
        }
    }

    /// Piste juste au-dessus de ce qu'on voit à partir de l'instant `t` : une vidéo passe devant les autres images, et
    /// derrière les titres.
    pub(crate) fn over(&self, id: u64, t: f64, len: f64, video: bool) -> Option<usize> {
        let hides = |id: u64| self.project.layer(id).is_some_and(|l| fills(&self.project, l));
        let met = places(&self.project).into_iter().filter(|o| o.id != id && o.meets(t, t + len));
        let top = met.filter(|o| !video || hides(o.id)).map(|o| o.row).max();
        top.or((!video).then_some(0))
    }

    /// Ce qu'on colle va à la tête de lecture, avec sa durée.
    pub fn settle_pasted(&mut self, id: u64, t: f64) {
        let len = self.scene().layer(id).map_or(STAY, Layer::len);
        self.put_clip(id, t, self.over(id, t, len, false));
    }

    /// Montre une photo comme un plan : elle remplit l'image si elle en a à peu près le format, sinon elle tient en
    /// entier.
    pub fn fit_frame(&mut self, id: u64) {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let Some(Media::Image(a)) = self.scene().layer(id).and_then(|l| self.media_of(l)) else { return };
        let (iw, ih) = (a.image.width() as f32, a.image.height() as f32);
        if let Some(Kind::Image(p)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            let (kx, ky) = (w / iw, h / ih);
            let k = if (0.8..=1.25).contains(&(kx / ky)) { kx.max(ky) } else { kx.min(ky) };
            p.size = motion_core::vec2(iw * k, ih * k).into();
        }
    }

    /// Pose une vidéo juste après la dernière, sur la même piste, ou plus haut s'il n'y a pas la place. Rien si aucune
    /// vidéo ne remplit encore l'image.
    pub fn chain(&mut self, m: &Media) -> Option<u64> {
        let Media::Video(v) = m else { return None };
        let backs = |l: &&Layer| self.video_of(l).is_some() && fills(&self.project, l);
        let last = self.scene().layers.iter().filter(backs).max_by(|a, b| a.end.total_cmp(&b.end))?;
        let (all, t) = (places(&self.project), last.end);
        let row = all.iter().find(|o| o.id == last.id)?.row;
        let busy = all.iter().any(|o| o.row == row && o.id != last.id && o.meets(t, t + v.duration));
        let id = self.import(m.clone(), None, None, 0.0);
        let row = if busy { self.over(id, t, v.duration, true) } else { Some(row) };
        self.lay_clip(id, t, row);
        Some(id)
    }

    /// Vrai si la vidéo n'a encore rien dedans.
    pub fn bare(&self) -> bool {
        self.scene().layers.is_empty()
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
    use motion_core::{Aspect, ShapeKind};

    /// Deux rectangles de 4 s l'un sur l'autre, un titre court dessus, et un rectangle seul de 4 à 12 s.
    fn doc() -> (Doc, [u64; 4]) {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let mut lay = |e: Element, a: f64, b: f64, row: u8| {
            let id = d.insert(e, None, 0.0);
            let l = d.scene_mut().layer_mut(id).unwrap();
            (l.start, l.end, l.track) = (a, b, Some(row));
            id
        };
        let rect = Element::Shape(ShapeKind::Rect);
        let ids = [lay(rect, 0.0, 4.0, 0), lay(rect, 0.0, 4.0, 1), lay(Element::Text, 1.0, 2.0, 2), lay(rect, 4.0, 12.0, 0)];
        d.tidy();
        d.absorb();
        (d, ids)
    }

    fn at(d: &Doc, id: u64) -> (usize, f64, f64) {
        let p = places(&d.project).into_iter().find(|p| p.id == id).unwrap();
        (p.row, p.start, p.end)
    }

    fn drawn(d: &Doc) -> Vec<u64> {
        d.scene().layers.iter().map(|l| l.id).collect()
    }

    #[test]
    fn a_layer_sits_above_what_it_covers() {
        let (mut d, [a, b, c, e]) = doc();
        assert_eq!([a, b, c, e].map(|i| at(&d, i).0), [0, 1, 2, 0]);
        // Posé sur une piste prise, il va juste au-dessus, et pousse les autres.
        d.move_clip(c, 1.0, Some(0));
        assert_eq!([a, c, b].map(|i| at(&d, i).0), [0, 1, 2]);
        assert_eq!(drawn(&d)[..3], [a, c, b]);
        // Derrière tout le monde.
        d.move_clip(c, 1.0, None);
        assert_eq!([c, a, b].map(|i| at(&d, i).0), [0, 1, 2]);
        // Ailleurs, chacun reste sur sa piste, même au-dessus du vide.
        d.move_clip(c, 5.0, Some(6));
        assert_eq!((at(&d, c), at(&d, b).0), ((6, 5.0, 6.0), 1));
    }

    #[test]
    fn the_film_lasts_until_its_last_clip() {
        let (mut d, [a, _, c, e]) = doc();
        assert_eq!(d.project.duration(), 12.0);
        d.move_clip(c, 14.0, Some(0));
        assert_eq!((at(&d, c), d.project.duration()), ((0, 14.0, 15.0), 15.0));
        // Le même geste, revenu : rien ne traîne.
        d.move_clip(c, 1.0, Some(2));
        assert_eq!((at(&d, a).2, d.project.duration()), (4.0, 12.0));
        d.commit();
        d.stretch_clip(e, Edge::End, 7.0);
        assert_eq!((at(&d, e), d.project.duration()), ((0, 4.0, 7.0), 7.0));
        d.stretch_clip(e, Edge::Start, 5.0);
        assert_eq!((at(&d, e), d.project.duration()), ((0, 5.0, 12.0), 12.0));
    }

    #[test]
    fn a_stretched_picture_goes_behind_what_shares_its_track() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let back = d.insert(Element::Ground, None, 0.0);
        d.lay_clip(back, 0.0, Some(0));
        let title = d.insert(Element::Title, None, 0.0);
        d.lay_clip(title, 6.0, Some(0));
        d.commit();
        assert_eq!((at(&d, back).0, at(&d, title).0), (0, 0));
        d.stretch_clip(back, Edge::End, 11.0);
        assert_eq!((at(&d, back), at(&d, title)), ((0, 0.0, 11.0), (1, 6.0, 11.0)));
        assert_eq!(drawn(&d), [back, title]);
        // Et un titre passe devant.
        d.rewind();
        d.stretch_clip(title, Edge::Start, 2.0);
        assert_eq!((at(&d, back).0, at(&d, title).0), (0, 1));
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
            for (k, x) in all.iter().enumerate() {
                for y in all[k + 1..].iter().filter(|y| y.meets(x.start + 0.01, x.end - 0.01)) {
                    assert!(x.row < y.row, "{x:?} {y:?}");
                    out.insert((x.id, y.id));
                }
            }
            out
        };
        for round in 0..400 {
            let (mut d, ids) = doc();
            let mut ids = ids.to_vec();
            for t in [4.0, 4.0, 8.0, 8.0] {
                let id = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
                d.lay_clip(id, t, Some(3));
                ids.push(id);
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
                for o in before.iter().filter(|o| o.id != id && o.meets(me.start + 0.01, me.end - 0.01)) {
                    let over = row.is_some_and(|r| o.row <= r);
                    let key = if over { (o.id, id) } else { (id, o.id) };
                    assert!(now.contains(&key), "{round} {step} : {id} vers {start} {row:?}, et {o:?} ; {me:?}");
                }
            }
        }
    }

    #[test]
    fn a_whole_track_is_hidden_or_locked_at_once() {
        let (mut d, [a, b, _, e]) = doc();
        d.set_row(0, |l| l.visible = false);
        assert_eq!([a, b, e].map(|i| d.project.layer(i).unwrap().visible), [false, true, false]);
        // Retirer celui du bas ne fait pas tomber les autres.
        d.sel = Some(a);
        d.delete(0.0);
        assert_eq!(at(&d, b).0, 1);
    }

    #[test]
    fn what_is_added_starts_at_the_playhead_above_what_is_there() {
        let (mut d, ..) = doc();
        let id = d.insert(Element::Title, None, 0.0);
        d.settle_new(id, 2.0);
        assert_eq!(at(&d, id), (2, 2.0, 7.0));
        // Près de la fin, le film s'allonge.
        let id = d.insert(Element::Title, None, 0.0);
        d.settle_new(id, 11.0);
        assert_eq!((at(&d, id), d.project.duration()), ((1, 11.0, 16.0), 16.0));
        // Collé, il va aussi à la tête de lecture.
        d.copy(0.0);
        d.paste(8.0);
        assert_eq!(at(&d, d.sel.unwrap()), (2, 8.0, 13.0), "au-dessus de celui de la onzième seconde");
        // Lâché sur une piste, il y va.
        let id = d.insert(Element::Title, None, 0.0);
        d.lay_clip(id, 20.0, Some(4));
        assert_eq!(at(&d, id), (4, 20.0, 25.0));
    }

    #[test]
    fn a_ground_goes_under_the_whole_film_and_a_decor_over_the_ground() {
        let (mut d, [a, ..]) = doc();
        let ground = d.insert(Element::Ground, None, 0.0);
        d.settle_new(ground, 3.0);
        assert_eq!((at(&d, ground), at(&d, a).0), ((0, 0.0, 12.0), 1));
        d.absorb();
        d.stretch_clip(ground, Edge::End, 6.0);
        let decor = d.insert(Element::Decor(motion_core::DecorStyle::Particles), None, 0.0);
        d.settle_new(decor, 3.0);
        assert_eq!((at(&d, decor), at(&d, a).0), ((1, 0.0, 6.0), 2));
        assert_eq!(drawn(&d)[..3], [ground, decor, a]);
    }

    #[test]
    fn a_photo_fills_the_frame_when_it_nearly_has_its_shape() {
        let (mut d, _) = doc();
        let mut px = motion_core::tiny_skia::Pixmap::new(1600, 900).unwrap();
        px.fill(motion_core::tiny_skia::Color::BLACK);
        let photo = motion_core::Asset::decode("Photo", px.encode_png().unwrap()).unwrap();
        let id = d.import(Media::Image(std::sync::Arc::new(photo)), None, None, 0.0);
        d.fit_frame(id);
        let Kind::Image(i) = &d.project.layer(id).unwrap().kind else { panic!() };
        assert_eq!((i.size.v.x.round(), i.size.v.y.round()), (1920.0, 1080.0));
    }

    #[test]
    fn videos_follow_each_other() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/");
        let v = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mp4"));
        let mut all = v.map(|p| motion_core::Video::open(&p)).filter_map(Result::ok).filter(|v| v.width * 9 == v.height * 16);
        let v = all.next().unwrap();
        let long = v.duration;
        let m = Media::Video(std::sync::Arc::new(v));
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        assert_eq!(d.chain(&m), None);
        let a = d.import(m.clone(), None, None, 0.0);
        d.lay_clip(a, 0.0, Some(0));
        let title = d.insert(Element::Title, None, 0.0);
        d.lay_clip(title, 0.0, Some(1));
        let b = d.chain(&m).unwrap();
        assert_eq!((at(&d, a), at(&d, b)), ((0, 0.0, long), (0, long, long * 2.0)));
    }
}
