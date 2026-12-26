//! Les réglages qui valent pour tout un modèle : la photo qui prend la place d'un exemple détouré, la couleur
//! changée partout, et la phrase calée sur une voix.

use crate::doc::Doc;
use motion_core::audio::Audio;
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

impl Doc {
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
            let layers = self.project.scenes.iter_mut().flat_map(|s| &mut s.layers);
            let Some(l) = layers.into_iter().find(|l| l.id == f.layer) else { continue };
            let (turn, zoom) = (l.rot.v, l.scale.v);
            let Kind::Image(i) = &mut l.kind else { continue };
            let same = i.asset == f.asset && i.size.v == f.size && i.cut.mode == CutMode::Auto && i.mount.is_none();
            let Some(a) = self.project.assets.get(&f.asset).filter(|_| same) else { continue };
            if !a.mask_done() {
                self.fits.push(f);
                continue;
            }
            let Some(now) = place(a, CutMode::Auto, i.size.v) else { continue };
            let (w, h) = (now[2] - now[0], now[3] - now[1]);
            let (ow, oh) = (f.place[2] - f.place[0], f.place[3] - f.place[1]);
            // Un sujet bien plus large que l'ancien ne doit pas envahir l'image.
            let k = (oh / h).min(ow.max(oh * 0.6) * 1.35 / w);
            i.size.map(|s| *s = vec2(s.x * k, s.y * k));
            // Même milieu, et posé sur le même sol.
            let x = (f.place[0] + f.place[2] - (now[0] + now[2]) * k) / 2.0 * zoom.x;
            let y = (f.place[3] - now[3] * k) * zoom.y;
            let (s, c) = turn.to_radians().sin_cos();
            l.pos.map(|p| *p = vec2(p.x + x * c - y * s, p.y + x * s + y * c));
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
    use crate::doc::{Element, Media};
    use motion_core::audio::{RATE, wav};
    use motion_core::presets::Preset;

    fn posters() -> Doc {
        let t = templates::ALL.iter().find(|t| t.name == "Affiches animées").unwrap();
        Doc::new((t.build)(Aspect::Tall), None)
    }

    /// Une photo entière : un sujet sombre de 200 × 400 sur un fond clair de 800 × 600.
    fn photo() -> Arc<Asset> {
        let mut img = tiny_skia::Pixmap::new(800, 600).unwrap();
        for (i, p) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let on = (500..700).contains(&(i % 800)) && (100..500).contains(&(i / 800));
            p.copy_from_slice(if on { &[20, 20, 30, 255] } else { &[230, 230, 235, 255] });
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
        d.sound_mut(first.id).unwrap().volume = 0.5;
        // Le même enregistrement, une autre phrase : le son reste le même.
        d.speak("un\ndeux\ntrois", &[1.0, 1.5, 2.5], Some(a), Some(first.id)).unwrap();
        d.speak("un\ndeux", &[1.0, 2.0], Some(voice(5.0)), Some(first.id)).unwrap();
        let now = d.project.voice().unwrap();
        assert_eq!((now.id, now.volume, now.audio == first.audio), (first.id, 0.5, false));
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
}
