//! Le son d'une vidéo, pris à part : il vit dans le projet sans la vidéo, comme n'importe quel autre son.
//! Il est rangé en AAC, avec en tête une étiquette qui dit où commence et où finit ce qu'on doit entendre.

use crate::audio::{Audio, Mix, RATE, Sound};
use crate::captions::Source;
use crate::export::aac;
use crate::model::*;
use crate::pace::Paced;
use crate::rhythm::Rhythm;
use crate::video::Video;
use std::path::Path;
use std::sync::Arc;

const BITRATE: u32 = 256_000;

/// Étiquette ID3 : les lecteurs du monde entier la sautent, nous la lisons.
const TAG: [u8; 34] = *b"ID3\x04\0\0\0\0\0\x24PRIV\0\0\0\x1a\0\0motion-design\0";
const HEAD: usize = TAG.len() + 12;

/// Range des échantillons dans un fichier son compact, lisible aussi ailleurs.
pub(crate) fn pack(audio: Audio) -> Result<Vec<u8>, String> {
    let samples = audio.pcm.len() as u64;
    let a = aac::encode(&Mix::solo(Arc::new(audio)), samples, BITRATE)?;
    let mut out = Vec::with_capacity(HEAD + a.packets.iter().map(|p| p.len() + 7).sum::<usize>());
    out.extend(TAG);
    out.extend(a.delay.to_be_bytes());
    out.extend(samples.to_be_bytes());
    for p in &a.packets {
        // En-tête ADTS : AAC-LC, 48 kHz, stéréo.
        let n = p.len() + 7;
        out.extend([0xFF, 0xF1, 0x4C, 0x80 | (n >> 11) as u8, (n >> 3) as u8, (n << 5) as u8 | 0x1F, 0xFC]);
        out.extend(p);
    }
    Ok(out)
}

/// Silence à sauter au début d'un fichier rangé par nous, et nombre d'échantillons à garder ensuite.
pub(crate) fn window(bytes: &[u8]) -> Option<(usize, usize)> {
    let rest = bytes.strip_prefix(&TAG)?;
    let skip = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?);
    let keep = u64::from_be_bytes(rest.get(4..12)?.try_into().ok()?);
    Some((skip as usize, usize::try_from(keep).ok()?))
}

impl Audio {
    /// Le même son, avec son nom, son rythme et un fichier à ranger dans le projet.
    pub(crate) fn kept(&self, name: &str) -> Result<Audio, String> {
        let bytes = pack(self.bare())?;
        let mut a = self.bare();
        (a.name, a.bytes, a.rhythm) = (name.into(), bytes, Rhythm::listen(&self.pcm));
        Ok(a)
    }

    /// Vrai pour le son d'une vidéo : une voix, bien plus souvent qu'une musique.
    pub fn is_filmed(&self) -> bool {
        self.bytes.starts_with(&TAG)
    }

    /// Le son d'un fichier vidéo, sans ses images. Peu importe si elles ne se lisent pas.
    pub fn of_film(path: &Path, name: &str) -> Result<Audio, String> {
        let bad = |e: String| format!("Pas de son à prendre dans cette vidéo ({name}) : {e}.");
        let none = || "elle n'en a pas".to_string();
        match Video::open(path) {
            Ok(v) if !v.has_sound() => Err(bad(none())),
            Ok(v) => v.sound().ok_or_else(|| bad(v.sound_error().map_or_else(none, String::from)))?.kept(name),
            Err(_) => Audio::of_file(path).map_err(bad)?.kept(name),
        }
    }

    /// Ce que ce passage d'une vidéo fait entendre pendant `len` secondes, et l'instant où il y commence. À vitesse
    /// normale, c'est tout le son de la vidéo : on pourra allonger le passage. Sinon, c'est le passage tel qu'on l'entend.
    pub fn of_take(v: &Video, t: &Take, len: f64, name: &str) -> Result<(Audio, f64), String> {
        let none = || v.sound_error().map_or("Cette vidéo n'a pas de son.".into(), |e| format!("Le son de cette vidéo ne se lit pas : {e}."));
        let all = v.sound().ok_or_else(none)?;
        if plain(t) {
            return Ok((all.kept(name)?, t.from + t.skip));
        }
        let pace = t.pace();
        let paced: Option<Arc<Paced>> = if pace.is_plain() { None } else { v.paced(pace) };
        let mix = Mix::take(v, &Take { volume: 1.0.into(), ..t.clone() }, all.clone(), paced, len);
        let mut out = vec![[0.0; 2]; (len.max(0.0) * RATE as f64).round() as usize];
        mix.read(0, &mut out);
        let pcm = crate::audio::to_i16(&out).collect();
        Ok((Audio::made(pcm).kept(name)?, 0.0))
    }
}

fn plain(t: &Take) -> bool {
    t.pace().is_plain() && !t.looped
}

impl Project {
    /// Le son `s` prend la voix du clip `clip`, avec ses améliorations et ses sous-titres.
    pub fn give_voice(&mut self, clip: u64, s: &Sound) {
        if let Some(Kind::Image(i)) = self.layer(clip).map(|l| &l.kind)
            && let Some(c) = self.care.get(&i.asset).copied()
        {
            self.care.entry(s.audio).or_insert(c);
        }
        self.give_words(clip, s);
    }

    /// Le son `s` remplace la voix du clip `clip`, au même endroit : les sous-titres de ce clip passent au son.
    fn give_words(&mut self, clip: u64, s: &Sound) {
        let Some((i, l)) = self.parts().find_map(|(i, x)| Some((i, x.layer(clip)?))) else { return };
        let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &l.kind else { return };
        let (from, to, whole) = (Source::Video(*asset), Source::Sound(s.audio), plain(t));
        let Some(p) = self.passage(i, l) else { return };
        // Une autre copie qu'on entend garde les siens.
        let heard = |l: &&Layer| {
            l.id != clip && l.visible && matches!(&l.kind, Kind::Image(ImageProps { asset: a, video: Some(t), .. }) if a == asset && !t.muted)
        };
        let shared = self.layers().any(|l| heard(&l));
        let Some(track) = &self.captions else { return };
        let mut new = Vec::new();
        if !track.items.iter().any(|c| c.of == Some(to)) {
            let (a, b) = p.span();
            new = track.items.iter().filter(|c| c.of == Some(from) && (whole || c.to > a && c.from < b)).cloned().collect();
            let at = |u: f64| if whole { u } else { s.offset + p.time(u) - s.start };
            for c in &mut new {
                (c.of, c.from, c.to) = (Some(to), at(c.from), at(c.to));
                c.said.iter_mut().flatten().for_each(|v| *v = at(*v));
            }
        }
        if shared {
            new.iter_mut().for_each(|c| c.id = self.new_id());
        }
        let Some(track) = &mut self.captions else { return };
        track.items.retain(|c| shared || c.of != Some(from));
        track.items.extend(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::Track;

    fn clip(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
    }

    /// Une seconde de note, puis une seconde de silence, puis une note plus aiguë.
    fn notes() -> Audio {
        let pcm = (0..RATE as usize * 3).map(|i| {
            let (t, k) = (i as f64 / RATE as f64, i / RATE as usize);
            let f = [440.0, 0.0, 880.0][k];
            [((t * f * std::f64::consts::TAU).sin() * 12_000.0) as i16; 2]
        });
        Audio::made(pcm.collect())
    }

    #[test]
    fn a_kept_sound_comes_back_in_place() {
        let a = notes();
        let k = a.kept("Voix").unwrap();
        assert!(k.bytes.len() < a.pcm.len(), "{} octets", k.bytes.len());
        let b = Audio::decode("Voix", k.bytes).unwrap();
        assert_eq!(b.pcm.len(), a.pcm.len());
        // Ni avance ni retard : les deux se superposent.
        let (mut d, mut n) = (0.0, 0.0);
        for (x, y) in a.pcm.iter().zip(b.pcm.iter()).step_by(7) {
            d += (x[0] as f64 - y[0] as f64).powi(2);
            n += (x[0] as f64).powi(2);
        }
        assert!(d < n * 0.01, "écart {}", (d / n).sqrt());
    }

    #[test]
    fn a_video_gives_only_its_sound() {
        let a = Audio::of_film(&clip("iphone.mov"), "Ma vidéo").unwrap();
        let v = Video::open(&clip("iphone.mov")).unwrap();
        assert_eq!((a.name.as_str(), a.pcm.len()), ("Ma vidéo", v.sound().unwrap().pcm.len()));
        assert!(a.is_filmed());
        // Des images que le logiciel ne lit pas n'empêchent pas de prendre le son.
        assert!(Video::open(&clip("vp9-son.webm")).is_err());
        let a = Audio::of_film(&clip("vp9-son.webm"), "Écran").unwrap();
        assert!((1.1..1.3).contains(&a.duration()) && a.peak(0.55, 0.65) > 0.4 && a.peak(0.1, 0.4) < 0.05, "{a:?}");
        let e = Audio::of_film(&clip("drone.mp4"), "Drone").unwrap_err();
        assert_eq!(e, "Pas de son à prendre dans cette vidéo (Drone) : elle n'en a pas.");
    }

    #[test]
    fn a_passage_keeps_its_speed_and_its_loop() {
        let v = Video::open(&clip("iphone.mov")).unwrap();
        let (a, at) = Audio::of_take(&v, &Take { from: 0.25, ..Take::default() }, 0.5, "x").unwrap();
        assert!((a.duration() - v.duration).abs() < 0.001 && at == 0.25);
        let slow = Take { from: 0.25, speed: 0.5, ..Take::default() };
        let (a, at) = Audio::of_take(&v, &slow, 0.8, "x").unwrap();
        assert!((a.duration() - 0.8).abs() < 0.001 && at == 0.0);
        let (a, _) = Audio::of_take(&v, &Take { looped: true, ..Take::default() }, v.duration * 2.5, "x").unwrap();
        assert!((a.duration() - v.duration * 2.5).abs() < 0.001);
        assert!(a.peak(v.duration * 1.2, v.duration * 1.8) > 0.0);
    }

    #[test]
    fn captions_follow_the_sound() {
        let mut p = Project::empty("essai", 1920, 1080);
        p.scenes.push(Scene::new(1, "Scène", 10.0, Fill::solid(Color::BLACK)));
        p.next_id = 2;
        let v = Video::open(&clip("iphone.mov")).unwrap();
        let (asset, total) = (p.new_id(), v.duration);
        p.videos.insert(asset, Arc::new(v));
        let mut film = |start: f64, t: Take| {
            let id = p.new_id();
            let mut i = ImageProps::new(asset, crate::vec2(100.0, 100.0));
            i.video = Some(t);
            p.scenes[0].layers.push(Layer::new(id, "film", Kind::Image(i), start, start + total));
            id
        };
        let (a, b) = (film(1.0, Take::default()), film(5.0, Take { speed: 2.0, ..Take::default() }));
        let id = p.new_id();
        let mut track = Track::new(1920, 1080);
        let one = crate::captions::Caption {
            id, text: "Bonjour".into(), from: 0.2, to: 0.6, of: Some(Source::Video(asset)), said: vec![[0.2, 0.6]], look: None, strong: None,
        };
        track.items.push(one);
        p.captions = Some(track);
        p.care.insert(asset, crate::Care::default());
        let times = |p: &Project| p.subtitles().iter().map(|s| (s.start * 100.0).round() / 100.0).collect::<Vec<_>>();
        assert_eq!(times(&p), [1.2, 5.1]);
        // Le premier clip donne sa voix et se tait ; le second garde la sienne.
        let detach = |p: &mut Project, id: u64, start: f64, offset: f64, len: f64| {
            let (audio, key) = (p.new_id(), p.new_id());
            let made = Audio::made(vec![[0; 2]; (total * RATE as f64) as usize]);
            let mut s = Sound::new(key, audio, &made, start);
            (s.offset, s.len) = (offset, len);
            p.audios.insert(audio, Arc::new(made));
            p.give_voice(id, &s);
            p.sounds.push(s);
            p.scenes[0].layers.retain(|l| l.id != id);
        };
        detach(&mut p, a, 1.0, 0.0, total);
        assert_eq!(times(&p), [1.2, 5.1]);
        assert_eq!(p.captions.as_ref().unwrap().items.len(), 2);
        // La voix reste améliorée.
        assert!(p.care_of(p.sounds[0].audio).is_some());
        // Le second, deux fois plus vite, donne un son déjà accéléré.
        detach(&mut p, b, 5.0, 0.0, total / 2.0);
        assert_eq!(times(&p), [1.2, 5.1]);
        assert!(p.captions.as_ref().unwrap().items.iter().all(|c| matches!(c.of, Some(Source::Sound(_)))));
    }
}
