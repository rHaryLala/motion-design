//! Caler la vidéo sur une voix : une ligne écrite par scène, et chaque mot apparaît quand il est dit.

use crate::model::*;
use crate::presets::{Motion, Preset};
use crate::scene::content_area;
use crate::text::words;

/// On appuie toujours un peu après avoir entendu.
const HAND: f64 = 0.08;
/// Avance d'une affiche sur son premier mot, et sur le tout premier de la voix.
const LEAD: f64 = 0.2;
const INTRO: f64 = 0.5;
/// Temps laissé à la dernière phrase.
const REST: f64 = 1.5;
/// Pause supposée avant une ligne qu'on n'a pas eu le temps de taper.
const BREATH: f64 = 0.45;
/// Deux mots ne tombent jamais ensemble, même si le doigt a rebondi.
const APART: f64 = 0.04;
/// Largeur visée d'une ligne, en lettres, et nombre de lignes au-dessus de la dernière.
const ROW: usize = 18;
const ROWS: usize = 3;

/// Les lignes utiles d'une phrase, sans espaces en trop.
pub fn lines(text: &str) -> Vec<String> {
    text.lines().map(|l| words(l).join(" ")).filter(|l| !l.is_empty()).collect()
}

/// Met une ligne en page comme sur une affiche : quelques mots par rangée, le dernier seul en dessous.
pub fn rows(line: &str) -> String {
    let all = words(line);
    let Some((last, before)) = all.split_last() else { return String::new() };
    let long = |w: &[&str]| w.iter().map(|w| w.chars().count() + 1).sum::<usize>().saturating_sub(1);
    let wide = ROW.max(long(before).div_ceil(ROWS));
    let mut out: Vec<Vec<&str>> = Vec::new();
    for w in before {
        match out.last_mut() {
            Some(row) if long(row) + 1 + w.chars().count() <= wide => row.push(w),
            _ => out.push(vec![w]),
        }
    }
    out.push(vec![last]);
    out.iter().map(|r| r.join(" ")).collect::<Vec<_>>().join("\n")
}

impl Scene {
    /// Le texte dont les mots sont minutés.
    pub fn phrase(&self) -> Option<&Layer> {
        self.layers.iter().find(|l| l.speech().is_some())
    }

    fn phrase_mut(&mut self) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.speech().is_some())
    }
}

impl Project {
    /// La phrase de la vidéo : une ligne par scène qui en a une.
    pub fn script(&self) -> String {
        let of = |s: &Scene| s.phrase().and_then(Layer::text).map(|t| words(&t.text).join(" "));
        self.scenes.iter().filter_map(of).collect::<Vec<_>>().join("\n")
    }

    /// Nombre de scènes qui recevront la phrase : celles qui en ont une, sinon toutes.
    pub fn spoken_scenes(&self) -> usize {
        match self.scenes.iter().filter(|s| s.phrase().is_some()).count() {
            0 => self.scenes.len(),
            n => n,
        }
    }

    /// Cale la vidéo sur une voix. `text` : une ligne par scène. `taps` : l'instant de chaque mot, compté
    /// depuis le début de l'enregistrement `sound`. Des scènes sont copiées ou retirées s'il le faut.
    pub fn speak(&mut self, text: &str, taps: &[f64], sound: Option<u64>) -> Result<(), String> {
        let lines = lines(text);
        if lines.is_empty() {
            return Err("Écris d'abord ta phrase, une ligne par scène.".into());
        }
        let moments = moments(&lines, taps);
        self.fit_scenes(lines.len());
        let h = self.height as f32;
        for (line, s) in lines.iter().zip(self.scenes.iter_mut().filter(|s| s.phrase().is_some())) {
            let l = s.phrase_mut().unwrap();
            // Une ligne inchangée garde ses rangées.
            if l.text().is_some_and(|t| words(&t.text) != words(line)) {
                write(l, &rows(line), h);
            }
        }
        // Silence du début : une demi-seconde suffit.
        let from = (moments[0][0] - INTRO).max(0.0);
        let start = self.place_words(&moments, from);
        if let Some(s) = sound.and_then(|id| self.sounds.iter_mut().find(|s| s.id == id)) {
            let total = self.audios.get(&s.audio).map_or(s.offset + s.len, |a| a.duration());
            (s.start, s.offset, s.cue, s.looped) = (start, from.min(total - 0.1).max(0.0), None, false);
            s.len = (total - s.offset).max(0.1);
            s.fade_out = 0.0;
        }
        self.place_cues();
        Ok(())
    }

    /// Autant de scènes à phrase que de lignes. La dernière reste la dernière : les copies et les retraits
    /// se font juste avant elle.
    fn fit_scenes(&mut self, n: usize) {
        if self.scenes.iter().all(|s| s.phrase().is_none()) {
            for i in 0..self.scenes.len() {
                let id = self.new_id();
                let l = blank(self, i, id);
                self.scenes[i].layers.push(l);
            }
        }
        let with = |p: &Project| -> Vec<usize> { (0..p.scenes.len()).filter(|i| p.scenes[*i].phrase().is_some()).collect() };
        let at = with(self);
        for i in at.iter().rev().skip(1).take(at.len().saturating_sub(n)) {
            self.scenes.remove(*i);
        }
        let at = with(self);
        let models = &at[..at.len().saturating_sub(1).max(1)];
        for k in 0..n.saturating_sub(at.len()) {
            let s = self.clone_scene(models[k % models.len()]);
            let last = with(self).pop().unwrap() + (at.len() == 1) as usize;
            self.scenes.insert(last, s);
        }
    }

    /// Règle les durées et les mots. `from` : instant de la voix où la première phrase se montre. Renvoie
    /// l'instant de la vidéo où cela tombe.
    fn place_words(&mut self, moments: &[Vec<f64>], from: f64) -> f64 {
        let at: Vec<usize> = (0..self.scenes.len()).filter(|i| self.scenes[*i].phrase().is_some()).collect();
        let mut start = from;
        for (k, (i, said)) in at.iter().zip(moments).enumerate() {
            let last = *said.last().unwrap();
            let followed = i + 1 < self.scenes.len();
            let old = self.scenes[*i].transition.clone();
            let (dur, pass, next) = match moments.get(k + 1) {
                Some(after) => {
                    // La suivante arrive juste avant son premier mot, sans avaler le dernier de celle-ci.
                    let gap = (after[0] - last).max(0.0);
                    let mut next = after[0] - LEAD.min(gap * 0.25);
                    // Une scène sans phrase, entre les deux, prend le silence disponible.
                    let between = i + 1..at[k + 1];
                    let mut wait: f64 = between.clone().map(|j| self.scenes[j].duration).sum();
                    if wait > 0.0 {
                        let room = (next - last - 0.5).max(MIN_SCENE * between.len() as f64);
                        let z = (room / wait).min(1.0);
                        for j in between {
                            let d = self.scenes[j].duration * z;
                            stretch(&mut self.scenes[j], d);
                        }
                        wait *= z;
                    }
                    next = next.max(start + MIN_SCENE + wait);
                    let end = next - wait;
                    (end - start, ((end - last) * 0.6).clamp(0.1, 10.0), next)
                }
                None => {
                    let pass = if followed && old.kind != TransitionKind::Cut { old.dur as f64 } else { 0.0 };
                    (last - start + REST + pass, 10.0, 0.0)
                }
            };
            let s = &mut self.scenes[*i];
            s.transition.dur = old.dur.min(pass as f32);
            hurry(s, dur);
            stretch(s, dur);
            let l = s.phrase_mut().unwrap();
            (l.start, l.end) = (0.0, dur.max(MIN_SCENE));
            if let Kind::Text(t) = &mut l.kind {
                t.spoken = said.iter().map(|t| (t - start).max(0.0) as f32).collect();
            }
            start = next;
        }
        self.scene_start(at[0])
    }
}

/// Instant de chaque mot, ligne par ligne. Les appuis en trop sont ignorés, ceux qui manquent sont devinés.
fn moments(lines: &[String], taps: &[f64]) -> Vec<Vec<f64>> {
    let mut taps = taps.iter().filter(|t| t.is_finite()).copied();
    let mut last: Option<f64> = None;
    let mut out = Vec::new();
    for line in lines {
        let mut row = Vec::new();
        for i in 0..words(line).len() {
            let pause = if i == 0 { BREATH } else { SPOKEN_GAP as f64 };
            let t = taps.next().map(|t| (t - HAND).max(0.0)).unwrap_or_else(|| last.map_or(INTRO, |l| l + pause));
            let t = last.map_or(t, |l| t.max(l + APART));
            last = Some(t);
            row.push(t);
        }
        out.push(row);
    }
    out
}

/// Change le texte sans déplacer le bord par lequel il est posé : le haut s'il est en haut d'une image de
/// hauteur `h`, le bas s'il est en bas, son milieu sinon.
fn write(l: &mut Layer, text: &str, h: f32) {
    let before = content_area(l, 0.0);
    if let Kind::Text(t) = &mut l.kind {
        // Un calque nommé d'après son texte continue de l'être.
        if l.name == t.text.replace('\n', " ") {
            l.name = text.replace('\n', " ");
        }
        t.text = text.into();
    }
    let after = content_area(l, 0.0);
    let dy = l.scale.v.y
        * match l.pos.v.y / h {
            y if y < 0.42 => before.y0 - after.y0,
            y if y > 0.6 => before.y1 - after.y1,
            _ => 0.0,
        };
    l.pos.v.y += dy;
    for k in &mut l.pos.keys {
        k.v.y += dy;
    }
}

/// Donne sa durée à une scène. Ce qui bougeait jusqu'à la fin continue de le faire.
fn stretch(s: &mut Scene, d: f64) {
    let old = s.duration;
    s.set_duration(d);
    let new = s.duration;
    for l in &mut s.layers {
        if (l.end - new).abs() > 1e-3 {
            continue;
        }
        for prop in l.animated_props() {
            if l.key_times(prop).last().is_some_and(|t| (t + l.start - old).abs() < 1e-3) {
                l.move_key(prop, old - l.start, new - l.start);
            }
        }
    }
}

/// Dans une scène écourtée, les petits signes se dessinent plus vite, pour être vus.
fn hurry(s: &mut Scene, d: f64) {
    let tail = if s.transition.kind == TransitionKind::Cut { 0.0 } else { s.transition.dur };
    let room = (d as f32 - tail).max(0.15);
    let spoken = |l: &Layer| l.speech().is_some();
    let long = s.layers.iter().filter(|l| !spoken(l)).filter_map(|l| Some(l.start as f32 + l.entrance()?.1)).fold(0.0, f32::max);
    if long <= room || d >= s.duration {
        return;
    }
    let z = (room / long).max(0.2);
    for l in s.layers.iter_mut().filter(|l| !spoken(l)) {
        if let Some(m) = &mut l.enter {
            (m.delay, m.dur) = (m.delay * z, m.dur * z);
        }
    }
}

/// Une phrase simple, pour une scène qui n'en a pas : claire et bien lisible, en haut de l'image.
fn blank(p: &Project, i: usize, id: u64) -> Layer {
    let (w, h) = (p.width as f32, p.height as f32);
    let s = &p.scenes[i];
    let size = w.min(h) * 0.085;
    let mut t = TextProps::new("…", "Inter Tight", 300, size);
    (t.fit, t.line_height, t.spoken) = (w * 0.86, 1.08, vec![0.0]);
    t.punch = Some(Punch { scale: 1.55, weight: 700 });
    let mut l = Layer::new(id, "Phrase", Kind::Text(t), 0.0, s.duration);
    l.pos = vec2(w / 2.0, h * 0.2).into();
    let c = s.background.c1.v;
    let light = 0.3 * c.r as f32 + 0.59 * c.g as f32 + 0.11 * c.b as f32;
    let photo = s.layers.iter().any(|l| l.visible && matches!(&l.kind, Kind::Image(i) if i.size.v.x * i.size.v.y > w * h * 0.6));
    if light > 140.0 && !photo {
        l.fill = Fill::solid(Color::hex(0x141414));
    } else {
        l.fill = Fill::solid(Color::WHITE);
        l.shadow = Some(Shadow { color: Color::BLACK.alpha(150), offset: vec2(0.0, 3.0), blur: 24.0 });
    }
    l.enter = Some(Motion::new(Preset::Blur, 0.32));
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, RATE, Sound, wav};
    use crate::templates;
    use std::sync::Arc;

    fn posters() -> Project {
        let t = templates::ALL.iter().find(|t| t.name == "Affiches animées").unwrap();
        (t.build)(Aspect::Tall)
    }

    /// Six affiches et un enregistrement de `len` secondes, posé n'importe où.
    fn recorded(len: f64) -> (Project, u64) {
        let mut p = posters();
        let a = Arc::new(Audio::decode("voix", wav(&vec![[0; 2]; (RATE as f64 * len) as usize], RATE)).unwrap());
        let (id, key) = (p.new_id(), p.new_id());
        let mut s = Sound::new(id, key, &a, 0.0);
        s.start = 3.0;
        p.audios.insert(key, a);
        p.sounds.push(s);
        (p, id)
    }

    /// Instant, dans la vidéo, de chaque mot de chaque scène.
    fn heard(p: &Project) -> Vec<Vec<f64>> {
        let of = |(i, s): (usize, &Scene)| {
            let l = s.phrase()?;
            let t = l.text().unwrap();
            Some((0..words(&t.text).len()).map(|k| p.scene_start(i) + l.start + t.said(k) as f64).collect())
        };
        p.scenes.iter().enumerate().filter_map(of).collect()
    }

    #[test]
    fn a_line_is_laid_out_like_a_poster() {
        assert_eq!(rows("ce n'est jamais une question de chance"), "ce n'est jamais\nune question de\nchance");
        assert_eq!(rows("  réussir  "), "réussir");
        assert_eq!(rows("jamais seul !"), "jamais\nseul !");
        assert_eq!(rows(""), "");
        let long = "un jour tu regarderas derrière toi et tu verras tout le chemin que tu as parcouru sans jamais abandonner";
        let laid = rows(long);
        assert!(laid.lines().count() <= ROWS + 2, "{laid}");
        assert_eq!(words(&laid), words(long));
        assert_eq!(lines(" un  mot \n\n \t\ndeux\n"), ["un mot", "deux"]);
    }

    #[test]
    fn every_word_shows_when_the_voice_says_it() {
        let (mut p, id) = recorded(20.0);
        let text = "un deux trois\nquatre cinq\nsix sept huit";
        // 2 s de silence, puis des mots à un rythme irrégulier.
        let taps = [2.0, 2.3, 2.9, 3.6, 3.8, 5.2, 5.5, 6.4];
        p.speak(text, &taps, Some(id)).unwrap();
        assert_eq!((p.scenes.len(), p.script().as_str()), (3, text));
        let s = p.sounds.iter().find(|s| s.id == id).unwrap();
        // Ce qu'on entend à l'instant t est à t - start + offset dans l'enregistrement.
        let all: Vec<f64> = heard(&p).concat();
        for (t, tap) in all.iter().zip(taps) {
            assert!((t - s.start + s.offset - (tap - HAND)).abs() < 1e-3, "{t} {tap} {s:?}");
        }
        // Le silence du début est sauté, et la fin laisse le temps de lire.
        assert!((s.offset - 1.42).abs() < 1e-6 && s.start == 0.0 && s.cue.is_none());
        assert!((p.duration() - all[7] - REST).abs() < 1e-3);
        assert!((s.offset + s.len - 20.0).abs() < 1e-3);
    }

    #[test]
    fn scenes_are_added_or_removed_before_the_last_one() {
        let mut p = posters();
        let (first, end) = (p.scenes[0].id, p.scenes[5].id);
        p.speak("a\nb\nc\nd\ne\nf\ng\nh", &[], None).unwrap();
        assert_eq!((p.scenes.len(), p.script().as_str()), (8, "a\nb\nc\nd\ne\nf\ng\nh"));
        assert_eq!((p.scenes[0].id, p.scenes[7].id), (first, end));
        assert_eq!((p.scenes[5].name.as_str(), p.scenes[6].name.as_str()), ("Le rond", "Le mot géant"));
        let mut ids: Vec<u64> = p.scenes.iter().flat_map(|s| s.layers.iter().map(|l| l.id).chain([s.id])).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        p.speak("a\nb\nc", &[], None).unwrap();
        assert_eq!((p.scenes.len(), p.scenes[0].id, p.scenes[2].id), (3, first, end));
        p.speak("fin", &[], None).unwrap();
        assert_eq!((p.scenes.len(), p.script().as_str()), (1, "fin"));
        p.speak("un\ndeux", &[], None).unwrap();
        assert_eq!(p.script(), "un\ndeux");
        assert!(p.speak(" \n ", &[], None).is_err());
    }

    #[test]
    fn missing_double_or_extra_taps_are_no_drama() {
        for taps in [&[][..], &[1.0], &[1.0, 1.0, 1.0, 1.0], &[3.0, 2.0, 1.0], &[0.0, 0.01], &[f64::NAN, 1.0]] {
            let mut p = posters();
            p.speak("un deux trois\nquatre cinq", taps, None).unwrap();
            let all = heard(&p).concat();
            assert_eq!(all.len(), 5);
            assert!(all.windows(2).all(|w| w[1] > w[0]), "{taps:?} {all:?}");
        }
        let mut p = posters();
        p.speak("un deux", &(0..50).map(|i| i as f64).collect::<Vec<_>>(), None).unwrap();
        assert!(p.duration() < 4.0);
    }

    #[test]
    fn a_very_fast_voice_keeps_every_word_and_every_scene() {
        let mut p = posters();
        let text = "un deux\ntrois\nquatre\ncinq six\nsept huit neuf\ndix";
        p.speak(text, &(0..10).map(|i| 1.0 + 0.12 * i as f64).collect::<Vec<_>>(), None).unwrap();
        for (i, s) in p.scenes.iter().enumerate() {
            assert!(s.duration >= MIN_SCENE - 1e-9);
            assert!((s.transition.dur as f64) < s.duration + 1e-6 || i == 5, "{} : {} dans {}", s.name, s.transition.dur, s.duration);
        }
        let all = heard(&p).concat();
        assert!(all.windows(2).all(|w| w[1] >= w[0]), "{all:?}");
        // Le dernier mot d'une affiche se voit avant qu'elle ne parte.
        for (i, s) in p.scenes.iter().enumerate().take(5) {
            let last = *heard(&p)[i].last().unwrap();
            let leaves = p.scene_start(i) + s.duration - s.transition.dur as f64;
            assert!(last <= leaves + 0.03, "{} : {last} {leaves}", s.name);
        }
        assert!((p.duration() - all[9] - REST).abs() < 1e-3);
    }

    #[test]
    fn other_scenes_keep_their_place_around_the_phrase() {
        let (mut p, id) = recorded(30.0);
        // Un titre avant, une photo au milieu, une fin après.
        for (at, d) in [(6, 2.0), (3, 1.0), (0, 1.5)] {
            let n = p.new_id();
            p.scenes.insert(at, Scene::new(n, "Autre", d, Fill::solid(Color::BLACK)));
        }
        let taps: Vec<f64> = (0..18).map(|i| 2.0 + i as f64 * 0.7).collect();
        let text = p.script();
        p.speak(&text, &taps, Some(id)).unwrap();
        assert_eq!(p.scenes.len(), 9);
        assert_eq!((p.scenes[0].duration, p.scenes[8].duration), (1.5, 2.0));
        assert!((MIN_SCENE..=1.0).contains(&p.scenes[4].duration), "{}", p.scenes[4].duration);
        let s = p.sounds.iter().find(|s| s.id == id).unwrap();
        assert_eq!(s.start, 1.5);
        for (t, tap) in heard(&p).concat().iter().zip(&taps) {
            assert!((t - s.start + s.offset - (tap - HAND)).abs() < 1e-3, "{t} {tap}");
        }
    }

    #[test]
    fn an_unchanged_line_keeps_its_rows_and_a_new_one_keeps_its_place() {
        let mut p = posters();
        let text = |p: &Project, i: usize| p.scenes[i].phrase().unwrap().text().unwrap().text.clone();
        let (old, top) = (text(&p, 0), |p: &Project| {
            let l = p.scenes[1].phrase().unwrap();
            l.pos.v.y + content_area(l, 0.0).y0
        });
        let before = top(&p);
        let script = p.script().replace("ce n'est jamais une question de chance", "vouloir");
        p.speak(&script, &[], None).unwrap();
        assert_eq!((text(&p, 0), text(&p, 1).as_str()), (old, "vouloir"));
        assert!((top(&p) - before).abs() < 0.1, "{} au lieu de {before}", top(&p));
    }

    #[test]
    fn a_project_without_a_phrase_receives_one() {
        let mut p = Project::blank(Aspect::Wide);
        assert_eq!((p.script(), p.spoken_scenes()), (String::new(), 1));
        p.speak("bonjour à tous\net bienvenue", &[], None).unwrap();
        assert_eq!((p.scenes.len(), p.script().as_str()), (2, "bonjour à tous\net bienvenue"));
        let l = p.scenes[0].phrase().unwrap();
        assert_eq!(l.text().unwrap().text, "bonjour à\ntous");
    }

    #[test]
    fn details_still_have_time_to_draw_and_slow_moves_reach_the_end() {
        let mut p = posters();
        let text = p.script();
        p.speak(&text, &(0..18).map(|i| 1.0 + 0.16 * i as f64).collect::<Vec<_>>(), None).unwrap();
        for s in &p.scenes {
            for l in s.layers.iter().filter(|l| l.speech().is_none()) {
                if let Some((_, b)) = l.entrance() {
                    assert!((b as f64) < s.duration, "{} / {} : {b} sur {}", s.name, l.name, s.duration);
                }
                if let Some(t) = l.key_times(Prop::Scale).last() {
                    assert!((t - s.duration).abs() < 1e-3, "{} / {}", s.name, l.name);
                }
            }
        }
    }
}
