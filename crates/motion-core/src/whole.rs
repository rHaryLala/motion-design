//! Le film d'un bout à l'autre : ses parties (les scènes, bout à bout), et les calques qui passent
//! par-dessus toutes, un logo qui reste à l'écran par exemple.
//!
//! Ces calques-là vivent dans une partie à eux, sans fond, aussi longue que le film et comptée depuis son début :
//! ils se règlent, s'animent et se dessinent comme les autres.

use std::borrow::Cow;

use crate::model::{Color, Fill, Layer, Project, Scene};

/// Rang de la partie qui couvre tout le film.
pub const WHOLE: usize = usize::MAX;

impl Project {
    /// Les parties du film et leur rang : les scènes, puis ce qui les couvre toutes.
    pub fn parts(&self) -> impl Iterator<Item = (usize, &Scene)> {
        self.scenes.iter().enumerate().chain(self.whole.as_deref().map(|s| (WHOLE, s)))
    }

    pub fn parts_mut(&mut self) -> impl Iterator<Item = &mut Scene> {
        self.scenes.iter_mut().chain(self.whole.as_deref_mut())
    }

    /// La partie de rang `i`. Celle du film entier n'existe que si elle montre quelque chose : sinon, la première.
    pub fn part(&self, i: usize) -> &Scene {
        self.scenes.get(i).or(self.whole.as_deref().filter(|_| i == WHOLE)).unwrap_or(&self.scenes[0])
    }

    pub fn part_mut(&mut self, i: usize) -> &mut Scene {
        match &mut self.whole {
            Some(s) if i == WHOLE => s,
            _ => &mut self.scenes[if i == WHOLE { 0 } else { i }],
        }
    }

    /// Rang de la partie où se trouve un calque.
    pub fn part_of(&self, id: u64) -> Option<usize> {
        self.parts().find(|(_, s)| s.layer(id).is_some()).map(|(i, _)| i)
    }

    /// Tous les calques du film.
    pub fn layers(&self) -> impl Iterator<Item = &Layer> {
        self.parts().flat_map(|(_, s)| &s.layers)
    }

    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers().find(|l| l.id == id)
    }

    /// La partie qui couvre tout le film, créée si besoin.
    pub fn whole_mut(&mut self) -> &mut Scene {
        let long = self.duration();
        self.whole.get_or_insert_with(|| Box::new(Scene::new(0, "Tout le film", long, Fill::solid(Color::BLACK.alpha(0)))))
    }

    /// Où passent, dans l'ordre de dessin d'une scène, les calques de tout le film qui vont sous les siens :
    /// le rang de chacun dans la partie du film entier, et celui du premier calque de la scène qui le recouvre.
    pub fn slots(&self, scene: usize) -> Vec<(usize, usize)> {
        let (Some(w), Some(s)) = (&self.whole, self.scenes.get(scene)) else { return Vec::new() };
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (n, l) in w.layers.iter().enumerate().filter(|(_, l)| l.low) {
            let above = |o: &Layer| l.track.is_none() || o.track.is_none() || o.track > l.track;
            let own = s.layers.iter().position(above).unwrap_or(s.layers.len());
            // Entre eux, ceux qui se recouvrent gardent leur ordre.
            let met = out.iter().filter(|(k, _)| w.layers[*k].start < l.end && w.layers[*k].end > l.start);
            out.push((n, met.map(|k| k.1).max().unwrap_or(0).max(own)));
        }
        out.sort_by_key(|k| k.1);
        out
    }

    /// Un calque de tout le film passe-t-il sous ceux des scènes ?
    pub fn has_low(&self) -> bool {
        self.whole.as_ref().is_some_and(|w| w.layers.iter().any(|l| l.low))
    }

    /// Le même film où les calques qui passent sous ceux des scènes sont prêtés à la scène `i`.
    pub(crate) fn lent(&self, i: usize) -> Cow<'_, Project> {
        if !self.has_low() {
            return Cow::Borrowed(self);
        }
        let mut p = self.clone();
        let from = self.scene_start(i);
        let lows = &self.whole.as_ref().unwrap().layers;
        for (n, at) in self.slots(i).into_iter().rev() {
            let mut l = lows[n].clone();
            (l.start, l.end) = (l.start - from, l.end - from);
            l.each_deep(&mut |l| (l.low, l.still, l.away, l.depth) = (true, true, 0.0, None));
            p.scenes[i].layers.insert(at, l);
        }
        p.whole.as_mut().unwrap().layers.retain(|l| !l.low);
        Cow::Owned(p)
    }

    /// Pendant la transition qui suit la scène `i`, ce qui traverse les deux scènes ne bouge pas : le film est coupé
    /// en tranches, de bas en haut. Chacune ne montre que des calques des scènes, sauf ceux du film entier qu'elle a
    /// juste au-dessus d'elle.
    pub(crate) fn slices(&self, i: usize) -> Vec<(Project, Vec<Layer>)> {
        let Some(film) = &self.whole else { return Vec::new() };
        let end = self.scene_start(i) + self.scenes[i].duration;
        let turn = (self.scenes[i].transition.dur as f64).min(self.scenes[i].duration);
        // Seuls comptent ceux qu'on voit pendant la transition.
        let there = |n: usize, a: f64, b: f64| film.layers[n].start < b && film.layers[n].end > a;
        let now: Vec<(usize, usize)> = self.slots(i).into_iter().filter(|k| there(k.0, end - turn, end)).collect();
        let next: Vec<(usize, usize)> = self.slots(i + 1).into_iter().filter(|k| there(k.0, end, f64::MAX)).collect();
        let ends = |s: usize| self.scenes.get(s).map_or(0, |s| s.layers.len());
        let mut out: Vec<(Project, Vec<Layer>)> = Vec::new();
        let mut from = (0, 0);
        let cut = |a: (usize, usize), b: (usize, usize)| {
            let mut p = Project { whole: None, ..self.clone() };
            for (s, a, b) in [(i, a.0, b.0), (i + 1, a.1, b.1)] {
                if let Some(s) = p.scenes.get_mut(s) {
                    s.layers = s.layers[a..b].to_vec();
                }
            }
            p
        };
        for (n, at) in &now {
            let to = (*at, next.iter().find(|k| k.0 == *n).map_or(from.1, |k| k.1.max(from.1)));
            let mut l = film.layers[*n].clone();
            l.low = false;
            if let Some(last) = out.last_mut().filter(|_| to == from) {
                last.1.push(l);
            } else {
                out.push((cut(from, to), vec![l]));
                from = to;
            }
        }
        out.push((cut(from, (ends(i), ends(i + 1))), Vec::new()));
        out
    }

    /// Elle dure autant que le film : ce qui allait jusqu'au bout va jusqu'au nouveau bout.
    /// Vide, elle disparaît.
    pub fn place_whole(&mut self) {
        self.scenes.iter_mut().flat_map(|s| &mut s.layers).for_each(|l| l.low = false);
        let long = self.duration();
        if let Some(s) = &mut self.whole {
            if s.layers.is_empty() {
                self.whole = None;
            } else if (s.duration - long).abs() > 1e-9 {
                s.set_duration(long);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TransitionKind;
    use crate::model::{Aspect, Kind, ShapeKind, ShapeProps};
    use crate::render::{Options, render};
    use crate::{Hook, vec2};

    /// Deux scènes unies de deux secondes, et un carré rouge par-dessus, de `a` à `b`.
    fn film(a: f64, b: f64) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].background = Fill::solid(Color::WHITE);
        p.scenes[0].duration = 2.0;
        let id = p.new_id();
        p.scenes.push(Scene::new(id, "deux", 2.0, Fill::solid(Color::hex(0x0000FF))));
        let id = p.new_id();
        let mut l = Layer::new(id, "logo", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 400.0, 400.0)), a, b);
        l.pos = vec2(960.0, 540.0).into();
        l.fill = Fill::solid(Color::hex(0xFF0000));
        p.whole_mut().layers.push(l);
        p
    }

    fn middle(p: &Project, t: f64) -> [u8; 3] {
        let pm = render(p, t, &Options::fit(p, 192));
        let c = pm.pixel(96, 54).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    #[test]
    fn a_layer_of_the_whole_film_is_seen_across_a_cut() {
        let p = film(1.0, 3.0);
        assert_eq!([0.5, 1.5, 2.5, 3.5].map(|t| middle(&p, t)), [[255; 3], [255, 0, 0], [255, 0, 0], [0, 0, 255]]);
    }

    /// Le film, avec le carré rouge qui passe sous les calques des scènes, et un titre vert dans la seconde.
    fn under(track: Option<u8>) -> Project {
        let mut p = film(1.0, 3.0);
        let id = p.new_id();
        let mut l = Layer::new(id, "titre", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 100.0, 100.0)), 0.0, 2.0);
        l.pos = vec2(960.0, 540.0).into();
        l.fill = Fill::solid(Color::hex(0x00FF00));
        l.track = track;
        p.scenes[1].layers.push(l);
        let l = &mut p.whole_mut().layers[0];
        (l.low, l.track) = (true, Some(1));
        p
    }

    fn at(p: &Project, t: f64, x: u32) -> [u8; 3] {
        let c = render(p, t, &Options::fit(p, 192)).pixel(x, 54).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    #[test]
    fn one_that_goes_under_the_scenes_is_covered_by_what_is_on_a_higher_track() {
        // Au milieu, le titre ; à côté de lui, le carré ; plus loin, le fond de la scène.
        let seen = |p: &Project| [96, 108, 150].map(|x| at(p, 2.5, x));
        let (red, green, blue) = ([255, 0, 0], [0, 255, 0], [0, 0, 255]);
        assert_eq!(seen(&under(Some(2))), [green, red, blue]);
        assert_eq!(seen(&under(None)), [green, red, blue]);
        assert_eq!(seen(&under(Some(1))), [red, red, blue]);
        let mut p = under(Some(0));
        assert_eq!(seen(&p), [red, red, blue]);
        // Tout en bas, il passe même sous la première piste.
        p.whole_mut().layers[0].track = None;
        assert_eq!(seen(&p), [green, red, blue]);
        assert_eq!([0.5, 1.5, 3.5].map(|t| at(&p, t, 108)), [[255; 3], red, blue]);
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(q == p);
    }

    #[test]
    fn one_that_goes_under_the_scenes_does_not_move_with_them() {
        let mut p = under(Some(2));
        // Bord du carré : à 20 % du milieu de l'image.
        p.scenes[1].drift = 0.5;
        p.scenes[1].camera = Some(crate::Camera { ..Default::default() });
        let still = [0.0, 0.9].map(|t| [77, 75].map(|x| at(&p, 2.0 + t, x)));
        assert_eq!(still, [[[255, 0, 0], [0, 0, 255]]; 2]);
        // Pendant la transition entre deux scènes non plus.
        use TransitionKind::*;
        for k in [Fade, Whip, Glide, Zoom, Panel, Roll] {
            p.scenes[0].transition = crate::Transition::of(k);
            assert_eq!([1.7, 1.99].map(|t| at(&p, t, 80)), [[255, 0, 0]; 2], "{k:?}");
        }
    }

    #[test]
    fn a_transition_above_the_whole_film_leaves_the_scenes_under_it() {
        for low in [false, true] {
            let mut p = film(1.0, 2.5);
            let (a, b) = (p.new_id(), p.new_id());
            let mut next = p.whole_mut().layers[0].clone();
            (next.id, next.start, next.end) = (a, 2.5, 4.0);
            next.fill = Fill::solid(Color::hex(0x00FF00));
            let pass = Layer::new(b, "moulinet", Kind::Pass(crate::Transition::of(TransitionKind::Pinwheel)), 2.0, 3.0);
            p.whole_mut().layers.extend([next, pass]);
            p.whole_mut().layers.iter_mut().for_each(|l| (l.low, l.track) = (low, low.then_some(0)));
            p.scenes[0].transition = crate::Transition::of(TransitionKind::Cut);
            assert_eq!([at(&p, 1.9, 96), at(&p, 3.1, 96)], [[255, 0, 0], [0, 255, 0]]);
            for t in [2.2, 2.5, 2.8] {
                assert_eq!(at(&p, t, 150), [0, 0, 255], "{t}");
            }
            let pm = render(&p, 2.5, &Options::fit(&p, 192));
            let count = |c: [u8; 3]| pm.pixels().iter().filter(|q| [q.red(), q.green(), q.blue()] == c).count();
            assert!(count([255, 0, 0]) > 50 && count([0, 255, 0]) > 50);
        }
    }

    #[test]
    fn it_lasts_as_long_as_the_film() {
        let mut p = film(1.0, 4.0);
        p.scenes[1].set_duration(5.0);
        p.place_whole();
        assert_eq!((p.part(WHOLE).duration, p.layers().last().unwrap().end), (7.0, 7.0));
        // Ce qui s'arrêtait avant la fin ne bouge pas.
        let mut p = film(1.0, 3.0);
        p.scenes[1].set_duration(5.0);
        p.place_whole();
        assert_eq!(p.layers().last().unwrap().end, 3.0);
        p.whole_mut().layers.clear();
        p.place_whole();
        assert!(p.whole.is_none());
    }

    #[test]
    fn it_is_found_saved_and_changes_the_picture() {
        let p = film(1.0, 3.0);
        let id = p.layers().last().unwrap().id;
        assert_eq!((p.part_of(id), p.part_of(p.scenes[0].id), p.scene_start(WHOLE)), (Some(WHOLE), None, 0.0));
        assert_eq!(p.moment(Hook::Enter(id)), Some(1.0));
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(q == p && q.next_id > id);
        let mut bare = p.clone();
        bare.whole = None;
        assert!(!bare.same_picture(&p));
        assert!(!bare.to_json().unwrap().contains("whole"));
        assert!(p.palette().contains(&Color::hex(0xFF0000)));
    }

    #[test]
    fn it_follows_a_new_format_and_a_new_colour() {
        let mut p = film(1.0, 3.0);
        p.replace_color(Color::hex(0xFF0000), Color::hex(0x00FF00));
        p.set_size(1080, 1920);
        let l = p.layers().last().unwrap();
        assert_eq!((l.pos.v, l.fill.c1.v), (vec2(540.0, 960.0), Color::hex(0x00FF00)));
    }
}
