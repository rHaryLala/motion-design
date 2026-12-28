//! Les réglages qui valent pour tout un modèle : la photo qui prend la place d'un exemple détouré, la couleur
//! changée partout, et la phrase calée sur une voix.

use crate::doc::{Doc, Media, luma};
use motion_core::audio::Audio;
use motion_core::presets::Preset;
use motion_core::*;
use std::sync::Arc;

/// Une photo dont on attend le détourage, pour donner à son sujet la place de l'ancien.
pub struct Fit {
    layer: u64,
    asset: u64,
    /// Taille donnée en attendant : si elle a changé, quelqu'un s'en est occupé.
    size: Vec2,
    /// Place de l'ancien sujet, autour du centre du calque.
    place: [f32; 4],
}

impl Fit {
    pub fn of(&self, layer: u64) -> bool {
        self.layer == layer
    }
}

/// Une couleur en cours d'essai, à la place d'une autre.
pub struct Trial {
    base: Project,
    from: Color,
    to: Color,
    made: Project,
}

/// Ce que montre un calque, autour de son centre.
pub fn place(a: &Asset, cut: CutMode, size: Vec2) -> Option<[f32; 4]> {
    let [x0, y0, x1, y1] = a.bounds(cut == CutMode::Auto)?;
    Some([(x0 - 0.5) * size.x, (y0 - 0.5) * size.y, (x1 - 0.5) * size.x, (y1 - 0.5) * size.y])
}

/// Met ce que montre un calque, autour de son centre en `now`, à la place de ce qu'il montrait en `was`, `k` fois
/// plus grand. `floor` : posé sur le même sol, comme une personne ; sinon le milieu ne bouge pas, comme un logo.
fn stand(l: &mut Layer, was: [f32; 4], now: [f32; 4], k: f32, floor: bool) {
    let (turn, zoom) = (l.rot.v, l.scale.v);
    let Kind::Image(i) = &mut l.kind else { return };
    i.size.map(|s| *s = vec2(s.x * k, s.y * k));
    let x = (was[0] + was[2] - (now[0] + now[2]) * k) / 2.0 * zoom.x;
    let y = if floor { was[3] - now[3] * k } else { (was[1] + was[3] - (now[1] + now[3]) * k) / 2.0 } * zoom.y;
    let (s, c) = turn.to_radians().sin_cos();
    l.pos.map(|p| *p = vec2(p.x + x * c - y * s, p.y + x * s + y * c));
}

/// Vrai si le fond de la scène est sombre.
fn dark(s: &Scene) -> bool {
    let b = &s.background;
    let c = match b.mode {
        FillMode::None => return true,
        FillMode::Solid => b.c1.v,
        _ => b.c1.v.lerp(&b.c2.v, 0.5),
    };
    luma(c) < 80.0
}

/// Un sujet garde la hauteur de l'ancien, sans envahir l'image s'il est bien plus large.
fn subject(was: [f32; 4], now: [f32; 4]) -> f32 {
    let (w, h, ow, oh) = (now[2] - now[0], now[3] - now[1], was[2] - was[0], was[3] - was[1]);
    (oh / h).min(ow.max(oh * 0.6) * 1.35 / w)
}

impl Doc {
    /// Vrai si l'image `asset` du projet tient la place d'un logo, que `new` vient prendre.
    fn is_emblem(&self, asset: u64, cut: CutMode, new: &Asset) -> bool {
        let Some(a) = self.project.assets.get(&asset) else { return false };
        let logo = templates::logo();
        let ours = Arc::ptr_eq(a, &logo) || a.bytes == logo.bytes;
        let treated = |l: &Layer| {
            let drawn = l.enter.is_some_and(|e| e.preset == Preset::Draw);
            matches!(&l.kind, Kind::Image(i) if i.asset == asset && i.video.is_none() && (i.relief.is_some() || drawn))
        };
        ours || (cut == CutMode::Keep && a.has_holes() && cut::graphic(&a.image) && cut::graphic(&new.image)) || self.project.layers().any(treated)
    }

    /// Met `new` à la place de l'image `asset`, partout où elle est montrée si c'est un logo ou un sujet détouré.
    /// Sinon, seulement sur le calque `id` de la scène ouverte.
    pub fn swap_image(&mut self, id: u64, asset: u64, new: Arc<Asset>, t: f64) {
        let Some(Kind::Image(p)) = self.scene().layer(id).map(|l| &l.kind) else { return };
        let emblem = p.video.is_none() && self.is_emblem(asset, p.cut.mode, &new);
        // Un logo sur fond blanc perd ce fond. Un fond sombre ou coloré fait partie de lui.
        let new = if emblem && !new.has_holes() { new.freed().map_or(new, Arc::new) } else { new };
        let shared = emblem || self.project.assets.get(&asset).is_some_and(|a| a.has_holes());
        let here = self.scene;
        let mut all: Vec<(usize, u64)> = vec![(here, id)];
        if shared {
            for (n, s) in self.project.parts() {
                for l in &s.layers {
                    match &l.kind {
                        Kind::Image(i) if i.asset == asset && i.video.is_none() && l.id != id => all.push((n, l.id)),
                        Kind::Banner(b) if b.logo == Some(asset) => all.push((n, l.id)),
                        _ => {}
                    }
                }
            }
        }
        let known = self.project.keep_asset(new.clone());
        for (n, id) in all {
            self.scene = n;
            if let Some(Kind::Banner(b)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
                b.logo = Some(known);
                continue;
            }
            let start = self.scene().layer(id).map_or(0.0, |l| l.start);
            self.put_image(id, known, &new, emblem, if n == here { t } else { start });
        }
        self.scene = here;
    }

    /// Montre l'image `known` sur un calque, à la place de celle qui s'y trouvait.
    fn put_image(&mut self, id: u64, known: u64, new: &Arc<Asset>, emblem: bool, t: f64) {
        let l = self.scene().layer(id).unwrap();
        let Kind::Image(p) = &l.kind else { return };
        let old = p.video.is_none().then(|| self.project.assets.get(&p.asset).cloned()).flatten();
        // Une photo entière qui remplace un sujet détouré se détoure à son tour, et prend sa place.
        let mut mode = if emblem { CutMode::Keep } else { p.cut.mode };
        let mut was = None;
        if let Some(a) = &old
            && p.mount.is_none()
            && mode != CutMode::Key
        {
            if !emblem && a.has_holes() && !new.has_holes() {
                mode = CutMode::Auto;
            }
            was = place(a, p.cut.mode, p.size.v).filter(|_| emblem || mode == CutMode::Auto || a.has_holes());
        }
        self.show(id, known, &Media::Image(new.clone()), t);
        let l = self.scene().layer(id).unwrap();
        let (start, frame) = (l.start, vec2(self.project.width as f32, self.project.height as f32));
        self.set_cut(id, mode, start);
        // Sur un fond sombre, un logo aux lettres noires ne se verrait pas.
        let light = emblem && dark(self.scene()) && new.bright().is_some();
        if let Some(Kind::Image(p)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            p.light = light;
        }
        let Some(was) = was else { return };
        if mode == CutMode::Auto {
            return self.fit_later(id, was);
        }
        let l = self.scene_mut().layer_mut(id).unwrap();
        let Kind::Image(p) = &l.kind else { return };
        let Some(now) = place(new, mode, p.size.v) else { return };
        let (w, h, ow, oh) = (now[2] - now[0], now[3] - now[1], was[2] - was[0], was[3] - was[1]);
        let k = if !emblem {
            subject(was, now)
        } else if (ow * oh).sqrt() > frame.x.min(frame.y) * 1.2 {
            // En gros plan, un logo tout en longueur ne montrerait que du vide : il garde la même surface, et
            // l'image en montre le même endroit.
            let k = (ow * oh / (w * h)).sqrt();
            let (mx, my) = (frame.x / 2.0, frame.y / 2.0);
            l.pos.map(|p| *p = vec2(mx + (p.x - mx) * w * k / ow, my + (p.y - my) * h * k / oh));
            k
        } else {
            // Il tient dans un carré, un peu dépassé en largeur. Le même se retrouve d'un remplacement à l'autre :
            // après un logo tout en longueur, un logo rond reprend sa taille.
            const WIDER: f32 = 1.15;
            let side = oh.max(ow / WIDER);
            (side / h).min(side * WIDER / w)
        };
        stand(l, was, now, k, !emblem);
    }

    /// À appeler quand une photo entière vient de remplacer un sujet détouré, qui occupait `place`.
    pub fn fit_later(&mut self, layer: u64, place: [f32; 4]) {
        let Some(Kind::Image(i)) = self.scene().layer(layer).map(|l| &l.kind) else { return };
        let (asset, size) = (i.asset, i.size.v);
        self.fits.retain(|f| f.layer != layer);
        self.fits.push(Fit { layer, asset, size, place });
    }

    /// Donne sa place à chaque sujet qui vient d'être reconnu : la hauteur de l'ancien, posé au même endroit.
    pub fn settle(&mut self) {
        if self.fits.is_empty() {
            return;
        }
        let calm = !self.moved();
        let mut done = false;
        for f in std::mem::take(&mut self.fits) {
            let Some(n) = self.project.part_of(f.layer) else { continue };
            let Project { scenes, whole, assets, .. } = &mut self.project;
            let s = if n == WHOLE { whole.as_deref_mut() } else { scenes.get_mut(n) };
            let Some(l) = s.and_then(|s| s.layer_mut(f.layer)) else { continue };
            let Kind::Image(i) = &l.kind else { continue };
            let same = i.asset == f.asset && i.size.v == f.size && i.cut.mode == CutMode::Auto && i.mount.is_none();
            let Some(a) = assets.get(&f.asset).filter(|_| same) else { continue };
            if !a.mask_done() {
                self.fits.push(f);
                continue;
            }
            let Some(now) = place(a, CutMode::Auto, i.size.v) else { continue };
            stand(l, f.place, now, subject(f.place, now), true);
            done = true;
        }
        if done && calm {
            // Cela fait partie du remplacement : pas d'étape d'annulation de plus.
            self.absorb();
        }
    }

    /// Couleurs pleines du projet : celle d'origine, et celle qui se montre pendant qu'on en essaie une autre.
    pub fn colours(&self) -> Vec<(Color, Color)> {
        let t = self.trial.as_ref().filter(|t| t.made == self.project);
        let base = t.map_or(&self.project, |t| &t.base);
        let shown = |c: Color| t.filter(|t| t.from == c).map_or(c, |t| t.to);
        base.palette().into_iter().filter(|c| c.a == 255).map(|c| (c, shown(c))).collect()
    }

    /// Met la couleur `to` partout où était `from`. Tant qu'on hésite dans la palette, chaque essai repart du
    /// projet d'avant : passer par le noir ne mélange pas cette couleur aux noirs du modèle.
    pub fn recolour(&mut self, from: Color, to: Color) {
        let base = match self.trial.take() {
            Some(t) if t.from == from && t.made == self.project => t.base,
            _ => self.project.clone(),
        };
        self.project = base.clone();
        self.project.replace_color(from, to);
        self.trial = Some(Trial { base, from, to, made: self.project.clone() });
    }

    /// Change la couleur du modèle entier.
    pub fn tint(&mut self, to: Color) {
        self.trial = None;
        self.project.tint(to);
    }

    /// Cale les mots sur une voix. `on` : le son du projet à employer, ou à remplacer si `voice` est un autre
    /// enregistrement. Le tout compte pour une étape d'annulation.
    pub fn speak(&mut self, text: &str, taps: &[f64], voice: Option<Arc<Audio>>, on: Option<u64>) -> Result<(), String> {
        self.commit();
        let on = on.filter(|id| self.project.sounds.iter().any(|s| s.id == *id && s.cue.is_none()));
        let id = voice.map(|a| {
            let same = |id: &u64| self.project.sounds.iter().any(|s| s.id == *id && self.plays(s.audio, &a));
            on.filter(same).unwrap_or_else(|| self.add_sound(a, on, 0.0))
        });
        if let Err(e) = self.project.speak(text, taps, id) {
            self.restore();
            return Err(e);
        }
        (self.sel, self.scene) = (None, 0);
        self.tidy();
        self.commit();
        Ok(())
    }

    fn plays(&self, audio: u64, a: &Arc<Audio>) -> bool {
        self.project.audios.get(&audio).is_some_and(|x| Arc::ptr_eq(x, a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Element;
    use motion_core::audio::{RATE, wav};

    fn posters() -> Doc {
        let t = templates::ALL.iter().find(|t| t.name == "Affiches animées").unwrap();
        Doc::new((t.build)(Aspect::Tall), None)
    }

    /// Une photo entière, avec ses nuances : un sujet sombre de 200 × 400 sur un fond clair de 800 × 600.
    fn photo() -> Arc<Asset> {
        let mut img = tiny_skia::Pixmap::new(800, 600).unwrap();
        for (i, p) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let on = (500..700).contains(&(i % 800)) && (100..500).contains(&(i / 800));
            let (x, y) = ((i % 800 / 10) as u8, (i / 800 / 6) as u8);
            p.copy_from_slice(&if on { [10 + y / 2, 12 + y / 3, 20 + y / 2, 255] } else { [240 - x, 235 - y / 2, 240 - x / 2, 255] });
        }
        Arc::new(Asset::plain(img))
    }

    fn image(d: &Doc, id: u64) -> &ImageProps {
        let Kind::Image(i) = &d.scene().layer(id).unwrap().kind else { panic!() };
        i
    }

    fn cut_out(d: &Doc) -> u64 {
        let one = |l: &&Layer| matches!(&l.kind, Kind::Image(i) if d.project.assets[&i.asset].has_holes());
        d.scene().layers.iter().find(one).unwrap().id
    }

    #[test]
    fn a_whole_photo_is_cut_out_like_the_example_it_replaces() {
        let mut d = posters();
        let id = cut_out(&d);
        let look = image(&d, id).look.clone();
        // Déjà détourée, elle reste comme elle est.
        d.import(Media::Image(templates::object(0)), Some(id), None, 0.0);
        assert_eq!((image(&d, id).cut.mode, d.fits.len()), (CutMode::Keep, 0));
        d.import(Media::Image(photo()), Some(id), None, 0.0);
        assert_eq!((image(&d, id).cut.mode, &image(&d, id).look), (CutMode::Auto, &look));
        assert_eq!(d.fits.len(), 1);
        // Une photo entière à la place d'une autre n'est pas découpée.
        let whole = d.import(Media::Image(photo()), None, None, 0.0);
        d.import(Media::Image(photo()), Some(whole), None, 0.0);
        assert_eq!(image(&d, whole).cut.mode, CutMode::Keep);
    }

    #[test]
    fn the_new_subject_stands_where_the_old_one_stood() {
        let mut d = posters();
        let id = cut_out(&d);
        let (l, i) = (d.scene().layer(id).unwrap().clone(), image(&d, id).clone());
        let old = place(&d.project.assets[&i.asset], CutMode::Keep, i.size.v).unwrap();
        let a = photo();
        d.import(Media::Image(a.clone()), Some(id), None, 0.0);
        d.commit();
        d.settle();
        assert_eq!(d.fits.len(), 1, "le sujet n'est pas encore reconnu");
        a.find_mask();
        d.settle();
        assert!(d.fits.is_empty() && !d.moved());
        let now = d.scene().layer(id).unwrap().clone();
        let new = place(&a, CutMode::Auto, image(&d, id).size.v).unwrap();
        let foot = |l: &Layer, p: [f32; 4]| (l.pos.v.x + (p[0] + p[2]) / 2.0, l.pos.v.y + p[3]);
        let (was, is) = (foot(&l, old), foot(&now, new));
        assert!((was.0 - is.0).abs() < 1.0 && (was.1 - is.1).abs() < 1.0, "{was:?} {is:?}");
        assert!((new[3] - new[1]) <= (old[3] - old[1]) + 1.0 && new[2] - new[0] > 50.0);
        // Annuler rend l'exemple d'un coup.
        d.undo();
        assert_eq!((d.scene().layer(id).unwrap().pos.v, image(&d, id).asset), (l.pos.v, i.asset));
    }

    #[test]
    fn trying_colours_one_after_the_other_never_mixes_them() {
        let mut d = posters();
        let green = Color::hex(0x0A7F56);
        let before = d.project.palette();
        let black = *before.iter().find(|c| c.a == 255 && c.r.max(c.g).max(c.b) < 40).unwrap();
        d.recolour(green, black);
        d.tidy();
        d.commit();
        assert!(d.colours().contains(&(green, black)));
        let blue = Color::hex(0x232E65);
        d.recolour(green, blue);
        let now = d.project.palette();
        assert!(now.contains(&blue) && now.contains(&black) && !now.contains(&green));
        assert_eq!(now.len(), before.len());
        // La palette refermée, on repart de ce qu'on voit.
        d.trial = None;
        assert!(d.colours().contains(&(blue, blue)));
    }

    fn voice(len: f64) -> Arc<Audio> {
        Arc::new(Audio::decode("ma voix", wav(&vec![[0; 2]; (RATE as f64 * len) as usize], RATE)).unwrap())
    }

    #[test]
    fn a_voice_is_set_in_one_undo_step_and_replaced_in_place() {
        let mut d = posters();
        let before = d.project.clone();
        d.scene = 4;
        assert!(d.speak("  ", &[], Some(voice(4.0)), None).is_err());
        assert_eq!(d.project, before);
        let a = voice(6.0);
        d.speak("un deux\ntrois", &[1.0, 1.5, 2.5], Some(a.clone()), None).unwrap();
        assert_eq!((d.project.scenes.len(), d.scene, d.sel), (2, 0, None));
        let first = d.project.voice().unwrap().clone();
        d.sound_mut(first.id).unwrap().volume = 0.5.into();
        // Le même enregistrement, une autre phrase : le son reste le même.
        d.speak("un\ndeux\ntrois", &[1.0, 1.5, 2.5], Some(a), Some(first.id)).unwrap();
        d.speak("un\ndeux", &[1.0, 2.0], Some(voice(5.0)), Some(first.id)).unwrap();
        let now = d.project.voice().unwrap();
        assert_eq!((now.id, now.volume.clone(), now.audio == first.audio), (first.id, 0.5.into(), false));
        assert_eq!(d.project.sounds.iter().filter(|s| s.cue.is_none()).count(), 1);
        for _ in 0..4 {
            d.undo();
        }
        assert_eq!(d.project, before);
        // Un bruitage n'est jamais pris pour une voix.
        let cue = d.project.sounds[0].id;
        d.speak("un", &[], Some(voice(3.0)), Some(cue)).unwrap();
        assert_ne!(d.project.voice().unwrap().id, cue);
    }

    #[test]
    fn a_small_sign_is_drawn_when_it_is_dropped() {
        for (k, name) in ShapeKind::ALL.iter().filter(|k| k.0.is_detail()) {
            let mut d = posters();
            d.insert(Element::Shape(*k), None, 0.0);
            let l = d.layer().unwrap();
            assert_eq!((l.name.as_str(), l.enter.unwrap().preset), (*name, Preset::Draw));
            let Kind::Shape(s) = &l.kind else { panic!() };
            assert!(s.size.v.x > 100.0 && s.inner > 0.05 && s.inner < 0.6, "{name} : {:?}", s.inner);
        }
    }

    /// Un logo plat de `w` × `h`, avec un trou rond et un point au milieu : fond transparent, ou plein de la couleur `bg`.
    fn emblem(w: u32, h: u32, bg: Option<u8>) -> Arc<Asset> {
        let mut img = tiny_skia::Pixmap::new(w, h).unwrap();
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        for (i, p) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as f32 % w as f32 - cx, (i as u32 / w) as f32 - cy);
            let on = x.abs() < cx * 0.9 && y.abs() < cy * 0.9 && !(0.1..0.3).contains(&(x.hypot(y) / cx.min(cy)));
            let b = bg.map_or([0; 4], |b| [b, b, b, 255]);
            p.copy_from_slice(&if on { [180, 30, 40, 255] } else { b });
        }
        Arc::new(Asset::plain(img))
    }

    fn relief() -> Doc {
        Doc::new((templates::ALL.iter().find(|t| t.name == "Logo en relief").unwrap().build)(Aspect::Wide), None)
    }

    fn logos(d: &Doc) -> Vec<&Layer> {
        d.project.scenes.iter().flat_map(|s| &s.layers).filter(|l| matches!(l.kind, Kind::Image(_))).collect()
    }

    fn shown<'a>(d: &'a Doc, l: &Layer) -> &'a Arc<Asset> {
        let Kind::Image(i) = &l.kind else { panic!() };
        assert_eq!(i.cut.mode, CutMode::Keep);
        &d.project.assets[&i.asset]
    }

    #[test]
    fn a_logo_is_replaced_everywhere_in_one_step() {
        let mut d = relief();
        let before = d.project.clone();
        let old: Vec<(u64, [f32; 4], Vec2)> = logos(&d)
            .iter()
            .map(|l| {
                let Kind::Image(i) = &l.kind else { panic!() };
                (l.id, place(shown(&d, l), CutMode::Keep, i.size.v).unwrap(), l.pos.v)
            })
            .collect();
        assert_eq!(old.len(), 3);
        for (w, h) in [(1200, 200), (200, 900), (500, 500)] {
            d.scene = 2;
            let id = old[2].0;
            let new = emblem(w, h, None);
            d.import(Media::Image(new.clone()), Some(id), None, 0.5);
            d.tidy();
            assert!(d.commit());
            assert_eq!((d.scene, d.sel), (2, Some(id)));
            for (l, (_, was, _)) in logos(&d).into_iter().zip(&old) {
                assert!(Arc::ptr_eq(shown(&d, l), &new) && l.name.is_empty());
                let Kind::Image(i) = &l.kind else { panic!() };
                assert!(i.relief.is_some() && (i.size.v.x / i.size.v.y - w as f32 / h as f32).abs() < 0.02);
                let now = place(&new, CutMode::Keep, i.size.v).unwrap();
                let (nw, nh, ow, oh) = (now[2] - now[0], now[3] - now[1], was[2] - was[0], was[3] - was[1]);
                if ow < 1000.0 {
                    assert!(nw <= ow * 1.2 && nh <= oh * 1.02, "{w}×{h} déborde : {nw} {nh}");
                    assert!(nw > ow * 0.95 || nh > oh * 0.95, "{w}×{h} est trop petit : {nw} {nh}");
                } else {
                    assert!((nw * nh / (ow * oh) - 1.0).abs() < 0.05, "le gros plan garde sa surface");
                }
            }
            // L'ancien logo ne reste pas dans le fichier.
            let mut kept = d.project.clone();
            kept.drop_unused_assets();
            assert_eq!(kept.assets.len(), 1);
            d.undo();
            assert_eq!(d.project, before);
        }
    }

    #[test]
    fn replaced_twice_then_undone_twice() {
        let mut d = relief();
        let before = d.project.clone();
        let id = d.scene().layers.iter().find(|l| matches!(l.kind, Kind::Image(_))).unwrap().id;
        let size = |d: &Doc| logos(d).iter().map(|l| if let Kind::Image(i) = &l.kind { i.size.v } else { panic!() }).collect::<Vec<_>>();
        d.import(Media::Image(emblem(700, 700, None)), Some(id), None, 0.0);
        d.tidy();
        d.commit();
        let first = (d.project.clone(), size(&d));
        // Un logo tout en longueur, sans aucun trou, puis de nouveau un carré : rien ne rétrécit en route.
        let mut bar = tiny_skia::Pixmap::new(900, 100).unwrap();
        bar.fill(tiny_skia::Color::from_rgba8(20, 60, 120, 255));
        d.import(Media::Image(Arc::new(Asset::plain(bar))), Some(id), None, 0.0);
        d.tidy();
        d.commit();
        assert!(logos(&d).iter().all(|l| shown(&d, l).image.width() == 900));
        d.import(Media::Image(emblem(700, 700, None)), Some(id), None, 0.0);
        d.tidy();
        d.commit();
        for (a, b) in size(&d).iter().zip(&first.1) {
            assert!((a.x / b.x - 1.0).abs() < 0.01 && (a.y / b.y - 1.0).abs() < 0.01, "{a:?} au lieu de {b:?}");
        }
        d.undo();
        d.undo();
        assert_eq!(d.project, first.0);
        d.undo();
        assert_eq!(d.project, before);
    }

    #[test]
    fn a_logo_on_white_loses_its_background_but_not_its_inside() {
        let mut d = relief();
        d.scene = 2;
        let id = logos(&d)[2].id;
        d.import(Media::Image(emblem(600, 400, Some(255))), Some(id), None, 0.0);
        for l in logos(&d) {
            let a = shown(&d, l);
            assert!(a.has_holes() && !a.bytes.is_empty(), "le fond blanc est resté");
            let p = a.image.pixel(340, 200).unwrap();
            assert_eq!((p.red(), p.alpha()), (255, 255), "le milieu blanc est troué");
        }
        // Sur un fond noir, il garde sa plaque.
        let black = emblem(600, 400, Some(0));
        d.import(Media::Image(black.clone()), Some(id), None, 0.0);
        assert!(logos(&d).iter().all(|l| Arc::ptr_eq(shown(&d, l), &black)));
        // Une photo reste une photo entière, sans chercher de personne à découper.
        d.import(Media::Image(photo()), Some(id), None, 0.0);
        assert!(d.fits.is_empty() && logos(&d).iter().all(|l| shown(&d, l).image.width() == 800));
        assert!(d.project.to_json().is_ok());
    }

    #[test]
    fn a_logo_on_white_dropped_on_a_corner_logo_is_cleaned_too() {
        let mut d = Doc::new((templates::ALL.iter().find(|t| t.name == "Inscriptions").unwrap().build)(Aspect::Tall), None);
        let (n, id) = {
            let on = |s: &Scene| s.layers.iter().find(|l| l.name == "Logo Zurcher").map(|l| l.id);
            d.project.scenes.iter().enumerate().find_map(|(n, s)| on(s).map(|id| (n, id))).unwrap()
        };
        d.scene = n;
        d.import(Media::Image(emblem(500, 500, None)), Some(id), None, 0.0);
        // Ce n'est plus le logo de l'université, mais c'est toujours un logo.
        d.import(Media::Image(emblem(500, 300, Some(250))), Some(id), None, 0.0);
        assert!(shown(&d, d.scene().layer(id).unwrap()).has_holes());
    }

    #[test]
    fn the_whole_model_changes_colour_in_one_step() {
        let mut d = Doc::new((templates::ALL.iter().find(|t| t.name == "Journal du campus").unwrap().build)(Aspect::Tall), None);
        let before = d.project.clone();
        // En passant par la palette, puis d'un clic.
        for c in [0x000000, 0x101010, 0xC59A45] {
            d.tint(Color::hex(c));
        }
        assert!(d.commit());
        let gold = d.project.clone();
        d.tint(Color::hex(0xD2222F));
        assert!(d.commit());
        assert!(d.colours().iter().all(|(c, x)| c == x) && d.project.accent() == Some(Color::hex(0xD2222F)));
        d.undo();
        assert_eq!(d.project, gold);
        d.undo();
        assert_eq!(d.project, before);
        // Une couleur changée à la main reste changée.
        d.recolour(Color::hex(0xDCDCDE), Color::hex(0x00FF00));
        d.tint(Color::hex(0xD2222F));
        assert!(d.project.palette().contains(&Color::hex(0x00FF00)));
    }

    #[test]
    fn a_black_logo_turns_white_on_a_dark_scene_only() {
        let mut img = tiny_skia::Pixmap::new(400, 120).unwrap();
        for (i, p) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 400, i / 400);
            let bar = (20..100).contains(&y) && x % 60 > 25;
            p.copy_from_slice(if !bar { &[255; 4] } else if x < 100 { &[200, 20, 40, 255] } else { &[20, 20, 22, 255] });
        }
        let black = Arc::new(Asset::plain(img));
        for (name, wanted) in [("Logo cinéma", true), ("Logo rapide", true), ("Logo dessiné", false), ("Logo en relief", false)] {
            let mut d = Doc::new((templates::ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Wide), None);
            let id = logos(&d)[0].id;
            d.scene = d.project.scenes.iter().position(|s| s.layer(id).is_some()).unwrap();
            d.import(Media::Image(black.clone()), Some(id), None, 0.0);
            assert!(shown(&d, d.scene().layer(id).unwrap()).has_holes(), "le fond blanc est resté");
            assert_eq!(image(&d, id).light, wanted, "{name}");
            // Un logo coloré le remplace : il n'a pas besoin d'être éclairci.
            d.import(Media::Image(emblem(300, 300, None)), Some(id), None, 0.0);
            assert!(!image(&d, id).light, "{name}");
        }
    }
}
