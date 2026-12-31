//! « Photo en profondeur » : le sujet d'une photo passe devant son décor rebouché, avec ou sans titre entre les deux.

use motion_core::Within;
use crate::doc::{Doc, Element, luma};
use motion_core::Tuck;
use motion_core::camera::AWAY;
use motion_core::scene::{content_area, covers, layer_proj};
use motion_core::*;
use std::sync::Arc;

/// Distance entre le sujet et son décor, et place du titre entre les deux.
const GAP: f32 = 0.9;
const BETWEEN: f32 = 0.45;
/// À partir de cette note, l'image a un vrai ciel où glisser un titre.
const SKY: f32 = 0.35;

impl Doc {
    /// La photo d'un calque, s'il peut être séparé en deux plans.
    pub fn splittable(&self, id: u64) -> Result<Arc<Asset>, &'static str> {
        let s = self.scene();
        if s.layer(id).and_then(|l| s.camera_over(l, self.now.within(l.start, l.end - 1e-3))).and_then(Layer::filming).is_some_and(|f| f.travel > 0.0) {
            return Err("Une traversée la filme : cette photo est déjà en profondeur.");
        }
        let photo = |l: &Layer| match &l.kind {
            Kind::Image(i) if i.video.is_none() => Some((i.mount.clone(), self.project.assets.get(&i.asset)?.clone())),
            _ => None,
        };
        let (mount, a) = self.scene().layer(id).and_then(photo).ok_or("Cet effet s'applique à une photo")?;
        if mount.is_some_and(|m| m.style != MountStyle::Full) {
            return Err("Retire d'abord le cadre de cette photo, à droite.");
        }
        if a.has_holes() {
            return Err("Cette image n'a déjà plus de fond : pose-la sur un décor, et règle sa « Profondeur » à droite.");
        }
        Ok(a)
    }

    /// Le décor rebouché d'une photo déjà séparée : juste derrière elle, à la même place.
    pub fn backing(&self, id: u64) -> Option<u64> {
        let s = self.scene();
        let i = s.index_of(id)?;
        let twin = |l: &&Layer| matches!(&l.kind, Kind::Image(k) if k.back_of.is_some_and(|b| b.layer == id));
        s.layers[..i].iter().rev().find(twin).map(|l| l.id)
    }

    /// Glisse le décor rebouché derrière la photo, et la filme. Rend le calque à choisir ensuite.
    pub fn deepen(&mut self, id: u64, back: Arc<Asset>, title: bool) -> u64 {
        if self.backing(id).is_none() {
            // Dans une fenêtre, la photo garde sa place quelle que soit celle qui la remplace.
            if self.scene().layer(id).is_some_and(|l| matches!(&l.kind, Kind::Image(i) if i.mount.is_none())) {
                self.set_mount(id, Some(MountStyle::Full));
            }
            let asset = self.project.keep_asset(back);
            let new = self.project.new_id();
            let Some(i) = self.scene().index_of(id) else { return id };
            let l = &self.scene().layers[i];
            let full = covers(&self.project, l, l.rest_time() - l.start);
            let near = self.scene().layers.get(i + 1..).and_then(|r| r.iter().find(|l| !l.still)).map_or(*AWAY.start(), |l| l.away);
            let far = self.scene().layers[..i].iter().rev().find(|l| !l.still).map_or(*AWAY.end(), |l| l.away);
            let l = &mut self.scene_mut().layers[i];
            // Un décor qui remplissait l'image reste au fond : c'est le sujet qui avance.
            let (front, deep) = if full && l.away >= 1.0 { ((l.away - GAP).max(near), l.away) } else { (l.away, (l.away + GAP).min(far.max(l.away))) };
            let mut b = l.clone();
            (b.id, b.away) = (new, deep);
            b.name = format!("Fond de {}", l.name.lines().next().unwrap_or("la photo"));
            // L'ombre et le contour vont au sujet.
            l.away = front;
            let Kind::Image(k) = &mut l.kind else { return id };
            // C'est maintenant la caméra qui cadre.
            (k.cut.mode, k.center) = (CutMode::Auto, None);
            let Kind::Image(k) = &mut b.kind else { return id };
            (k.back_of, k.asset, k.cut, k.center) = (Some(BackOf { layer: id, asset: k.asset }), asset, Cut::default(), None);
            (b.shadow, b.glow, b.cutout) = (None, None, None);
            self.scene_mut().layers.insert(i, b);
        }
        // Une caméra le temps de la photo, si rien ne la filme déjà.
        let s = self.scene();
        let (from, to) = self.span_of(id).unwrap_or((0.0, 1.0));
        let over = s.layer(id).and_then(|l| s.camera_over(l, self.now.within(from, to - 1e-3))).map(|c| c.id);
        let fresh = over.is_none();
        let cam = match over {
            Some(c) => c,
            None => {
                let Ok(c) = self.film_at(from, None) else { return id };
                let l = self.scene_mut().layer_mut(c).unwrap();
                (l.start, l.end) = (from, to);
                _ = self.film_with(c, Some(Move::Forward));
                c
            }
        };
        self.choose_only(cam);
        if title {
            return self.title_behind(id);
        }
        if fresh && let Some(c) = self.eye_mut() {
            // Un fond un peu flou, comme avec un bon appareil photo.
            (c.blur, c.focus) = (0.3, vec![camera::Focus { t: 0.0, on: id }]);
        }
        cam
    }

    /// Glisse un titre, une forme ou un logo dans l'image qui est dessous : derrière le décor s'il se découpe sur le
    /// ciel, sinon derrière la personne.
    pub fn tuck(&mut self, id: u64, now: f64) -> Result<Tuck, &'static str> {
        const ALONE: &str = "Pose d'abord ce calque au-dessus d'une photo ou d'une vidéo";
        let l = self.scene().layer(id).ok_or(ALONE)?;
        let t = now.within(l.start, l.end - 1e-3);
        let order = self.scene().order(t);
        let at = order.iter().position(|i| self.scene().layers[*i].id == id).unwrap_or(0);
        let under = |i: &&usize| matches!(self.scene().layers[**i].kind, Kind::Image(_)) && self.scene().layers[**i].active_at(t);
        let below = order[..at].iter().rev().find(under).map(|i| &self.scene().layers[*i]).ok_or(ALONE)?;
        let sky = self.source(below, t).and_then(|a| cut::horizon(&a.image)).is_some_and(|h| h.score > SKY);
        let tuck = if sky { Tuck::Sky } else { Tuck::Subject };
        self.scene_mut().layer_mut(id).unwrap().tuck = Some(tuck);
        Ok(tuck)
    }

    /// Le titre déjà posé sur cette vidéo se glisse dedans ; s'il n'y en a pas, en voici un. Rend son calque.
    pub fn title_in(&mut self, id: u64, now: f64) -> Option<(u64, Tuck)> {
        let s = self.scene();
        let i = s.index_of(id)?;
        let (from, to) = (s.layers[i].start, s.layers[i].end);
        let t = now.within(from, to - 1e-3);
        let here = s.layers[i + 1..].iter().find(|l| matches!(l.kind, Kind::Text(_)) && l.active_at(t)).map(|l| l.id);
        if let Some(title) = here {
            self.choose_only(title);
            return Some((title, self.tuck(title, t).ok()?));
        }
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let l = &self.scene().layers[i];
        let seen = content_area(l, t - from).mapped(&layer_proj(&self.project, l, t - from));
        let line = self.source(l, t).and_then(|a| cut::horizon(&a.image)).filter(|h| h.score > SKY).map(|h| {
            let mut mid = h.line[cut::Horizon::BANDS / 4..cut::Horizon::BANDS * 3 / 4].to_vec();
            mid.sort_by(f32::total_cmp);
            seen.y0 + seen.h() * mid[mid.len() / 2]
        });
        let new = self.insert(Element::Title, Some(vec2(w / 2.0, h / 2.0)), t);
        let from = self.scene().index_of(new)?;
        let mut l = self.scene_mut().layers.remove(from);
        (l.start, l.end) = (t, to.min(t + 3.0));
        l.name = "Titre dans le décor".into();
        if let Kind::Text(x) = &mut l.kind {
            let (font, weight) = if w > h { ("Montserrat", 900) } else { ("Anton", 400) };
            *x = TextProps::new("TITRE", font, weight, 100.0);
            x.fit = w * 0.9;
        }
        let one = content_area(&l, 0.0);
        let k = (w * 0.84 / one.w().max(1.0)).min(h * 0.34 / one.h().max(1.0));
        if let Kind::Text(x) = &mut l.kind {
            x.size *= k;
        }
        let tall = one.h() * k;
        // Le bas des lettres touche le décor, sans que rien ne les cache tout à fait.
        let y = line.map_or(h * 0.34, |y| y - tall * 0.2);
        l.pos = vec2(w / 2.0, y.within(tall * 0.5 + h * 0.06, h * 0.8)).into();
        l.fill = Fill::solid(Color::hex(0xE01B24));
        l.enter = Some(motion_core::presets::Motion::new(motion_core::presets::Preset::Fade, 0.3));
        let i = self.scene().index_of(id)?;
        self.scene_mut().layers.insert(i + 1, l);
        self.choose_only(new);
        let tuck = self.tuck(new, t).ok()?;
        Some((new, tuck))
    }

    /// Cherche un décor qui ne va plus avec la photo de son sujet, parce qu'on l'a remplacée. En attendant qu'il se
    /// rebouche, il montre la nouvelle photo entière. Rend le calque du décor, et la photo à préparer.
    /// Cela fait partie du remplacement : ce n'est pas une étape de plus à annuler.
    pub fn stale(&mut self) -> Option<(u64, Arc<Asset>)> {
        let old = |s: &Scene, l: &Layer| match &l.kind {
            Kind::Image(ImageProps { back_of: Some(b), .. }) => s.layer(b.layer).is_some_and(|f| {
                f.id != l.id && matches!(&f.kind, Kind::Image(f) if f.asset != b.asset || f.video.is_some())
            }),
            _ => false,
        };
        if !self.project.parts().any(|(_, s)| s.layers.iter().any(|l| old(s, l))) {
            return None;
        }
        let settled = !self.moved();
        let found = self.restage();
        if settled {
            self.absorb();
        }
        found
    }

    fn restage(&mut self) -> Option<(u64, Arc<Asset>)> {
        let Project { scenes, assets, .. } = &mut self.project;
        for s in scenes {
            for i in 0..s.layers.len() {
                let Kind::Image(ImageProps { back_of: Some(b), .. }) = s.layers[i].kind else { continue };
                let Some(j) = s.index_of(b.layer).filter(|j| *j != i) else { continue };
                let Kind::Image(front) = s.layers[j].kind.clone() else { continue };
                if front.asset == b.asset && front.video.is_none() {
                    continue;
                }
                let (pos, away) = (s.layers[j].pos.clone(), s.layers[j].away);
                let l = &mut s.layers[i];
                let Kind::Image(k) = &mut l.kind else { continue };
                (k.asset, k.size, k.video) = (front.asset, front.size, front.video);
                if front.mount.is_none() {
                    l.pos = pos;
                }
                k.mount = front.mount;
                if let Some(t) = &mut k.video {
                    // Une vidéo ne se rebouche pas : les deux plans restent collés, et le titre passe entre eux.
                    (t.volume, k.back_of, l.away) = (0.0.into(), None, away);
                    continue;
                }
                match assets.get(&front.asset) {
                    // Une image déjà détourée n'a pas de décor à elle.
                    Some(a) if a.has_holes() => (k.back_of, l.visible) = (None, false),
                    Some(a) => return Some((l.id, a.clone())),
                    None => k.back_of = None,
                }
            }
        }
        None
    }

    /// Le décor attendu est prêt : il prend sa place, aussi dans les étapes d'annulation où on l'attendait.
    /// Sans lui, la photo reste entière.
    pub fn backed(&mut self, back: u64, a: &Arc<Asset>, new: Option<Arc<Asset>>) {
        for p in self.steps() {
            let Some(known) = p.assets.iter().find(|(_, x)| Arc::ptr_eq(x, a)).map(|x| *x.0) else { continue };
            let waits = |l: &Layer| {
                l.id == back && matches!(&l.kind, Kind::Image(ImageProps { asset, back_of: Some(b), .. }) if *asset == known && b.asset != known)
            };
            if !p.every().into_iter().any(waits) {
                continue;
            }
            let asset = new.clone().map_or(known, |n| p.keep_asset(n));
            p.parts_mut().flat_map(|s| &mut s.layers).for_each(|l| l.each_deep(&mut |l| {
                let on = waits(l);
                if let Kind::Image(k) = &mut l.kind
                    && on
                {
                    (k.asset, k.back_of) = (asset, k.back_of.map(|b| BackOf { asset: known, ..b }));
                }
            }));
        }
    }

    /// Vrai si l'image du calque `id` est claire entre ces deux hauteurs de la scène.
    fn light_behind(&self, id: u64, y0: f32, y1: f32) -> bool {
        let Some(l) = self.scene().layer(id) else { return false };
        let Kind::Image(k) = &l.kind else { return false };
        let Some(a) = self.project.assets.get(&k.asset) else { return false };
        let t = l.rest_time() - l.start;
        let b = content_area(l, t).mapped(&layer_proj(&self.project, l, t));
        let img = a.level(0.1);
        let (n, h) = (img.width() as usize, img.height() as f32);
        let row = |y: f32| (((y - b.y0) / b.h().max(1.0)).clamp(0.0, 1.0) * h) as usize * n;
        let part = &img.pixels()[row(y0)..row(y1).max(row(y0) + n).min(img.pixels().len())];
        let sum: f32 = part.iter().map(|p| luma(Color { r: p.red(), g: p.green(), b: p.blue(), a: 255 })).sum();
        sum / part.len().max(1) as f32 > 165.0
    }

    /// Un grand titre entre le sujet et son décor : la tête du sujet passe devant.
    fn title_behind(&mut self, id: u64) -> u64 {
        let Some(back) = self.backing(id) else { return id };
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let s = self.scene();
        let (l, b) = (s.layer(id).unwrap(), s.layer(back).unwrap());
        let (front, deep, start, end) = (l.away, b.away, l.start, l.end);
        let Kind::Image(k) = &l.kind else { return id };
        // Où est le sujet dans l'image, une fois la photo en place.
        let t = l.rest_time() - l.start;
        let seen = content_area(l, t).mapped(&layer_proj(&self.project, l, t));
        let own = self.project.assets.get(&k.asset).and_then(|a| a.bounds(true)).unwrap_or([0.2, 0.2, 0.8, 1.0]);
        let part = match (&k.mount, self.project.assets.get(&k.asset)) {
            (Some(m), Some(a)) => {
                let z = k.size.at(t);
                m.part(m.window(geom::Box2::centered(z.x, z.y)), a.image.width() as f32, a.image.height() as f32)
            }
            _ => [0.0, 0.0, 1.0, 1.0],
        };
        let top = seen.y0 + seen.h() * ((own[1] - part[1]) / (part[3] - part[1]).max(0.01)).clamp(0.0, 1.0);
        let new = self.insert(Element::Title, Some(vec2(w / 2.0, h / 2.0)), start);
        let i = self.scene().index_of(new).unwrap();
        let mut l = self.scene_mut().layers.remove(i);
        (l.start, l.end, l.away, l.still) = (start, end, front + (deep - front) * BETWEEN, false);
        l.name = "Titre derrière".into();
        if let Kind::Text(x) = &mut l.kind {
            // Des lettres larges dans une image large : il en reste toujours à lire de chaque côté du sujet.
            let (font, weight) = if w > h { ("Montserrat", 900) } else { ("Anton", 400) };
            *x = TextProps::new("TITRE", font, weight, 100.0);
            x.fit = w * 0.88;
        }
        // Presque toute la largeur, sans prendre plus de la moitié de la hauteur.
        let one = content_area(&l, 0.0);
        let k = (w * 0.84 / one.w().max(1.0)).min(h * 0.46 / one.h().max(1.0));
        if let Kind::Text(x) = &mut l.kind {
            x.size *= k;
        }
        let tall = one.h() * k;
        let y = (top - tall * 0.12).within(h * 0.07 + tall / 2.0, (h * 0.9 - tall / 2.0).max(h * 0.5));
        l.pos = vec2(w / 2.0, y).into();
        l.fill = Fill::solid(if self.light_behind(back, y - tall / 2.0, y + tall / 2.0) { Color::hex(0x14161C) } else { Color::hex(0xFFFFFF) });
        let i = self.scene().index_of(id).unwrap();
        self.scene_mut().layers.insert(i, l);
        self.sel = Some(new);
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Media;

    /// Une photo plein cadre et son décor.
    fn photo() -> (Doc, u64, Arc<Asset>) {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let a = templates::sample();
        let id = d.import(Media::Image(a.clone()), None, None, 0.0);
        let Kind::Image(i) = &mut d.layer_mut().unwrap().kind else { panic!() };
        i.size = vec2(1920.0, 1080.0).into();
        let back = Arc::new(Asset::plain(tiny_skia::Pixmap::new(64, 36).unwrap()));
        (d, id, back)
    }

    #[test]
    fn a_photo_becomes_two_planes_and_a_camera() {
        let (mut d, id, back) = photo();
        let old = d.scene().layer(id).unwrap().clone();
        d.deepen(id, back, false);
        let s = d.scene();
        let (b, f) = (&s.layers[0], &s.layers[1]);
        assert_eq!((s.layers.len(), f.id), (3, id));
        assert!(b.away > f.away + 0.5, "{} {}", b.away, f.away);
        // La même place, la même taille : au repos, l'image ne change pas.
        let (Kind::Image(x), Kind::Image(y), Kind::Image(z)) = (&b.kind, &f.kind, &old.kind) else { panic!() };
        assert!(x.size == z.size && y.size == z.size && b.pos == old.pos && f.pos == old.pos);
        assert_eq!((x.cut.mode, y.cut.mode), (CutMode::Keep, CutMode::Auto));
        assert_eq!(d.eye().unwrap().focus[0].on, id);
        assert_eq!(d.backing(id), Some(b.id));
        // Une seconde fois : rien ne se dédouble.
        let again = d.scene().layers[0].kind.clone();
        let Kind::Image(k) = &again else { panic!() };
        let back = d.project.assets[&k.asset].clone();
        d.deepen(id, back, false);
        assert_eq!(d.scene().layers.len(), 3);
    }

    #[test]
    fn a_title_slips_behind_the_subject() {
        let (mut d, id, back) = photo();
        let title = d.deepen(id, back, true);
        let s = d.scene();
        assert_eq!(s.layers.iter().map(|l| l.id).collect::<Vec<_>>()[1..3], [title, id]);
        let a: Vec<f32> = s.layers.iter().map(|l| l.away).collect();
        assert!(a[0] > a[1] && a[1] > a[2], "{a:?}");
        let l = s.layer(title).unwrap();
        let b = content_area(l, 1.0).mapped(&layer_proj(&d.project, l, 1.0));
        assert!(b.x0 > 0.0 && b.x1 < 1920.0 && b.y0 > 0.0 && b.y1 < 1080.0, "{b:?}");
        assert!(b.w() > 900.0 || b.h() > 400.0, "un grand titre : {b:?}");
        assert_eq!(d.sel, Some(title));
    }

    #[test]
    fn a_replaced_photo_comes_back_in_one_undo() {
        let (mut d, id, back) = photo();
        d.deepen(id, back, false);
        d.commit();
        let before = d.project.clone();
        let old = d.backing(id).unwrap();
        let sheet = || Arc::new(Asset::plain(tiny_skia::Pixmap::from_vec(vec![255; 80 * 60 * 4], tiny_skia::IntSize::from_wh(80, 60).unwrap()).unwrap()));
        let shown = |d: &Doc| match &d.scene().layer(old).unwrap().kind { Kind::Image(i) => d.project.assets[&i.asset].clone(), _ => panic!() };
        let (other, filled) = (sheet(), sheet());
        let was = match &d.scene().layer(id).unwrap().kind { Kind::Image(i) => i.asset, _ => panic!() };
        d.swap_image(id, was, other, 0.0);
        d.commit();
        // Le décor d'attente, puis le vrai, rejoignent le remplacement : ils ne font pas d'étape à eux.
        let (l, a) = d.stale().unwrap();
        assert!(!d.commit());
        d.backed(l, &a, Some(filled.clone()));
        assert!(!d.commit() && d.stale().is_none());
        d.undo();
        assert!(d.project == before && d.stale().is_none() && !d.commit() && d.can_redo());
        d.redo();
        assert!(Arc::ptr_eq(&shown(&d), &filled) && d.stale().is_none());

        // Annulé pendant l'attente : le décor prêt va dans l'étape à rétablir.
        let (third, full) = (sheet(), sheet());
        let was = match &d.scene().layer(id).unwrap().kind { Kind::Image(i) => i.asset, _ => panic!() };
        d.swap_image(id, was, third, 0.0);
        d.commit();
        let (l, a) = d.stale().unwrap();
        d.undo();
        d.backed(l, &a, Some(full.clone()));
        assert!(Arc::ptr_eq(&shown(&d), &filled) && !d.commit() && d.stale().is_none());
        d.redo();
        assert!(Arc::ptr_eq(&shown(&d), &full) && d.stale().is_none());
    }

    #[test]
    fn a_new_photo_gets_a_new_backdrop() {
        let (mut d, id, back) = photo();
        d.deepen(id, back.clone(), false);
        assert!(d.stale().is_none());
        let old = d.backing(id).unwrap();
        // Une copie de la scène garde son propre couple.
        let s = d.project.clone_scene(0);
        let Kind::Image(k) = &s.layers[0].kind else { panic!() };
        assert_eq!(k.back_of.unwrap().layer, s.layers[1].id);

        let other = Arc::new(Asset::plain(tiny_skia::Pixmap::from_vec(vec![255; 80 * 60 * 4], tiny_skia::IntSize::from_wh(80, 60).unwrap()).unwrap()));
        let was = match &d.scene().layer(id).unwrap().kind { Kind::Image(i) => i.asset, _ => panic!() };
        d.swap_image(id, was, other.clone(), 0.0);
        let (l, a) = d.stale().expect("un décor à refaire");
        assert!(l == old && Arc::ptr_eq(&a, &other));
        let shows = |d: &Doc| match &d.scene().layer(old).unwrap().kind { Kind::Image(i) => d.project.assets[&i.asset].clone(), _ => panic!() };
        assert!(Arc::ptr_eq(&shows(&d), &other), "en attendant, la photo entière");
        let filled = Arc::new(Asset::plain(tiny_skia::Pixmap::new(80, 60).unwrap()));
        d.backed(l, &a, Some(filled.clone()));
        assert!(d.stale().is_none() && Arc::ptr_eq(&shows(&d), &filled));
        // Les deux plans remplissent toujours l'image.
        let s = d.scene();
        assert!(s.layers.iter().filter(|l| !l.is_tool()).all(|l| covers(&d.project, l, 1.0)));
    }

    #[test]
    fn only_a_whole_photo_can_be_split() {
        let (mut d, id, _) = photo();
        assert!(d.splittable(id).is_ok());
        d.set_mount(id, Some(MountStyle::Polaroid));
        assert!(d.splittable(id).unwrap_err().contains("cadre"));
        let t = d.insert(Element::Title, None, 0.0);
        assert!(d.splittable(t).unwrap_err().contains("photo"));
        let o = d.insert(Element::Object(0), None, 0.0);
        assert!(d.splittable(o).unwrap_err().contains("plus de fond"));
    }

    #[test]
    fn a_title_goes_behind_the_scenery_of_what_is_under_it() {
        let trees = include_bytes!("../../motion-core/assets/pictures/baobabs.jpg");
        let photo = Arc::new(Asset::decode("Baobabs", trees.to_vec()).unwrap());
        let mut d = Doc::new(Project::fresh(Aspect::Tall), None);
        let id = d.insert(Element::Title, None, 0.0);
        assert!(d.tuck(id, 0.5).is_err(), "rien dessous");
        let under = d.import(crate::doc::Media::Image(photo), None, None, 0.0);
        d.stack(false, true);
        assert_eq!(d.tuck(id, 0.5), Ok(Tuck::Sky));
        // Un titre est déjà là : c'est lui qui sert. Sinon, en voici un, juste au-dessus.
        assert_eq!(d.title_in(under, 0.5), Some((id, Tuck::Sky)));
        d.choose_only(id);
        d.delete(0.0);
        let (new, tuck) = d.title_in(under, 0.5).unwrap();
        let s = d.scene();
        assert_eq!((s.index_of(new), tuck, d.sel), (s.index_of(under).map(|i| i + 1), Tuck::Sky, Some(new)));
        // L'éclair part de la tête de lecture.
        assert_eq!(d.apply(under, crate::doc::Drag::Effect(crate::doc::Effect::Flash), 1.0), None);
        let from = d.scene().layer(under).unwrap().start;
        let Kind::Image(i) = &d.scene().layer(under).unwrap().kind else { panic!() };
        assert!((i.flash.unwrap().at as f64 - (1.0 - from)).abs() < 1e-5);
        assert!(d.apply(new, crate::doc::Drag::Effect(crate::doc::Effect::Flash), 1.0).is_some());
    }
}
