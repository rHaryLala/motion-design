//! Le film d'un bout à l'autre : ses parties (les scènes, bout à bout), et les calques qui passent
//! par-dessus toutes, un logo qui reste à l'écran par exemple.
//!
//! Ces calques-là vivent dans une partie à eux, sans fond, aussi longue que le film et comptée depuis son début :
//! ils se règlent, s'animent et se dessinent comme les autres.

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

    /// Elle dure autant que le film : ce qui allait jusqu'au bout va jusqu'au nouveau bout.
    /// Vide, elle disparaît.
    pub fn place_whole(&mut self) {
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
