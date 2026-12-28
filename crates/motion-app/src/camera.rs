//! La caméra d'une scène, vue de l'éditeur : la poser, l'enlever, la conduire à la main, et ranger les calques en
//! profondeur devant elle.

use motion_core::Within;
use crate::doc::Doc;
use motion_core::camera::AWAY;
use motion_core::geom::Box2;
use motion_core::scene::{content_area, covers, layer_proj};
use motion_core::*;

/// Ce que `Doc::sel` vaut quand c'est la caméra de la scène qu'on règle.
pub const CAMERA: u64 = u64::MAX;

/// Profondeur du décor du fond, du calque le plus loin, et du plus proche.
const BACK: f32 = 1.5;
const SPREAD: (f32, f32) = (0.75, -0.22);

/// Ce que fait la souris sur l'image quand on tient la caméra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Slide,
    Turn,
    Push,
}

impl Tool {
    pub const ALL: [(Tool, &'static str); 3] = [(Tool::Slide, "Glisser"), (Tool::Turn, "Tourner"), (Tool::Push, "Avancer")];

    pub fn next(self) -> Tool {
        let i = Tool::ALL.iter().position(|t| t.0 == self).unwrap();
        Tool::ALL[(i + 1) % Tool::ALL.len()].0
    }
}

impl Doc {
    /// La caméra, si c'est elle qu'on règle.
    pub fn camera(&self) -> Option<&Camera> {
        self.scene().camera.as_ref().filter(|_| self.sel == Some(CAMERA))
    }

    /// Vrai si une caméra montre cette scène.
    pub fn filmed(&self) -> bool {
        self.scene().eye().is_some()
    }

    /// Pose une caméra, ou change son mouvement. `None` : on la conduira soi-même.
    pub fn film(&mut self, kind: Option<Move>) -> Result<(), &'static str> {
        if self.inside() {
            return Err("La caméra filme la vidéo entière : reviens-y d'abord");
        }
        if self.travels() {
            return Err("La traversée est déjà le mouvement de caméra de cette scène. Arrête-la d'abord, à droite.");
        }
        let long = self.scene().duration;
        if self.scene().camera.is_none() && self.scene().layers.iter().all(|l| l.away == 0.0 && !l.still || matches!(l.kind, Kind::Pass(_))) {
            self.stage_layers();
        }
        let c = self.scene_mut().camera.get_or_insert_default();
        match kind {
            Some(k) => {
                let old = c.make.unwrap_or(Make::new(k));
                c.make = Some(Make { kind: k, flip: old.flip && k.turns(), ..old });
                // Le tremblement d'un mouvement tenu à l'épaule ne reste pas quand on en change.
                c.path = Pose::default().into();
            }
            None => c.free(long),
        }
        self.sel = Some(CAMERA);
        Ok(())
    }

    /// Donne à cette scène la caméra d'une autre. La mise au point ne garde que les calques qui sont ici.
    pub(crate) fn film_like(&mut self, mut c: Camera) {
        if self.film(None).is_err() {
            return;
        }
        c.focus.retain(|f| self.scene().layer(f.on).is_some());
        self.scene_mut().camera = Some(c);
    }

    /// Enlève la caméra. Les calques gardent leur profondeur : ils la retrouveront avec la suivante.
    pub fn unfilm(&mut self) {
        self.scene_mut().camera = None;
        if self.sel == Some(CAMERA) {
            self.sel = None;
        }
    }

    /// Où est la caméra à cet instant de la scène, sans son tremblement.
    pub fn pose(&self, lt: f64) -> Pose {
        let s = self.scene();
        s.camera.as_ref().map_or(Pose::default(), |c| c.steady(lt, s.duration))
    }

    /// Met la caméra ici, à cet instant : une image clé s'y pose, et son mouvement devient libre.
    pub fn put_pose(&mut self, lt: f64, p: Pose) {
        let long = self.scene().duration;
        let Some(c) = &mut self.scene_mut().camera else { return };
        c.free(long);
        c.path.set(lt.within(0.0, long), p.sane(), true);
    }

    /// Image clé de la caméra à cet instant, à un demi-pas d'image près.
    pub fn pose_key(&self, lt: f64, frame: f64) -> Option<usize> {
        let s = self.scene();
        s.camera.as_ref()?.keys(s.duration).iter().position(|k| (k.t - lt).abs() < frame * 0.6)
    }

    /// Déplace l'image clé `i` de la caméra dans le temps, entre ses voisines.
    pub fn slide_pose(&mut self, i: usize, t: f64) {
        let long = self.scene().duration;
        let Some(c) = &mut self.scene_mut().camera else { return };
        c.free(long);
        let k = &mut c.path.keys;
        let Some(old) = k.get(i).map(|k| k.t) else { return };
        let lo = i.checked_sub(1).map_or(0.0, |j| k[j].t + 0.02);
        let hi = k.get(i + 1).map_or(long, |n| n.t - 0.02);
        k[i].t = if hi > lo { t.within(lo, hi) } else { old };
    }

    /// Allure du chemin qui mène à l'image clé `i` de la caméra, et de celui qui en part.
    pub fn ease_pose(&mut self, i: usize, e: Ease) {
        let long = self.scene().duration;
        let Some(c) = &mut self.scene_mut().camera else { return };
        c.free(long);
        let end = (i + 1).min(c.path.keys.len());
        c.path.keys[i.saturating_sub(1).min(end)..end].iter_mut().for_each(|k| k.ease = e);
    }

    /// Rend net le calque `on` à partir de cet instant.
    pub fn focus(&mut self, on: u64, lt: f64) {
        let long = self.scene().duration;
        let Some(c) = &mut self.scene_mut().camera else { return };
        // Le premier calque net l'est dès le début.
        let t = if c.focus.is_empty() { 0.0 } else { lt.within(0.0, (long - 0.1).max(0.0)) };
        c.focus.retain(|f| (f.t - t).abs() > 0.05);
        c.focus.push(Focus { t, on });
        c.focus.sort_by(|a, b| a.t.total_cmp(&b.t));
        if c.blur == 0.0 {
            c.blur = 0.5;
        }
    }

    /// Éloigne les fonds, rapproche ce qui passe devant : du plus lointain au plus proche, dans l'ordre des calques.
    /// Un texte reste avec la bande qui le porte ; un logo dans un coin et une ligne qui défile ne bougent pas.
    pub fn stage_layers(&mut self) {
        let all = places(&self.project, self.scene());
        for (l, (away, still)) in self.scene_mut().layers.iter_mut().zip(all) {
            (l.away, l.still) = (away, still);
        }
    }

    /// Remet tous les calques à la même distance.
    pub fn flatten_layers(&mut self) {
        self.scene_mut().layers.iter_mut().for_each(|l| l.away = 0.0);
    }

    /// Devant une caméra, un calque qu'on vient de poser passe devant les autres, comme dans la liste.
    pub(crate) fn come_front(&mut self, id: u64) {
        if !self.filmed() {
            return;
        }
        let Some(i) = self.scene().index_of(id) else { return };
        let l = &self.scene().layers[i];
        let full = covers(&self.project, l, l.rest_time() - l.start);
        self.settle_away(i, if full { BACK } else { 0.0 });
    }

    /// Un calque qu'on vient de lâcher sur l'image se voit là où on l'a lâché, même si la caméra a bougé.
    pub fn keep_seen(&mut self, id: u64, lt: f64) {
        let s = self.scene();
        let Some(z) = s.layer(id).and_then(|l| self.project.lens(s, l, lt)).filter(|z| z.eye.is_some()) else { return };
        let c = self.project.center();
        let Some(l) = self.scene_mut().layer_mut(id) else { return };
        l.pos.map(|p| {
            let (x, y) = z.under((p.x, p.y), c);
            *p = vec2(x, y);
        });
    }

    /// Un calque rangé au rang `i` de la liste s'y dessine : sa profondeur se met entre celles de ses voisins.
    pub(crate) fn settle_away(&mut self, i: usize, want: f32) {
        if !self.filmed() {
            return;
        }
        let ls = &mut self.scene_mut().layers;
        let deep = |l: &&Layer| !l.still && l.follow.is_none();
        let behind = ls[..i].iter().rev().find(deep).map_or(*AWAY.end(), |l| l.away);
        let front = ls.get(i + 1..).and_then(|r| r.iter().find(deep)).map_or(*AWAY.start(), |l| l.away);
        if let Some(l) = ls.get_mut(i) {
            l.away = want.max(front).min(behind);
        }
    }
}

/// Profondeur de chaque calque, et s'il reste fixé à l'image.
fn places(p: &Project, s: &Scene) -> Vec<(f32, bool)> {
    let (w, h) = (p.width as f32, p.height as f32);
    let edge = w.min(h) * 0.03;
    let bounds = |l: &Layer| {
        let t = l.rest_time() - l.start;
        content_area(l, t).mapped(&layer_proj(p, l, t))
    };
    struct Group {
        ids: Vec<usize>,
        /// Ce qui peut porter d'autres calques : une bande, une carte, un titre.
        base: Box2,
        back: bool,
        text: bool,
        still: bool,
    }
    let mut groups: Vec<Group> = Vec::new();
    for (i, l) in s.layers.iter().enumerate().filter(|(_, l)| l.follow.is_none() && !matches!(l.kind, Kind::Pass(_))) {
        let b = bounds(l);
        let full = covers(p, l, l.rest_time() - l.start);
        // Une ombre ou un voile qui couvre tout laisse voir ce qui est derrière : il reste à son rang.
        if full && groups.iter().all(|g| g.back) {
            match groups.last_mut() {
                Some(g) => g.ids.push(i),
                None => groups.push(Group { ids: vec![i], base: Box2::EMPTY, back: true, text: false, still: false }),
            }
            continue;
        }
        let text = matches!(l.kind, Kind::Text(_));
        let still = is_fixed(l, &b, w, h);
        let on = groups.iter().rposition(|g| !g.back && !g.base.is_empty() && inside(&b, &g.base.grow(edge)) >= 0.85);
        let on = on.or_else(|| groups.last().filter(|g| text && g.text && !still && !g.still).map(|_| groups.len() - 1));
        let area = b.w() * b.h() / (w * h);
        let carries = text || area < 0.3 && matches!(&l.kind, Kind::Shape(_)) || matches!(&l.kind, Kind::Image(i) if i.mount.is_some());
        let base = if carries && !full { b } else { Box2::EMPTY };
        match on {
            // Ce qui est entre les deux vient avec : sinon l'ordre des calques changerait.
            Some(k) => {
                let more: Vec<Group> = groups.drain(k + 1..).collect();
                let g = &mut groups[k];
                for m in more {
                    g.ids.extend(m.ids);
                    g.still |= m.still;
                }
                g.ids.push(i);
                g.still |= still;
                g.text |= text;
                if !base.is_empty() && !full {
                    g.base = if g.base.is_empty() { base } else { g.base.union(&base) };
                }
            }
            None => groups.push(Group { ids: vec![i], base, back: false, text, still }),
        }
    }
    // Une transition reste devant la caméra.
    let mut out: Vec<(f32, bool)> = s.layers.iter().map(|l| (0.0, matches!(l.kind, Kind::Pass(_)))).collect();
    let n = groups.iter().filter(|g| !g.back && !g.still).count();
    let mut k = 0;
    for g in groups {
        let away = match () {
            _ if g.back => BACK,
            _ if g.still => 0.0,
            _ if n == 1 => 0.0,
            _ => {
                let u = k as f32 / (n - 1) as f32;
                k += 1;
                ((SPREAD.0 + (SPREAD.1 - SPREAD.0) * u) * 100.0).round() / 100.0
            }
        };
        g.ids.iter().for_each(|i| out[*i] = (away, g.still));
    }
    out
}

/// Part de `a` qui est dans `b`.
fn inside(a: &Box2, b: &Box2) -> f32 {
    let w = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let h = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    w * h / (a.w() * a.h()).max(1.0)
}

/// Un bandeau de nom, une ligne qui défile ou un logo dans un coin tiennent à l'écran, pas au décor.
fn is_fixed(l: &Layer, b: &Box2, w: f32, h: f32) -> bool {
    match &l.kind {
        Kind::Banner(_) => true,
        Kind::Text(t) => t.ticker != 0.0,
        Kind::Image(_) => {
            let c = b.center();
            let side = |v: f32, m: f32| v < m * 0.22 || v > m * 0.78;
            b.w() * b.h() < w * h * 0.05 && side(c.0, w) && side(c.1, h)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Element, Media};

    fn doc() -> Doc {
        Doc::new(Project::blank(Aspect::Wide), None)
    }

    fn band(d: &mut Doc, x: f32, y: f32, w: f32, h: f32) -> u64 {
        let id = d.insert(Element::Shape(ShapeKind::Rect), Some(vec2(x, y)), 0.0);
        let Kind::Shape(s) = &mut d.layer_mut().unwrap().kind else { panic!() };
        s.size = vec2(w, h).into();
        id
    }

    fn away(d: &Doc, id: u64) -> f32 {
        d.scene().layer(id).unwrap().away
    }

    #[test]
    fn a_first_camera_spreads_the_layers_from_back_to_front() {
        let mut d = doc();
        let back = band(&mut d, 960.0, 540.0, 1920.0, 1080.0);
        let far = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let photo = d.import(Media::Image(templates::sample()), None, None, 0.0);
        let strip = band(&mut d, 960.0, 900.0, 900.0, 160.0);
        let title = d.insert(Element::Text, Some(vec2(960.0, 900.0)), 0.0);
        let name = d.insert(Element::Banner(BannerStyle::ALL[0].0), None, 0.0);
        d.film(Some(Move::Orbit)).unwrap();
        assert_eq!(d.camera().unwrap().make, Some(Make::new(Move::Orbit)));
        let all = [back, far, photo, strip].map(|id| away(&d, id));
        assert!(all.windows(2).all(|a| a[0] > a[1] + 0.1), "{all:?}");
        // Le texte reste collé à sa bande, le bandeau de nom à l'écran.
        assert_eq!(away(&d, title), away(&d, strip));
        assert!(d.scene().layer(name).unwrap().still && !d.scene().layer(title).unwrap().still);
        // Changer de mouvement garde les réglages et l'étagement.
        d.scene_mut().layer_mut(far).unwrap().away = 2.5;
        d.scene_mut().camera.as_mut().unwrap().make.as_mut().unwrap().force = 0.8;
        d.film(Some(Move::Slide)).unwrap();
        assert_eq!(d.camera().unwrap().make, Some(Make { force: 0.8, ..Make::new(Move::Slide) }));
        assert_eq!(away(&d, far), 2.5);
    }

    #[test]
    fn layers_keep_the_order_of_the_list_once_spread() {
        // Un texte posé sur une bande, avec une photo rangée entre les deux.
        let mut d = doc();
        let strip = band(&mut d, 960.0, 900.0, 900.0, 160.0);
        let photo = band(&mut d, 1500.0, 400.0, 500.0, 500.0);
        let text = d.insert(Element::Text, Some(vec2(960.0, 900.0)), 0.0);
        d.film(None).unwrap();
        assert_eq!(d.scene().order(), [0, 1, 2]);
        assert_eq!([strip, photo, text].map(|i| away(&d, i)), [away(&d, strip); 3]);
        for t in templates::ALL.iter() {
            let mut d = Doc::new((t.build)(Aspect::Wide), None);
            for i in 0..d.project.scenes.len() {
                d.scene = i;
                if d.travels() || d.filmed() {
                    continue;
                }
                d.film(Some(Move::Forward)).unwrap();
                let n = d.scene().layers.len();
                assert_eq!(d.scene().order(), (0..n).collect::<Vec<_>>(), "{} {i}", t.name);
            }
        }
    }

    #[test]
    fn a_new_layer_comes_in_front_and_a_moved_one_goes_where_the_list_says() {
        let mut d = doc();
        let a = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let b = band(&mut d, 1400.0, 300.0, 300.0, 300.0);
        let c = band(&mut d, 900.0, 800.0, 300.0, 300.0);
        d.film(Some(Move::Forward)).unwrap();
        let top = d.insert(Element::Title, None, 0.0);
        assert_eq!(d.scene().order(), [0, 1, 2, 3]);
        assert!(away(&d, top) <= away(&d, c));
        // Du haut de la liste vers le fond, et retour.
        d.move_layer(top, 4);
        assert_eq!(d.scene().order(), [0, 1, 2, 3]);
        assert!(away(&d, top) >= away(&d, a));
        d.sel = Some(top);
        d.stack(true, true);
        assert!(away(&d, top) <= away(&d, c) && away(&d, b) > away(&d, c));
        assert_eq!(d.scene().order(), [0, 1, 2, 3]);
    }

    #[test]
    fn driving_a_ready_made_move_makes_it_free() {
        let mut d = doc();
        d.film(Some(Move::Slide)).unwrap();
        let long = d.scene().duration;
        assert_eq!(d.pose_key(0.0, 0.03), Some(0));
        d.put_pose(long / 2.0, Pose { z: 0.4, ..Pose::default() });
        let c = d.camera().unwrap();
        assert!(c.make.is_none() && c.path.keys.len() == 3);
        assert!((d.pose(long / 2.0).z - 0.4).abs() < 1e-5);
        d.slide_pose(1, 99.0);
        assert!((d.camera().unwrap().path.keys[1].t - (long - 0.02)).abs() < 1e-9);
        d.commit();
        d.unfilm();
        d.commit();
        d.undo();
        assert_eq!(d.scene().camera.as_ref().unwrap().path.keys.len(), 3);
    }

    #[test]
    fn the_first_sharp_layer_is_sharp_from_the_start() {
        let mut d = doc();
        let a = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let b = band(&mut d, 1400.0, 300.0, 300.0, 300.0);
        d.film(Some(Move::Forward)).unwrap();
        d.focus(a, 1.2);
        d.focus(b, 1.5);
        let c = d.camera().unwrap();
        assert_eq!(c.focus, [Focus { t: 0.0, on: a }, Focus { t: 1.5, on: b }]);
        assert!(c.blur > 0.0);
        // Un calque supprimé n'est plus à mettre au point ; supprimer la caméra ne touche pas aux calques.
        d.sel = Some(b);
        d.delete(0.0);
        assert_eq!(d.scene().camera.as_ref().unwrap().focus.len(), 1);
        d.sel = Some(CAMERA);
        d.tidy();
        assert_eq!(d.sel, Some(CAMERA));
        d.delete(0.0);
        assert!(d.scene().camera.is_none() && d.sel.is_none() && d.scene().layers.len() == 1);
    }

    #[test]
    fn a_crossing_keeps_its_own_camera() {
        let mut d = doc();
        d.scene_mut().travel = 3.0;
        assert!(d.film(Some(Move::Forward)).is_err());
        assert!(d.scene().camera.is_none());
    }
}
