//! « Garder au centre » : le sujet d'une photo ou d'une vidéo reste au milieu, trouvé tout seul ou montré d'un clic.

use motion_core::Within;
use crate::doc::Doc;
use motion_core::scene::covers;
use motion_core::center::Center;
use motion_core::scene::{content_area, layer_proj};
use motion_core::video::Mark;
use motion_core::*;

type P = (f32, f32);

const PICTURE: &str = "Cet effet s'applique à une photo ou à une vidéo";
const DEEP: &str = "Cette photo est en profondeur : c'est la caméra qui la cadre.";

impl Doc {
    /// Garde le sujet d'un calque au milieu, ou cesse de le faire.
    pub fn set_center(&mut self, id: u64, on: bool) -> Result<(), &'static str> {
        let l = self.scene().layer(id).filter(|l| matches!(l.kind, Kind::Image(_))).ok_or(PICTURE)?;
        if l.locked {
            return Err("Ce calque est verrouillé");
        }
        if on && (self.backing(id).is_some() || matches!(&l.kind, Kind::Image(i) if i.back_of.is_some())) {
            return Err(DEEP);
        }
        if on {
            self.fill_screen(id);
        }
        if let Some(Kind::Image(i)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            i.center = if on { Some(i.center.take().unwrap_or_default()) } else { None };
        }
        Ok(())
    }

    /// Une vidéo posée en entier, avec du vide de deux côtés, remplit l'écran : il ne restera pas de bandes autour du
    /// sujet. Une vignette ou une photo encadrée garde sa place.
    fn fill_screen(&mut self, id: u64) {
        let p = &self.project;
        let (w, h) = (p.width as f32, p.height as f32);
        let Some(l) = self.scene().layer(id) else { return };
        let Kind::Image(i) = &l.kind else { return };
        let Some((iw, ih)) = self.media_of(l).map(|m| m.size()) else { return };
        let t = l.rest_time() - l.start;
        let turned = [&l.rot, &l.tilt_x, &l.tilt_y].iter().any(|a| a.animated() || a.v != 0.0);
        let moved = l.pos.animated() || l.scale.animated() || i.size.animated();
        if i.mount.is_some() || turned || moved || l.follow.is_some() || covers(p, l, t) {
            return;
        }
        let b = content_area(l, t).mapped(&layer_proj(p, l, t));
        let spans = |a: f32, b: f32, side: f32| a <= side * 0.03 && b >= side * 0.97;
        if !spans(b.x0, b.x1, w) && !spans(b.y0, b.y1, h) {
            return;
        }
        let k = (w / iw).max(h / ih);
        let s = self.scene_mut();
        let at = s.index_of(id).unwrap();
        let mut l = s.layers.remove(at);
        let z = l.scale.v;
        let Kind::Image(i) = &mut l.kind else { unreachable!() };
        i.size = vec2(iw * k / z.x.abs().max(1e-3), ih * k / z.y.abs().max(1e-3)).into();
        l.pos = vec2(w / 2.0, h / 2.0).into();
        // Les titres qu'elle recouvrirait repassent devant.
        let backs = self.scene().layers.iter().take_while(|l| covers(&self.project, l, l.rest_time() - l.start)).count();
        self.scene_mut().layers.insert(backs.min(at), l);
    }

    /// Place de l'image entière au milieu de l'écran : gauche, haut, largeur, hauteur.
    fn laid(&self, id: u64) -> Option<[f32; 4]> {
        let (iw, ih) = self.media_of(self.scene().layer(id)?)?.size();
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let k = (w / iw).min(h / ih);
        Some([(w - iw * k) / 2.0, (h - ih * k) / 2.0, iw * k, ih * k])
    }

    /// Le même projet, où l'on ne voit que l'image entière de ce calque : de quoi y montrer un sujet.
    pub fn laid_out(&self, id: u64) -> Option<Project> {
        let [_, _, w, h] = self.laid(id)?;
        let l = self.scene().layer(id)?;
        let Kind::Image(i) = &l.kind else { return None };
        let kind = Kind::Image(ImageProps { video: i.video.clone(), wipe: i.wipe.clone(), ..ImageProps::new(i.asset, vec2(w, h)) });
        let mut only = Layer::new(id, &l.name, kind, l.start, l.end);
        only.pos = vec2(self.project.width as f32 / 2.0, self.project.height as f32 / 2.0).into();
        let mut p = self.project.clone();
        (p.captions, p.grain) = (None, 0.0);
        p.parts_mut().for_each(|s| s.layers.clear());
        for s in &mut p.scenes {
            (s.camera, s.drift, s.travel) = (None, 0.0, 0.0);
            (s.background, s.transition.kind) = (Fill::solid(Color::hex(0x121216)), TransitionKind::Cut);
        }
        p.part_mut(self.scene).layers.push(only);
        Some(p)
    }

    /// Ce qui est sous ce point de l'écran quand l'image est montrée en entier.
    pub fn subject_at(&self, id: u64, at: P, now: f64) -> Option<Mark> {
        let [x, y, w, h] = self.laid(id)?;
        let (u, v) = ((at.0 - x) / w, (at.1 - y) / h);
        let inside = (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
        let l = self.scene().layer(id).filter(|_| inside)?;
        Some(Mark { at: follow::moment(&self.project, l, (now - l.start).within(0.0, l.len())).t, x: u, y: v })
    }

    /// Garde au milieu ce que montre ce point. `fix` : le même sujet, retrouvé à un autre instant.
    pub fn center_on(&mut self, id: u64, m: Mark, fix: bool) -> Result<(), &'static str> {
        self.set_center(id, true)?;
        let near = self.scene().layer(id).and_then(|l| self.video_of(l)).map(|v| 0.5 / v.rate());
        let Some(Kind::Image(ImageProps { center: Some(Center { marks, .. }), .. })) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) else { return Err(PICTURE) };
        match near.filter(|_| fix) {
            None => *marks = vec![m],
            Some(n) => match marks.iter_mut().find(|k| (k.at - m.at).abs() < n) {
                Some(k) => *k = m,
                None => marks.push(m),
            },
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Drag, Effect, Element, Media};
    use motion_core::video::Video;
    use std::sync::Arc;

    fn filmed(a: Aspect) -> (Doc, u64) {
        let p = format!("{}/../motion-core/tests/videos/suivi.mp4", env!("CARGO_MANIFEST_DIR"));
        let mut d = Doc::new(Project::blank(a), None);
        d.scene_mut().layers.clear();
        let id = d.import(Media::Video(Arc::new(Video::open(std::path::Path::new(&p)).unwrap())), None, None, 0.0);
        (d, id)
    }

    fn props(d: &Doc, id: u64) -> &ImageProps {
        let Kind::Image(i) = &d.scene().layer(id).unwrap().kind else { panic!() };
        i
    }

    #[test]
    fn a_wide_video_fills_a_tall_screen_behind_the_titles() {
        let (mut d, id) = filmed(Aspect::Tall);
        let title = d.insert(Element::Title, None, 0.0);
        d.move_layer(id, 0);
        assert!(!covers(&d.project, d.scene().layer(id).unwrap(), 0.5));
        assert_eq!(d.apply(id, Drag::Effect(Effect::Center), 0.0), None);
        assert!(covers(&d.project, d.scene().layer(id).unwrap(), 0.5));
        assert_eq!(d.scene().layers.iter().map(|l| l.id).collect::<Vec<_>>(), [id, title]);
        let z = props(&d, id).size.v;
        assert!((z.x / z.y - 240.0 / 136.0).abs() < 0.02, "l'image ne se déforme pas : {z:?}");
        assert_eq!(props(&d, id).center, Some(Center::default()));
        // Le retirer laisse la vidéo en place.
        d.set_center(id, false).unwrap();
        assert!(props(&d, id).center.is_none() && props(&d, id).size.v == z);
    }

    #[test]
    fn a_small_picture_keeps_its_place() {
        let (mut d, id) = filmed(Aspect::Tall);
        d.scene_mut().layer_mut(id).unwrap().scale = vec2(0.5, 0.5).into();
        let before = props(&d, id).size.clone();
        d.set_center(id, true).unwrap();
        assert_eq!(props(&d, id).size, before);
        let t = d.insert(Element::Title, None, 0.0);
        assert!(d.set_center(t, true).is_err());
        assert!(d.apply(t, Drag::Effect(Effect::Center), 0.0).unwrap().contains("vidéo"));
    }

    #[test]
    fn a_click_on_the_whole_picture_shows_the_subject() {
        let (mut d, id) = filmed(Aspect::Tall);
        d.set_center(id, true).unwrap();
        let p = d.laid_out(id).unwrap();
        let (l, s) = (&p.scenes[d.scene].layers[0], &p.scenes[d.scene]);
        let b = content_area(l, 0.5);
        assert!(s.layers.len() == 1 && (b.w() - 1080.0).abs() < 1.0 && b.h() < 700.0, "{b:?}");
        // Le quart gauche, à mi-hauteur.
        let m = d.subject_at(id, (270.0, 960.0), 0.5).unwrap();
        assert!((m.x - 0.25).abs() < 1e-3 && (m.y - 0.5).abs() < 1e-3 && (m.at - 0.5).abs() < 0.02, "{m:?}");
        assert_eq!(d.subject_at(id, (270.0, 100.0), 0.5), None);
        d.center_on(id, m, false).unwrap();
        let marks = |d: &Doc| props(d, id).center.as_ref().unwrap().marks.clone();
        assert_eq!(marks(&d), [m]);
        // Une correction s'ajoute ; au même instant, elle remplace.
        let later = Mark { at: 0.8, x: 0.6, y: 0.4 };
        d.center_on(id, later, true).unwrap();
        d.center_on(id, Mark { x: 0.7, ..later }, true).unwrap();
        assert_eq!(marks(&d), [m, Mark { x: 0.7, ..later }]);
        // Un autre sujet efface le précédent.
        d.center_on(id, later, false).unwrap();
        assert_eq!(marks(&d), [later]);
    }
}
