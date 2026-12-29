//! La caméra vue de l'éditeur : un clip qu'on pose à n'importe quelle seconde, qu'on conduit à la main, et devant
//! lequel les calques se rangent en profondeur. Elle filme ce qui est plus bas qu'elle, le temps de son clip.

use motion_core::Within;
use crate::doc::Doc;
use crate::track::STAY;
use motion_core::camera::AWAY;
use motion_core::geom::Box2;
use motion_core::scene::{content_area, covers, layer_proj};
use motion_core::*;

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

/// Une caméra plus courte ne montrerait rien.
const SHORT: f64 = 1.0;

fn rig(l: &Layer) -> Option<&Rig> {
    if let Kind::Camera(r) = &l.kind { Some(r) } else { None }
}

impl Doc {
    /// La caméra dont on parle : le clip choisi si c'en est une, sinon celle qui filme à la tête de lecture.
    pub fn filming(&self) -> Option<&Layer> {
        let own = self.layer().filter(|l| rig(l).is_some());
        own.or_else(|| self.scene().camera_at(self.now))
    }

    fn rig_mut(&mut self) -> Option<&mut Rig> {
        let id = self.filming()?.id;
        match &mut self.scene_mut().layer_mut(id)?.kind {
            Kind::Camera(r) => Some(r),
            _ => None,
        }
    }

    /// La caméra, si c'est elle qu'on règle.
    pub fn camera(&self) -> Option<&Camera> {
        let r = self.layer().and_then(rig)?;
        r.camera.as_ref().filter(|_| r.travel <= 0.0)
    }

    /// Celle qui filme maintenant, même si on règle autre chose.
    pub fn eye(&self) -> Option<&Camera> {
        let r = self.filming().and_then(rig)?;
        r.camera.as_ref().filter(|_| r.travel <= 0.0)
    }

    /// Pour la régler.
    pub fn eye_mut(&mut self) -> Option<&mut Camera> {
        self.eye()?;
        self.rig_mut()?.camera.as_mut()
    }

    /// Début et durée de son clip.
    pub fn reel(&self) -> (f64, f64) {
        self.filming().map_or((0.0, 1.0), |l| (l.start, l.len()))
    }

    /// Vrai si la caméra traverse un nuage de photos.
    pub fn travels(&self) -> bool {
        self.filming().and_then(rig).is_some_and(|r| r.travel > 0.0)
    }

    /// Clip de la traversée, et la longueur de son chemin.
    pub fn travel_mut(&mut self) -> Option<&mut f32> {
        self.rig_mut().map(|r| &mut r.travel)
    }

    /// Pose une caméra à la tête de lecture, ou change le mouvement de celle qui y est. `None` : on la conduira
    /// soi-même.
    pub fn film(&mut self, kind: Option<Move>) -> Result<(), &'static str> {
        let id = match self.filming() {
            Some(l) => l.id,
            None => self.film_at(self.now, None)?,
        };
        self.film_with(id, kind)
    }

    /// Change le mouvement de ce clip de caméra.
    pub fn film_with(&mut self, id: u64, kind: Option<Move>) -> Result<(), &'static str> {
        let Some(l) = self.scene_mut().layer_mut(id).filter(|l| !l.locked) else { return Err("Cette caméra est verrouillée") };
        let long = l.len();
        let Kind::Camera(r) = &mut l.kind else { return Err("Ce clip n'est pas une caméra") };
        if r.travel > 0.0 {
            return Err("La traversée est déjà le mouvement de cette caméra. Arrête-la d'abord, à droite.");
        }
        let fresh = r.camera.is_none();
        r.drift = 0.0;
        let c = r.camera.get_or_insert_default();
        if fresh {
            c.blend = Some([false; 2]);
        }
        match kind {
            Some(k) => {
                let old = c.make.unwrap_or(Make::new(k));
                c.make = Some(Make { kind: k, flip: old.flip && k.turns(), ..old });
                // Le tremblement d'un mouvement tenu à l'épaule ne reste pas quand on en change.
                c.path = Pose::default().into();
            }
            None => c.free(long),
        }
        self.choose_only(id);
        if fresh && self.below(id).iter().all(|i| self.scene().layers[*i].away == 0.0) {
            self.stage_layers();
        }
        self.project.join_cameras();
        Ok(())
    }

    /// Un clip de caméra tout neuf à l'instant `t`, sur cette piste, ou au-dessus de tout ce qu'on voit.
    pub fn film_at(&mut self, t: f64, row: Option<usize>) -> Result<u64, &'static str> {
        if self.inside() {
            return Err("La caméra filme la vidéo entière : reviens-y d'abord");
        }
        let end = self.project.duration();
        let t = t.within(0.0, (end - SHORT).max(0.0));
        // Près de la fin, elle va jusqu'au bout plutôt que de laisser un petit reste.
        let long = if end - t < STAY * 1.3 { end - t } else { STAY };
        let id = self.project.new_id();
        let mut l = Layer::new(id, "Caméra", Kind::Camera(Rig::default()), t, t + long);
        l.still = true;
        self.scene_mut().layers.push(l);
        let row = row.or_else(|| self.over(id, t, long, false));
        self.put_clip(id, t, row);
        Ok(id)
    }

    /// Rangs des calques que filme cette caméra, du plus bas au plus haut.
    pub(crate) fn below(&self, id: u64) -> Vec<usize> {
        let s = self.scene();
        let Some(i) = s.index_of(id) else { return Vec::new() };
        let c = &s.layers[i];
        let met = |l: &Layer| !l.is_whole() && l.start < c.end - 1e-3 && l.end > c.start + 1e-3;
        s.layers[..i].iter().enumerate().filter(|(_, l)| met(l)).map(|(i, _)| i).collect()
    }

    /// Où est la caméra à cet instant de la vidéo, sans son tremblement.
    pub fn pose(&self, t: f64) -> Pose {
        let (from, long) = self.reel();
        self.eye().map_or(Pose::default(), |c| c.steady(t - from, long))
    }

    /// Met la caméra ici, à cet instant de la vidéo : une image clé s'y pose, et son mouvement devient libre.
    pub fn put_pose(&mut self, t: f64, p: Pose) {
        let (from, long) = self.reel();
        let Some(c) = self.eye_mut() else { return };
        c.free(long);
        c.path.set((t - from).within(0.0, long), p.sane(), true);
    }

    /// Image clé de la caméra à cet instant de la vidéo, à un demi-pas d'image près.
    pub fn pose_key(&self, t: f64, frame: f64) -> Option<usize> {
        let (from, long) = self.reel();
        self.eye()?.keys(long).iter().position(|k| (from + k.t - t).abs() < frame * 0.6)
    }

    /// Déplace l'image clé `i` de la caméra dans son clip, entre ses voisines.
    pub fn slide_pose(&mut self, i: usize, t: f64) {
        let (_, long) = self.reel();
        let Some(c) = self.eye_mut() else { return };
        c.free(long);
        let k = &mut c.path.keys;
        let Some(old) = k.get(i).map(|k| k.t) else { return };
        let lo = i.checked_sub(1).map_or(0.0, |j| k[j].t + 0.02);
        let hi = k.get(i + 1).map_or(long, |n| n.t - 0.02);
        k[i].t = if hi > lo { t.within(lo, hi) } else { old };
    }

    /// Allure du chemin qui mène à l'image clé `i` de la caméra, et de celui qui en part.
    pub fn ease_pose(&mut self, i: usize, e: Ease) {
        let (_, long) = self.reel();
        let Some(c) = self.eye_mut() else { return };
        c.free(long);
        let end = (i + 1).min(c.path.keys.len());
        c.path.keys[i.saturating_sub(1).min(end)..end].iter_mut().for_each(|k| k.ease = e);
    }

    /// Rend net le calque `on` à partir de cet instant de la vidéo.
    pub fn focus(&mut self, on: u64, t: f64) {
        let (from, long) = self.reel();
        let Some(c) = self.eye_mut() else { return };
        // Le premier calque net l'est dès le début.
        let t = if c.focus.is_empty() { 0.0 } else { (t - from).within(0.0, (long - 0.1).max(0.0)) };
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
        let Some(id) = self.filming().map(|l| l.id) else { return };
        let own = self.below(id);
        let seen: Vec<&Layer> = own.iter().map(|i| &self.scene().layers[*i]).collect();
        let all = places(&self.project, &seen);
        for (i, (away, still)) in own.into_iter().zip(all) {
            let l = &mut self.scene_mut().layers[i];
            (l.away, l.still) = (away, still);
        }
    }

    /// Remet à la même distance tous les calques qu'elle filme.
    pub fn flatten_layers(&mut self) {
        let Some(id) = self.filming().map(|l| l.id) else { return };
        for i in self.below(id) {
            self.scene_mut().layers[i].away = 0.0;
        }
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

    /// Sous une caméra, un calque rangé au rang `i` de la liste s'y dessine : sa profondeur se met entre celles de ses
    /// voisins.
    pub(crate) fn settle_away(&mut self, i: usize, want: f32) {
        let ls = &self.scene().layers;
        let Some(me) = ls.get(i).filter(|l| !l.is_whole()) else { return };
        let meets = |l: &Layer, o: &Layer| l.start < o.end - 1e-3 && l.end > o.start + 1e-3;
        let Some(c) = ls[i + 1..].iter().find(|c| rig(c).is_some_and(|r| r.camera.is_some()) && meets(c, me)) else { return };
        let deep = |l: &&Layer| !l.still && !l.is_whole() && l.follow.is_none() && meets(l, me) && meets(l, c);
        let behind = ls[..i].iter().rev().find(deep).map_or(*AWAY.end(), |l| l.away);
        let front = ls[i + 1..].iter().take_while(|l| l.id != c.id).find(deep).map_or(*AWAY.start(), |l| l.away);
        self.scene_mut().layers[i].away = want.max(front).min(behind);
    }
}

/// Profondeur de chaque calque, et s'il reste fixé à l'image.
fn places(p: &Project, layers: &[&Layer]) -> Vec<(f32, bool)> {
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
    for (i, l) in layers.iter().copied().enumerate().filter(|(_, l)| l.follow.is_none()) {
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
    let mut out: Vec<(f32, bool)> = vec![(0.0, false); layers.len()];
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
        Doc::new(Project::fresh(Aspect::Wide), None)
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

    fn order(d: &Doc) -> Vec<usize> {
        d.scene().order(d.now)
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
        d.sel = None;
        d.film(Some(Move::Orbit)).unwrap();
        assert_eq!(d.camera().unwrap().make, Some(Make::new(Move::Orbit)));
        let all = [back, far, photo, strip].map(|id| away(&d, id));
        assert!(all.windows(2).all(|a| a[0] > a[1] + 0.1), "{all:?}");
        // Le texte reste collé à sa bande, le bandeau de nom à l'écran.
        assert_eq!(away(&d, title), away(&d, strip));
        assert!(d.scene().layer(name).unwrap().still && !d.scene().layer(title).unwrap().still);
        // Changer de mouvement garde les réglages et l'étagement.
        d.scene_mut().layer_mut(far).unwrap().away = 2.5;
        d.eye_mut().unwrap().make.as_mut().unwrap().force = 0.8;
        d.film(Some(Move::Slide)).unwrap();
        assert_eq!(d.camera().unwrap().make, Some(Make { force: 0.8, ..Make::new(Move::Slide) }));
        assert_eq!(away(&d, far), 2.5);
    }

    #[test]
    fn a_camera_goes_anywhere_and_there_can_be_several() {
        let mut d = doc();
        let a = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        d.scene_mut().layer_mut(a).unwrap().end = 20.0;
        d.tidy();
        (d.sel, d.now) = (None, 6.0);
        d.film(Some(Move::Forward)).unwrap();
        let first = d.sel.unwrap();
        assert_eq!(d.span_of(first), Some((6.0, 11.0)));
        // Ailleurs, rien ne filme : une seconde se pose.
        (d.sel, d.now) = (None, 16.0);
        assert!(d.eye().is_none());
        d.film(None).unwrap();
        assert_eq!((d.span_of(d.sel.unwrap()), d.project.duration()), (Some((16.0, 20.0)), 20.0));
        assert!(d.camera().unwrap().make.is_none());
        // Un clic là où il y en a déjà une change son mouvement.
        (d.sel, d.now) = (Some(a), 8.0);
        d.film(Some(Move::Dive)).unwrap();
        assert_eq!((d.sel, d.scene().layers.len()), (Some(first), 3));
        // Un titre posé au-dessus ne bouge pas avec elle ; dessous, si.
        let title = d.insert(Element::Title, None, 0.0);
        d.settle_new(title, 8.0);
        d.absorb();
        let filmed = |d: &Doc| d.project.lens(d.scene(), d.scene().layer(title).unwrap(), 9.0).is_some_and(|z| z.eye.is_some());
        assert!(!filmed(&d));
        d.move_clip(title, 8.0, Some(0));
        assert!(filmed(&d));
    }

    #[test]
    fn layers_keep_the_order_of_the_list_once_spread() {
        // Un texte posé sur une bande, avec une photo rangée entre les deux.
        let mut d = doc();
        let strip = band(&mut d, 960.0, 900.0, 900.0, 160.0);
        let photo = band(&mut d, 1500.0, 400.0, 500.0, 500.0);
        let text = d.insert(Element::Text, Some(vec2(960.0, 900.0)), 0.0);
        d.sel = None;
        d.film(None).unwrap();
        assert_eq!(order(&d), [0, 1, 2, 3]);
        assert_eq!([strip, photo, text].map(|i| away(&d, i)), [away(&d, strip); 3]);
        for t in templates::ALL.iter() {
            let p = (t.build)(Aspect::Wide).unrolled();
            if p.layers().any(|l| matches!(l.kind, Kind::Camera(_))) {
                continue;
            }
            let mut d = Doc::new(p, None);
            d.film(Some(Move::Forward)).unwrap();
            let n = d.scene().layers.len();
            assert_eq!(order(&d), (0..n).collect::<Vec<_>>(), "{}", t.name);
        }
    }

    #[test]
    fn a_moved_layer_goes_where_the_tracks_say() {
        let mut d = doc();
        let a = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let b = band(&mut d, 1400.0, 300.0, 300.0, 300.0);
        let c = band(&mut d, 900.0, 800.0, 300.0, 300.0);
        d.sel = None;
        d.film(Some(Move::Forward)).unwrap();
        let top = d.insert(Element::Title, None, 0.0);
        d.put_clip(top, 0.0, Some(2));
        assert_eq!(order(&d), [0, 1, 2, 3, 4]);
        assert!(away(&d, top) <= away(&d, c));
        // Tout au fond, et retour.
        d.put_clip(top, 0.0, None);
        assert!(order(&d) == [0, 1, 2, 3, 4] && away(&d, top) >= away(&d, a));
        d.sel = Some(top);
        d.stack(true, false);
        assert!(away(&d, top) <= away(&d, a) && away(&d, top) >= away(&d, b));
        assert_eq!(order(&d), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn driving_a_ready_made_move_makes_it_free() {
        let mut d = doc();
        band(&mut d, 400.0, 300.0, 300.0, 300.0);
        d.scene_mut().layers[0].end = 10.0;
        d.tidy();
        (d.sel, d.now) = (None, 2.0);
        d.film(Some(Move::Slide)).unwrap();
        let (from, long) = d.reel();
        assert_eq!((from, long, d.pose_key(2.0, 0.03)), (2.0, 5.0, Some(0)));
        d.put_pose(4.0, Pose { z: 0.4, ..Pose::default() });
        let c = d.camera().unwrap();
        assert!(c.make.is_none() && c.path.keys.len() == 3);
        assert!((d.pose(4.0).z - 0.4).abs() < 1e-5);
        d.slide_pose(1, 99.0);
        assert!((d.camera().unwrap().path.keys[1].t - (long - 0.02)).abs() < 1e-9);
        d.commit();
        d.delete(0.0);
        d.commit();
        assert!(d.eye().is_none());
        d.undo();
        assert_eq!(d.eye().unwrap().path.keys.len(), 3);
    }

    #[test]
    fn the_first_sharp_layer_is_sharp_from_the_start() {
        let mut d = doc();
        let a = band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let b = band(&mut d, 1400.0, 300.0, 300.0, 300.0);
        d.sel = None;
        d.film(Some(Move::Forward)).unwrap();
        d.focus(a, 1.2);
        d.focus(b, 1.5);
        let c = d.camera().unwrap();
        assert_eq!(c.focus, [Focus { t: 0.0, on: a }, Focus { t: 1.5, on: b }]);
        assert!(c.blur > 0.0);
        // Un calque supprimé n'est plus à mettre au point ; supprimer la caméra ne touche pas aux calques.
        let cam = d.sel;
        d.sel = Some(b);
        d.delete(0.0);
        assert_eq!(d.eye().unwrap().focus.len(), 1);
        d.sel = cam;
        d.tidy();
        assert_eq!(d.sel, cam);
        d.delete(0.0);
        assert!(d.eye().is_none() && d.sel.is_none() && d.scene().layers.len() == 1);
    }

    #[test]
    fn a_crossing_keeps_its_own_camera() {
        let mut d = doc();
        band(&mut d, 400.0, 300.0, 300.0, 300.0);
        let id = d.film_at(0.0, None).unwrap();
        *d.travel_mut().unwrap() = 3.0;
        assert!(d.film(Some(Move::Forward)).is_err() && d.travels());
        assert!(d.film_with(id, None).is_err() && d.camera().is_none());
    }
}
