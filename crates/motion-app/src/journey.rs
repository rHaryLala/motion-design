//! La traversée : une caméra qui avance dans un nuage de photos et de vidéos. Les verser dedans, et les replacer.
//! Les cartes durent autant que le clip de la caméra.

use motion_core::Within;
use crate::doc::{Doc, Media};
use motion_core::cloud::{self, Seat};
use motion_core::paper::{Mount, MountStyle};
use motion_core::*;

impl Doc {
    /// Longueur du chemin de la caméra.
    fn travel(&self) -> f32 {
        self.filming().and_then(|l| l.filming()).map_or(0.0, |f| f.travel)
    }

    /// Vrai si ce calque se voit pendant le clip de la caméra.
    fn along(&self, l: &Layer) -> bool {
        let (a, long) = self.reel();
        l.start < a + long - 1e-3 && l.end > a + 1e-3
    }

    /// Photos et vidéos en profondeur, de la plus proche à la plus lointaine.
    pub fn cards(&self) -> Vec<u64> {
        let card = |l: &&Layer| matches!(l.kind, Kind::Image(_)) && l.follow.is_none() && self.along(l);
        let mut all: Vec<(f32, u64)> = self.scene().layers.iter().filter(card).filter_map(|l| Some((l.depth?, l.id))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|c| c.1).collect()
    }

    /// Photos et vidéos à l'image qui pourraient devenir des cartes : tout sauf les fonds.
    pub fn loose(&self) -> Vec<u64> {
        let p = &self.project;
        let here = |l: &Layer| if self.travels() { self.along(l) } else { l.active_at(self.now) };
        let one = |l: &&Layer| matches!(l.kind, Kind::Image(_)) && l.follow.is_none() && !l.locked && here(l);
        let all = self.scene().layers.iter().filter(one);
        all.filter(|l| l.depth.is_some() || !motion_core::scene::covers(p, l, l.rest_time() - l.start)).map(|l| l.id).collect()
    }

    fn ratio(&self, id: u64) -> f32 {
        let size = self.scene().layer(id).and_then(|l| self.media_of(l)).map(|m| m.size());
        size.map_or(1.0, |(w, h)| w / h.max(1.0))
    }

    /// Ajoute des photos et des vidéos au nuage. Les exemples du modèle s'en vont ; les cartes déjà posées restent
    /// à leur place. Rend les nouveaux calques.
    pub fn pour(&mut self, list: Vec<Media>, now: f64) -> Vec<u64> {
        let old: Vec<u64> = self.cards().into_iter().filter(|id| self.is_example(*id)).collect();
        let layers = &self.scene().layers;
        let top = layers.iter().rposition(|l| l.depth.is_some()).map_or(layers.len(), |i| i + 1);
        let gone = layers[..top].iter().filter(|l| old.contains(&l.id)).count();
        self.project.unhook_from(0, &old, now);
        self.scene_mut().layers.retain(|l| !old.contains(&l.id));
        let kept = self.cards().len();
        let new: Vec<u64> = list.into_iter().enumerate().map(|(i, m)| self.card(m, top - gone + i)).collect();
        if kept == 0 {
            self.lay(&new);
        } else {
            let (w, h) = (self.project.width as f32, self.project.height as f32);
            let ratios = vec![1.0; kept + new.len()];
            let travel = cloud::seats(&ratios, w, h).0.max(self.travel());
            self.travel_mut().into_iter().for_each(|t| *t = travel);
            for (i, id) in new.iter().enumerate() {
                let (pos, size) = cloud::seat(kept + i, self.ratio(*id), w, h);
                let depth = self.gap(*id);
                self.sit(*id, Seat { pos, size, depth });
            }
        }
        self.sort();
        self.project.drop_unused_assets();
        self.sel = new.last().copied().filter(|_| new.len() == 1);
        new
    }

    /// Replace toutes les cartes, dans l'ordre où la caméra les rencontre. Sans traversée, elle en pose une le temps
    /// des photos qu'on voit.
    pub fn spread(&mut self) {
        let mut all = self.cards();
        let more: Vec<u64> = self.loose().into_iter().filter(|id| !all.contains(id)).collect();
        all.extend(more);
        if !self.travels() {
            self.cross(&all);
        }
        self.lay(&all);
        self.sort();
    }

    /// Une caméra pour traverser ces photos : celle qui est là, ou une nouvelle.
    fn cross(&mut self, all: &[u64]) {
        let Some((a, b)) = self.span(all) else { return };
        let id = match self.filming() {
            Some(l) => l.id,
            None => {
                let Ok(id) = self.film_at(a, None) else { return };
                let l = self.scene_mut().layer_mut(id).unwrap();
                (l.start, l.end) = (a, b);
                id
            }
        };
        self.choose_only(id);
        if let Some(Kind::Camera(r)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            (r.camera, r.drift, r.travel) = (None, 0.0, 1.0);
        }
    }

    fn is_example(&self, id: u64) -> bool {
        match self.scene().layer(id).and_then(|l| self.media_of(l)) {
            Some(Media::Image(a)) => templates::is_example(&a),
            _ => false,
        }
    }

    /// Milieu du plus grand vide entre deux cartes, sur le chemin de la caméra.
    fn gap(&self, but: u64) -> f32 {
        let travel = self.travel().max(1.0);
        let (a, b) = cloud::span(travel);
        let own = self.cards().into_iter().filter(|id| *id != but).filter_map(|id| self.scene().layer(id)?.depth);
        let mut all: Vec<f32> = [a, b].into_iter().chain(own.map(|d| d.within(a, b))).collect();
        all.sort_by(f32::total_cmp);
        let widest = all.windows(2).max_by(|x, y| (x[1] - x[0]).total_cmp(&(y[1] - y[0]))).unwrap();
        (widest[0] + widest[1]) / 2.0
    }

    fn lay(&mut self, all: &[u64]) {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let ratios: Vec<f32> = all.iter().map(|id| self.ratio(*id)).collect();
        let (travel, seats) = cloud::seats(&ratios, w, h);
        self.travel_mut().into_iter().for_each(|t| *t = travel);
        for (id, s) in all.iter().zip(seats) {
            self.sit(*id, s);
        }
    }

    /// Installe un calque à sa place dans le nuage.
    fn sit(&mut self, id: u64, s: Seat) {
        let (from, long) = self.reel();
        let Some(l) = self.scene_mut().layer_mut(id) else { return };
        (l.start, l.end, l.depth) = (from, from + long, Some(s.depth));
        (l.enter, l.exit) = (None, None);
        (l.pos, l.scale) = (s.pos.into(), vec2(1.0, 1.0).into());
        let Kind::Image(i) = &mut l.kind else { return };
        if i.mount.as_ref().is_some_and(|m| !matches!(m.style, MountStyle::Full | MountStyle::Brush)) {
            // Un polaroid garde ses proportions.
            let old = i.size.at(0.0);
            let k = (s.size.x / old.x.max(1.0)).min(s.size.y / old.y.max(1.0));
            i.size = vec2(old.x * k, old.y * k).into();
            return;
        }
        i.size = s.size.into();
        i.radius = cloud::round(s.size);
        i.mount.get_or_insert_with(|| Mount::new(MountStyle::Full));
    }

    /// Une photo ou une vidéo aux coins arrondis, au rang `at` de la liste.
    fn card(&mut self, m: Media, at: usize) -> u64 {
        let name = m.name();
        let (asset, video) = match m {
            Media::Image(a) => (self.project.keep_asset(a), None),
            // En boucle, et sans leur son : dix vidéos parleraient en même temps.
            Media::Video(v) => (self.project.keep_video(v), Some(Take { looped: true, muted: true, ..Take::default() })),
        };
        let id = self.project.new_id();
        let size = vec2(100.0, 100.0);
        let kind = Kind::Image(ImageProps { video, ..ImageProps::new(asset, size) });
        let (from, long) = self.reel();
        let mut l = Layer::new(id, &name, kind, from, from + long);
        l.depth = Some(0.0);
        let layers = &mut self.scene_mut().layers;
        layers.insert(at.min(layers.len()), l);
        id
    }

    /// Range les pistes comme on les voit : la carte la plus proche au-dessus.
    fn sort(&mut self) {
        let deep: Vec<usize> = (0..self.scene().layers.len()).filter(|i| self.scene().layers[*i].depth.is_some() && self.along(&self.scene().layers[*i])).collect();
        let ls = &mut self.scene_mut().layers;
        let mut own: Vec<Layer> = deep.iter().map(|i| ls[*i].clone()).collect();
        own.sort_by(|a, b| b.depth.unwrap().total_cmp(&a.depth.unwrap()));
        for (i, l) in deep.into_iter().zip(own) {
            ls[i] = Layer { track: ls[i].track, ..l };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn photo(name: &str, w: u32, h: u32) -> Media {
        let mut a = Asset::plain(tiny_skia::Pixmap::new(w, h).unwrap());
        a.name = name.into();
        Media::Image(Arc::new(a))
    }

    fn film() -> Media {
        let p = format!("{}/../motion-core/tests/videos/suivi.mp4", env!("CARGO_MANIFEST_DIR"));
        Media::Video(Arc::new(motion_core::video::Video::open(std::path::Path::new(&p)).unwrap()))
    }

    fn template(a: Aspect) -> Doc {
        let t = templates::ALL.iter().find(|t| t.name == "Rétrospective").unwrap();
        Doc::new((t.build)(a).unrolled(), None)
    }

    fn names(d: &Doc) -> Vec<String> {
        d.cards().into_iter().map(|id| d.scene().layer(id).unwrap().name.clone()).collect()
    }

    #[test]
    fn a_whole_batch_takes_the_place_of_the_examples() {
        for a in [Aspect::Tall, Aspect::Wide, Aspect::Square] {
            let mut d = template(a);
            let n = d.scene().layers.len();
            assert_eq!(d.cards().len(), 13);
            let list = ["a", "b", "c", "d", "e"].map(|s| photo(s, 400, 300)).into_iter().chain([film()]).collect();
            let new = d.pour(list, 0.0);
            assert_eq!(new.len(), 6);
            assert_eq!(names(&d), ["a", "b", "c", "d", "e", "suivi"]);
            assert_eq!(d.scene().layers.len(), n - 13 + 6);
            // Le fond et l'année n'ont pas bougé, et la plus proche est en haut de la liste.
            assert!(d.scene().layers.iter().position(|l| l.name == "Photo de fond").unwrap() < 2);
            assert!(d.scene().layers.iter().any(|l| l.name == "Année" && l.depth == Some(1.0)));
            assert_eq!(d.scene().layers.iter().rfind(|l| matches!(l.kind, Kind::Image(_))).unwrap().name, "a");
            let v = d.scene().layer(new[5]).unwrap().take().unwrap();
            assert!(v.looped && v.muted);
            // Les photos d'exemple ne pèsent plus dans le fichier : il reste celle du fond.
            assert_eq!(d.project.assets.len(), 6);
            // Toutes sont passées à la fin.
            let s = d.scene();
            assert!(new.iter().all(|id| d.project.lens(s, s.layer(*id).unwrap(), 9.5).is_none()));
        }
    }

    #[test]
    fn the_examples_are_known_even_in_a_saved_project() {
        let d = template(Aspect::Wide);
        let p = Project::from_json(&d.project.to_json().unwrap()).unwrap();
        let mut d = Doc::new(p, None);
        d.pour(vec![photo("a", 400, 300)], 0.0);
        assert_eq!(names(&d), ["a"]);
        // Rien à verser : rien ne change.
        d.pour(Vec::new(), 0.0);
        assert_eq!(names(&d), ["a"]);
    }

    #[test]
    fn one_more_photo_leaves_the_others_in_place() {
        let mut d = template(Aspect::Wide);
        let first = d.pour((0..4).map(|i| photo(&i.to_string(), 300, 400)).collect(), 0.0);
        let place = |d: &Doc, id: u64| d.scene().layer(id).map(|l| (l.pos.v, l.depth)).unwrap();
        let before: Vec<_> = first.iter().map(|id| place(&d, *id)).collect();
        let new = d.pour(vec![photo("neuve", 300, 200)], 0.0);
        assert_eq!(first.iter().map(|id| place(&d, *id)).collect::<Vec<_>>(), before);
        assert_eq!((d.cards().len(), d.sel), (5, Some(new[0])));
        let depth = place(&d, new[0]).1.unwrap();
        assert!(before.iter().all(|b| (b.1.unwrap() - depth).abs() > 0.02));
        // Replacer range tout, sans en perdre.
        d.spread();
        assert_eq!(d.cards().len(), 5);
        assert!(d.cards().windows(2).all(|w| place(&d, w[1]).1 > place(&d, w[0]).1));
    }

    #[test]
    fn photos_become_a_journey() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let back = d.import(film(), None, None, 0.0);
        let ids: Vec<u64> = (0..3).map(|i| d.import(photo(&i.to_string(), 300, 200), None, None, 0.0)).collect();
        assert!(!d.travels());
        assert_eq!(d.loose(), ids);
        d.spread();
        assert!(d.travels() && d.cards() == ids);
        assert_eq!(d.scene().layer(back).unwrap().depth, None);
        assert_eq!(d.scene().layers[0].id, back);
    }
}
