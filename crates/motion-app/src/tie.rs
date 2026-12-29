//! Accrocher un calque à un objet d'une vidéo ou d'une photo : poser le point, le corriger, le retirer.

use motion_core::Within;
use crate::doc::Doc;
use motion_core::cloud::Lens;
use motion_core::follow::{self, Follow, anchor, carrier, carries, resolve, source_at};
use motion_core::geom::Proj;
use motion_core::scene::layer_proj;
use motion_core::video::Mark;
use motion_core::*;

type P = (f32, f32);

const NOTHING: &str = "Pose le point sur une vidéo ou sur une photo";

/// Bout du trait d'une étiquette, et milieu de ses textes, dans le projet.
fn block(p: &Project, l: &Layer, t: f64) -> Option<(P, P)> {
    let l = resolve(p, l, t);
    let Kind::Label(k) = &l.kind else { return None };
    let (proj, c) = (layer_proj(p, &l, t), k.grips().1.center());
    Some((proj.map(k.arm.x, k.arm.y), proj.map(c.0, c.1)))
}

/// Endroit d'où part un calque : le point de l'étiquette, ou l'objet suivi.
pub fn dot(p: &Project, l: &Layer, t: f64) -> Option<P> {
    match &l.kind {
        Kind::Label(_) => Some(layer_proj(p, l, t).map(0.0, 0.0)),
        _ => anchor(p, l, t).map(|a| (a.at.x, a.at.y)),
    }
}

impl Doc {
    /// Comment la caméra montre un calque. S'il est derrière elle, comme sans caméra.
    fn lens(&self, l: &Layer, now: f64) -> Lens {
        self.project.lens(self.scene(), l, now).unwrap_or(Lens::FLAT)
    }

    /// Vidéo ou photo sous ce point de l'image, que le calque `id` pourrait suivre.
    pub fn ground(&self, id: u64, at: P, now: f64) -> Option<u64> {
        let p = &self.project;
        let shown = |l: &&Layer| l.id != id && l.active_at(now) && carries(l) && l.opacity.at(now - l.start) >= 0.02;
        let under = |l: &&Layer| {
            let Some(z) = p.lens(self.scene(), l, now) else { return false };
            let Some((u, v)) = source_at(p, l, now - l.start, z.under(at, p.center())) else { return false };
            // Le vide autour d'un logo ne se suit pas.
            let Some(a) = self.picture(l.id).map(|x| x.0) else { return true };
            let (w, h) = (a.image.width(), a.image.height());
            let q = a.image.pixel(((u * w as f32) as u32).min(w - 1), ((v * h as f32) as u32).min(h - 1));
            q.is_none_or(|c| c.alpha() > 25)
        };
        let s = self.scene();
        s.order(now).into_iter().rev().map(|i| &s.layers[i]).filter(shown).find(under).map(|l| l.id)
    }

    /// Vrai s'il y a quelque chose à suivre pendant ce calque.
    pub fn has_ground(&self, id: u64) -> bool {
        let own = self.span_of(id);
        self.scene().layers.iter().any(|l| l.id != id && carries(l) && own.is_none_or(|o| l.start < o.1 && l.end > o.0))
    }

    /// Vrai si le calque montre une vidéo ou une photo que d'autres suivent.
    fn followed(&self, id: u64) -> bool {
        self.scene().layers.iter().any(|l| l.follow.as_ref().is_some_and(|f| f.on == id))
    }

    /// Point posé sur l'image de `on`, à l'instant `now`.
    fn mark(&self, on: &Layer, at: P, now: f64) -> Option<Mark> {
        let t = now - on.start;
        let (x, y) = source_at(&self.project, on, t, at)?;
        Some(Mark { at: follow::moment(&self.project, on, t).t, x, y })
    }

    /// Accroche un calque à ce qui est sous ce point de l'image, à l'instant `now`.
    /// Il reste là où il est à l'écran ; d'une étiquette, seul le point va sur l'objet.
    pub fn attach(&mut self, id: u64, at: P, now: f64) -> Result<(), &'static str> {
        let on = self.ground(id, at, now).ok_or(NOTHING)?;
        // Une carte que la caméra approche emmène ce qui la suit : tout se compte dans le plan de la carte.
        let c = self.project.center();
        let near = self.lens(self.scene().layer(on).unwrap(), now);
        let seen_at = at;
        let at = near.under(at, c);
        let mark = self.mark(self.scene().layer(on).unwrap(), at, now).ok_or(NOTHING)?;
        if self.followed(id) {
            return Err("D'autres calques suivent déjà celui-ci : il ne peut pas en suivre un autre");
        }
        let l = self.scene().layer(id).filter(|l| !l.locked).ok_or("Ce calque est verrouillé")?;
        let t = (now - l.start).within(0.0, l.len());
        let grow = l.follow.as_ref().is_some_and(|f| f.grow);
        // Un titre déjà rangé quelque part y reste. Une étiquette neuve s'installe à côté de l'objet choisi.
        let was = self.lens(l, now);
        let near_it = |d: P| (d.0 - seen_at.0).hypot(d.1 - seen_at.1) < 2.0;
        let set = l.follow.is_some() || dot(&self.project, l, t).is_some_and(|d| near_it(was.over(d, c)));
        let old = block(&self.project, l, t).map(|b| near.under(was.over(b.1, c), c)).filter(|_| set);
        let pinned = matches!(&l.kind, Kind::Label(k) if k.pin.is_some());
        self.release(id, now);
        let size = (self.project.width as f32, self.project.height as f32);
        let free = self.lens(self.scene().layer(id).unwrap(), now);
        let l = self.scene_mut().layer_mut(id).unwrap();
        l.view_from(free, near, c);
        l.pos.map(|p| *p = vec2(p.x - at.0, p.y - at.1));
        l.follow = Some(Follow { on, marks: vec![mark], grow });
        if let Kind::Label(k) = &mut l.kind {
            l.pos = vec2(0.0, 0.0).into();
            // Trop près du point, le titre cacherait l'objet : il s'en écarte.
            let w = k.grips().1.w();
            let far = old.filter(|c| (c.0 - at.0).abs() > w * 0.55 || (c.1 - at.1).abs() > k.size * 1.8);
            match far {
                Some(c) => self.slide(id, c, now),
                None => {
                    let new = LabelProps::fresh(vec2(at.0, at.1), size);
                    (k.arm, k.left) = (new.arm, new.left);
                }
            }
        }
        if pinned {
            self.pin(id, true, now);
        }
        Ok(())
    }

    /// Corrige l'endroit de l'objet à l'instant `now`. Un point déjà posé sur cette image est déplacé.
    pub fn aim(&mut self, id: u64, at: P, now: f64) {
        let Some(l) = self.scene().layer(id).filter(|l| !l.locked) else { return };
        let Some(f) = &l.follow else {
            let t = now - l.start;
            // Un point libre emmène toute l'étiquette.
            return self.scene_mut().layer_mut(id).unwrap().pos.set(t, vec2(at.0, at.1), false);
        };
        let Some(on) = carrier(self.scene(), f, now) else { return };
        let Some(mark) = self.mark(on, at, now) else { return };
        let near = self.video_of(on).map(|v| 0.5 / v.rate());
        let marks = &mut self.scene_mut().layer_mut(id).unwrap().follow.as_mut().unwrap().marks;
        match marks.iter_mut().find(|m| near.is_none_or(|n| (m.at - mark.at).abs() < n)) {
            Some(m) => *m = mark,
            None => marks.push(mark),
        }
    }

    /// Ne garde que le premier point posé.
    pub fn forget_fixes(&mut self, id: u64) {
        if let Some(f) = self.scene_mut().layer_mut(id).and_then(|l| l.follow.as_mut()) {
            f.marks.truncate(1);
        }
    }

    /// Décroche un calque, qui reste où il est à l'instant `now`.
    pub fn release(&mut self, id: u64, now: f64) {
        let Some(l) = self.scene().layer(id) else { return };
        if let Some(a) = anchor(&self.project, l, (now - l.start).within(0.0, l.len())) {
            let (c, was) = (self.project.center(), self.lens(l, now));
            let l = self.scene_mut().layer_mut(id).unwrap();
            if let Kind::Label(LabelProps { pin: Some(q), .. }) = &mut l.kind {
                let (x, y) = was.under((q.x, q.y), c);
                *q = vec2(x, y);
            }
            l.unhook(a);
            let own = self.lens(self.scene().layer(id).unwrap(), now);
            self.scene_mut().layer_mut(id).unwrap().view_from(was, own, c);
        }
    }

    /// Place les textes d'une étiquette autour du point `c` du projet, sans déplacer son point.
    pub fn slide(&mut self, id: u64, c: P, now: f64) {
        let Some(l) = self.scene().layer(id).filter(|l| !l.locked) else { return };
        let r = resolve(&self.project, l, now - l.start);
        let Kind::Label(mut k) = r.kind.clone() else { return };
        let proj = layer_proj(&self.project, &r, now - l.start);
        let Some(inv) = proj.inverse() else { return };
        let (x, y) = Proj::unmap(&inv, c.0, c.1);
        k.place(vec2(x, y));
        // Le titre immobile l'est à l'écran, pas dans le plan de la carte.
        let pin = self.lens(l, now).over(proj.map(k.arm.x, k.arm.y), self.project.center());
        if let Some(Kind::Label(own)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            (own.arm, own.left) = (k.arm, k.left);
            own.pin = own.pin.map(|_| vec2(pin.0, pin.1));
        }
    }

    /// Le titre d'une étiquette reste immobile, ou accompagne son point.
    pub fn pin(&mut self, id: u64, on: bool, now: f64) {
        let Some(l) = self.scene().layer(id) else { return };
        let t = now - l.start;
        let Some((elbow, _)) = block(&self.project, l, t) else { return };
        let elbow = self.lens(l, now).over(elbow, self.project.center());
        let Kind::Label(r) = resolve(&self.project, l, t).kind.clone() else { return };
        if let Some(Kind::Label(own)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            own.pin = on.then_some(vec2(elbow.0, elbow.1));
            own.arm = r.arm;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Element, Media};
    use motion_core::video::Video;
    use std::sync::Arc;

    fn video(name: &str) -> Arc<Video> {
        let p = format!("{}/../motion-core/tests/videos/{name}", env!("CARGO_MANIFEST_DIR"));
        Arc::new(Video::open(std::path::Path::new(&p)).unwrap())
    }

    /// Une vidéo de 240 sur 135 qui remplit l'image.
    fn filmed() -> (Doc, u64) {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        d.scene_mut().layers.clear();
        let film = d.import(Media::Video(video("suivi.mp4")), None, None, 0.0);
        (d, film)
    }

    fn near(a: P, b: P) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 0.5
    }

    fn at(d: &Doc, id: u64, now: f64) -> P {
        let l = d.scene().layer(id).unwrap();
        dot(&d.project, l, now - l.start).unwrap()
    }

    fn texts(d: &Doc, id: u64, now: f64) -> P {
        let l = d.scene().layer(id).unwrap();
        block(&d.project, l, now - l.start).unwrap().1
    }

    #[test]
    fn a_label_sticks_to_a_card_the_camera_reaches() {
        let t = templates::ALL.iter().find(|t| t.name == "Rétrospective").unwrap();
        let mut d = Doc::new((t.build)(Aspect::Wide), None);
        let now = 1.0;
        // Une carte encore loin, là où rien ne la cache.
        let c = d.project.center();
        let free = |d: &Doc, id: u64| {
            let l = d.scene().layer(id).unwrap();
            let z = d.project.lens(d.scene(), l, now)?;
            let at = z.over((l.pos.v.x, l.pos.v.y), c);
            (z.zoom < 0.8 && d.ground(0, at, now) == Some(id)).then_some((at, z.zoom))
        };
        let (card, at, zoom) = d.cards().into_iter().find_map(|id| free(&d, id).map(|(a, z)| (id, a, z))).unwrap();
        let id = d.insert(Element::Label, Some(vec2(at.0, at.1)), 0.0);
        let shown = |d: &Doc, t: f64| {
            let l = d.scene().layer(id).unwrap();
            let z = d.project.lens(d.scene(), l, t).unwrap();
            (z.over(dot(&d.project, l, t).unwrap(), c), z.over(block(&d.project, l, t).unwrap().0, c), z.zoom * l.scale.v.x)
        };
        let before = shown(&d, now);
        d.attach(id, at, now).unwrap();
        assert_eq!(d.scene().layer(id).unwrap().follow.as_ref().unwrap().on, card);
        // À l'écran, rien n'a bougé ni changé de taille.
        let after = shown(&d, now);
        assert!(near(before.0, after.0) && (before.2 - after.2).abs() < 1e-3, "{before:?} {after:?}");
        // Puis elle accompagne la carte, qui grossit.
        let l = d.scene().layer(card).unwrap();
        let later = now + 0.8;
        let z = d.project.lens(d.scene(), l, later).unwrap();
        let there = z.over((l.pos.v.x, l.pos.v.y), c);
        assert!(near(shown(&d, later).0, there) && z.zoom > zoom * 1.1);
        // Un titre immobile le reste à l'écran.
        d.pin(id, true, now);
        assert!(near(shown(&d, now).1, after.1) && near(shown(&d, later).1, after.1));
        d.pin(id, false, now);
        d.release(id, now);
        assert!(near(shown(&d, now).0, before.0) && (shown(&d, now).2 - before.2).abs() < 1e-3);
        assert_eq!(d.scene().layer(id).unwrap().depth, None);
    }

    #[test]
    fn a_label_is_tied_to_what_is_under_its_dot() {
        let (mut d, film) = filmed();
        let id = d.insert(Element::Label, Some(vec2(1700.0, 200.0)), 0.0);
        // Neuve, elle s'installe à côté de l'objet choisi.
        d.attach(id, (1300.0, 900.0), 0.3).unwrap();
        let before = texts(&d, id, 0.3);
        assert!((before.0 - 1300.0).abs() < 500.0 && before.1 < 900.0);
        d.attach(id, (500.0, 700.0), 0.3).unwrap();
        let l = d.layer().unwrap();
        let f = l.follow.as_ref().unwrap();
        assert!(f.on == film && f.marks.len() == 1 && (f.marks[0].at - 0.3).abs() < 0.02);
        assert!((f.marks[0].x - 500.0 / 1920.0).abs() < 0.01 && l.pos.v == vec2(0.0, 0.0));
        // Le point va sur l'objet, les textes ne bougent pas.
        assert!(near(at(&d, id, 0.3), (500.0, 700.0)) && near(texts(&d, id, 0.3), before));
        // Un point posé juste sous les textes les repousse.
        d.slide(id, (520.0, 650.0), 0.3);
        d.attach(id, (500.0, 700.0), 0.3).unwrap();
        let c = texts(&d, id, 0.3);
        assert!((c.1 - 700.0).abs() > 100.0 && near(at(&d, id, 0.3), (500.0, 700.0)));
        // Un point corrigé sur la même image remplace le premier, ailleurs il s'ajoute.
        d.aim(id, (510.0, 705.0), 0.3);
        assert!(near(at(&d, id, 0.3), (510.0, 705.0)));
        assert_eq!(d.layer().unwrap().follow.as_ref().unwrap().marks.len(), 1);
        d.aim(id, (400.0, 300.0), 0.7);
        assert!(near(at(&d, id, 0.7), (400.0, 300.0)));
        assert_eq!(d.layer().unwrap().follow.as_ref().unwrap().marks.len(), 2);
        d.forget_fixes(id);
        let marks = &d.layer().unwrap().follow.as_ref().unwrap().marks;
        assert!(marks.len() == 1 && (marks[0].at - 0.3).abs() < 0.02);
        // Décrochée, elle reste où elle est.
        let (a, b) = (at(&d, id, 0.3), texts(&d, id, 0.3));
        d.release(id, 0.3);
        assert!(d.layer().unwrap().follow.is_none() && near(at(&d, id, 0.3), a) && near(texts(&d, id, 0.3), b));
    }

    #[test]
    fn a_text_or_a_logo_keeps_its_place_when_tied() {
        let (mut d, _) = filmed();
        for e in [Element::Title, Element::Logo] {
            let id = d.insert(e, Some(vec2(1200.0, 400.0)), 0.0);
            d.attach(id, (500.0, 700.0), 0.4).unwrap();
            let l = d.layer().unwrap();
            assert_eq!(l.pos.v, vec2(700.0, -300.0));
            assert!(near(layer_proj(&d.project, l, 0.4).map(0.0, 0.0), (1200.0, 400.0)));
        }
    }

    #[test]
    fn the_texts_go_where_they_are_dragged() {
        let (mut d, _) = filmed();
        let id = d.insert(Element::Label, Some(vec2(960.0, 540.0)), 0.0);
        d.attach(id, (960.0, 540.0), 0.3).unwrap();
        let dot = at(&d, id, 0.3);
        for c in [(300.0, 200.0), (1600.0, 900.0), (950.0, 300.0)] {
            d.slide(id, c, 0.3);
            assert!(near(texts(&d, id, 0.3), c) && near(at(&d, id, 0.3), dot));
        }
        // Immobile, le titre se glisse encore, et le rester ne le fait pas sauter.
        d.pin(id, true, 0.3);
        assert!(near(texts(&d, id, 0.3), (950.0, 300.0)));
        d.slide(id, (400.0, 800.0), 0.3);
        assert!(near(texts(&d, id, 0.3), (400.0, 800.0)));
        d.aim(id, (1000.0, 500.0), 0.3);
        assert!(near(texts(&d, id, 0.3), (400.0, 800.0)));
        d.pin(id, false, 0.3);
        assert!(near(texts(&d, id, 0.3), (400.0, 800.0)));
    }

    #[test]
    fn some_things_cannot_be_followed() {
        let (mut d, film) = filmed();
        let id = d.insert(Element::Label, Some(vec2(960.0, 540.0)), 0.0);
        // Hors de l'image, puis sur le vide d'un logo : c'est la vidéo derrière qui compte.
        assert!(d.attach(id, (-50.0, 540.0), 0.3).is_err());
        let logo = d.insert(Element::Logo, Some(vec2(960.0, 540.0)), 0.0);
        let Kind::Image(i) = &d.layer().unwrap().kind else { panic!() };
        let s = i.size.v;
        assert_eq!(d.ground(id, (960.0 - s.x / 2.0 + 2.0, 540.0 - s.y / 2.0 + 2.0), 0.3), Some(film));
        assert_eq!(d.ground(id, (960.0, 540.0), 0.3), Some(logo));
        // Une photo suivie ne peut pas en suivre une autre.
        d.attach(id, (960.0, 540.0), 0.3).unwrap();
        assert!(d.attach(logo, (200.0, 200.0), 0.3).is_err());
        d.scene_mut().layer_mut(id).unwrap().locked = true;
        assert!(d.attach(id, (200.0, 200.0), 0.3).is_err());
        // Un point déjà posé sur une photo est déplacé, quel que soit l'instant.
        d.scene_mut().layer_mut(id).unwrap().locked = false;
        d.aim(id, (970.0, 530.0), 0.7);
        assert_eq!(d.scene().layer(id).unwrap().follow.as_ref().unwrap().marks.len(), 1);
    }

    #[test]
    fn what_follows_survives_the_loss_of_its_video() {
        let (mut d, film) = filmed();
        let id = d.insert(Element::Label, Some(vec2(700.0, 600.0)), 0.0);
        d.attach(id, (900.0, 500.0), 0.3).unwrap();
        let (dot, block) = (at(&d, id, 0.3), texts(&d, id, 0.3));
        d.commit();
        // Supprimée.
        d.sel = Some(film);
        d.delete(0.3);
        assert!(d.scene().layer(id).unwrap().follow.is_none());
        assert!(near(at(&d, id, 0.3), dot) && near(texts(&d, id, 0.3), block));
        // Remplacée par une autre.
        d.commit();
        d.undo();
        d.import(Media::Video(video("images-b.mp4")), Some(film), None, 0.3);
        assert!(d.scene().layer(id).unwrap().follow.is_none() && near(at(&d, id, 0.3), dot));
        // Remplacée par elle-même.
        d.undo();
        let same = d.video_of(d.scene().layer(film).unwrap()).unwrap().clone();
        d.import(Media::Video(same), Some(film), None, 0.3);
        assert!(d.scene().layer(id).unwrap().follow.is_some());
    }

    #[test]
    fn copies_stay_on_the_object_and_never_follow_a_stranger() {
        let (mut d, film) = filmed();
        let id = d.insert(Element::Label, Some(vec2(700.0, 600.0)), 0.0);
        d.attach(id, (900.0, 500.0), 0.3).unwrap();
        let (dot, block) = (at(&d, id, 0.3), texts(&d, id, 0.3));
        // Dupliquée : même point, titre un peu plus loin.
        d.duplicate();
        let copy = d.sel.unwrap();
        assert!(near(at(&d, copy, 0.3), dot) && !near(texts(&d, copy, 0.3), block));
        // Collée tant que l'objet se voit, elle suit encore ; après lui, elle reste où elle était.
        d.sel = Some(id);
        d.copy(0.3);
        d.paste(0.3);
        assert_eq!(d.layer().unwrap().follow.as_ref().unwrap().on, film);
        let after = d.project.layer(film).unwrap().end + 1.0;
        d.paste(after);
        let pasted = d.sel.unwrap();
        assert!(d.layer().unwrap().follow.is_none() && near(at(&d, pasted, 0.3), dot) && near(texts(&d, pasted, 0.3), block));
        // Dans un autre projet, le même numéro montre autre chose.
        let (mut e, _) = filmed();
        std::mem::swap(&mut d.project, &mut e.project);
        let v = d.project.videos.values_mut().next().unwrap();
        *v = video("images-b.mp4");
        d.paste(0.3);
        assert!(d.layer().unwrap().follow.is_none());
    }
}
