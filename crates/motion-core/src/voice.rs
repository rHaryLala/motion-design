//! Caler la vidéo sur une voix : une ligne écrite par scène, et chaque mot apparaît quand il est dit.

use crate::audio::Sound;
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
    let long: Vec<f32> = before.iter().map(|w| w.chars().count() as f32).collect();
    let whole = (long.iter().sum::<f32>() + long.len() as f32 - 1.0).max(0.0);
    let mut out = Vec::new();
    let mut rest = before;
    for n in spread(&long, 1.0, (ROW as f32).max((whole / ROWS as f32).ceil())) {
        let (row, after) = rest.split_at(n);
        out.push(row.join(" "));
        rest = after;
    }
    out.push(last.to_string());
    out.join("\n")
}

/// Range des mots de largeurs `sizes`, espacés de `gap`, sur le moins de rangées possible, larges de `most` au
/// plus et aussi égales que possible. Renvoie le nombre de mots de chaque rangée.
pub fn spread(sizes: &[f32], gap: f32, most: f32) -> Vec<usize> {
    // Pour les `i` premiers mots : rangées, inégalité, et début de la dernière rangée.
    let mut best = vec![(0usize, 0f32, 0usize)];
    for i in 1..=sizes.len() {
        let (mut wide, mut top) = (-gap, (usize::MAX, f32::MAX, 0));
        for j in (0..i).rev() {
            wide += gap + sizes[j];
            if wide > most && j + 1 < i {
                break;
            }
            let (n, cost, _) = best[j];
            let now = (n + 1, cost + wide * wide, j);
            if (now.0, now.1) < (top.0, top.1) {
                top = now;
            }
        }
        best.push(top);
    }
    let (mut out, mut i) = (Vec::new(), sizes.len());
    while i > 0 {
        out.push(i - best[i].2);
        i = best[i].2;
    }
    out.reverse();
    out
}

/// Coupe un texte en lignes courtes : à la ponctuation d'abord, puis tous les sept mots au plus.
pub fn cut(text: &str) -> String {
    const MOST: usize = 7;
    let mut out: Vec<String> = Vec::new();
    for line in lines(text) {
        let mut part: Vec<&str> = Vec::new();
        let mut parts = Vec::new();
        for w in words(&line) {
            part.push(w);
            let least = if w.ends_with(['.', '!', '?', '…', ';', ':']) { 1 } else if w.ends_with(',') { 3 } else { usize::MAX };
            if part.len() >= least {
                parts.push(std::mem::take(&mut part));
            }
        }
        parts.push(part);
        for part in parts.iter().filter(|p| !p.is_empty()) {
            let mut rest = &part[..];
            for left in (1..=part.len().div_ceil(MOST)).rev() {
                let mut n = rest.len().div_ceil(left);
                // « le », « de » ou « à » va avec le mot d'après.
                while left > 1 && n > 3 && rest[n - 1].chars().count() < 3 {
                    n -= 1;
                }
                out.push(rest[..n].join(" "));
                rest = &rest[n..];
            }
        }
    }
    out.join("\n")
}

impl Scene {
    /// Le texte dont les mots sont minutés.
    pub fn phrase(&self) -> Option<&Layer> {
        self.layers.iter().find(|l| l.speech().is_some())
    }

    fn phrase_mut(&mut self) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.speech().is_some())
    }

    /// Le mot géant d'une affiche répète la fin de sa phrase : quand elle passe de `old` à `new`, il la suit.
    /// `w` : largeur de l'image, où il doit tenir.
    pub fn follow(&mut self, old: &str, new: &str, w: f32) {
        let (Some(old), Some(new)) = (ending(old), ending(new)) else { return };
        if old == new {
            return;
        }
        for l in self.layers.iter_mut().filter(|l| l.speech().is_none()) {
            let Some(t) = l.text().filter(|t| t.text.trim().to_lowercase() == old.to_lowercase()) else { continue };
            // « CHANCE » reste en capitales, « chance » reste en minuscules.
            let capitals = t.text.chars().any(char::is_alphabetic) && t.text == t.text.to_uppercase();
            let text = if capitals { new.to_uppercase() } else { new.into() };
            retitle(l, &text, w);
        }
    }
}

impl Project {
    /// La phrase de la vidéo : une ligne par scène qui en a une.
    pub fn script(&self) -> String {
        let of = |s: &Scene| s.phrase().and_then(Layer::text).map(|t| words(&t.text).join(" "));
        self.by_shot().scenes.iter().filter_map(of).collect::<Vec<_>>().join("\n")
    }

    /// La voix sur laquelle la vidéo est calée.
    pub fn voice(&self) -> Option<&Sound> {
        self.sounds.iter().find(|s| s.voice)
    }

    /// Nombre de scènes qui recevront la phrase : celles qui en ont une, sinon toutes.
    pub fn spoken_scenes(&self) -> usize {
        let p = self.by_shot();
        match p.scenes.iter().filter(|s| s.phrase().is_some()).count() {
            0 => p.scenes.len(),
            n => n,
        }
    }

    /// Le film plan par plan : un film sans scènes est débité à ses coupes.
    fn by_shot(&self) -> std::borrow::Cow<'_, Project> {
        if self.is_single() { std::borrow::Cow::Owned(self.rolled(true).film) } else { std::borrow::Cow::Borrowed(self) }
    }

    /// Cale la vidéo sur une voix. `text` : une ligne par scène. `taps` : l'instant de chaque mot, compté
    /// depuis le début de l'enregistrement `sound`. Des scènes sont copiées ou retirées s'il le faut.
    pub fn speak(&mut self, text: &str, taps: &[f64], sound: Option<u64>) -> Result<(), String> {
        if !self.is_single() {
            return self.speak_shots(text, taps, sound);
        }
        let mut r = self.rolled(true);
        r.film.speak_shots(text, taps, sound)?;
        *self = r.flat();
        Ok(())
    }

    fn speak_shots(&mut self, text: &str, taps: &[f64], sound: Option<u64>) -> Result<(), String> {
        let lines = lines(text);
        if lines.is_empty() {
            return Err("Écris d'abord ta phrase, une ligne par scène.".into());
        }
        let moments = moments(&lines, taps);
        self.fit_scenes(lines.len());
        let (w, h) = (self.width as f32, self.height as f32);
        for (line, s) in lines.iter().zip(self.scenes.iter_mut().filter(|s| s.phrase().is_some())) {
            let l = s.phrase_mut().unwrap();
            // Une ligne inchangée garde ses rangées.
            let Some(old) = l.text().map(|t| t.text.clone()).filter(|t| words(t) != words(line)) else { continue };
            write(l, &rows(line), h);
            s.follow(&old, line, w);
        }
        // Silence du début : une demi-seconde suffit, et l'image arrive toujours un peu avant le premier mot.
        let first = moments[0][0];
        let from = (first - INTRO).max((first - LEAD).min(0.0));
        let start = self.place_words(&moments, from);
        self.sounds.iter_mut().for_each(|s| s.voice = Some(s.id) == sound);
        if let Some(s) = self.sounds.iter_mut().find(|s| s.voice) {
            let total = self.audios.get(&s.audio).map_or(s.offset + s.len, |a| a.duration());
            (s.start, s.offset, s.cue, s.looped) = (start - from.min(0.0), from.min(total - 0.1).max(0.0), None, false);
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
            // Même si le doigt a rebondi, deux mots ne tombent pas ensemble.
            let t = last.map_or(t, |l| t.max(l + SPOKEN_APART as f64));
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

/// Le dernier mot d'une phrase, sans sa ponctuation.
fn ending(text: &str) -> Option<&str> {
    let bare = |w: &&str| !w.is_empty();
    words(text).into_iter().rev().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).find(bare)
}

/// Change le mot d'un grand titre. Trop long pour l'image de largeur `w`, il rétrécit ; il retrouve sa taille
/// avec un mot plus court. Un mot qui débordait exprès garde son débord.
fn retitle(l: &mut Layer, text: &str, w: f32) {
    let (area, x, k) = (content_area(l, 0.0), l.pos.v.x, l.scale.v.x.max(0.01));
    let Kind::Text(t) = &mut l.kind else { return };
    if l.name == t.text {
        l.name = text.into();
    }
    if t.fit <= 0.0 {
        // De combien le mot actuel pourrait grandir avant de toucher un bord, à une petite marge près.
        let room = ((x - w * 0.02) / -area.x0.min(-1.0)).min((w * 0.98 - x) / area.x1.max(1.0)) / k;
        t.fit = area.w() * room.max(1.0);
    }
    t.text = text.into();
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
    l.track = s.layers.iter().filter_map(|l| l.track).max().map(|t| t.saturating_add(1));
    let ground = s.layers.iter().rev().find(|l| matches!(l.kind, Kind::Ground)).map_or(&s.background, |l| &l.fill);
    let c = ground.c1.v;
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
    use crate::audio::{Audio, RATE, wav};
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
        assert_eq!(rows("c'est une question de travail"), "c'est une\nquestion de\ntravail");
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
    fn rows_are_few_then_even() {
        assert_eq!(spread(&[10.0; 6], 2.0, 200.0), [6]);
        assert_eq!(spread(&[10.0; 6], 2.0, 60.0), [3, 3]);
        assert_eq!(spread(&[10.0, 90.0, 10.0], 2.0, 50.0), [1, 1, 1]);
        assert_eq!(spread(&[], 2.0, 50.0), Vec::<usize>::new());
    }

    #[test]
    fn a_paragraph_is_cut_where_one_breathes() {
        let text = "Ce n'est jamais une question de chance. Tu travailles, tu tombes, tu te relèves et tu avances vers le jour où tout devient possible !";
        let cut = cut(text);
        assert_eq!(cut.lines().next().unwrap(), "Ce n'est jamais une question de chance.");
        assert_eq!(words(&cut), words(text));
        for l in cut.lines() {
            assert!(words(l).len() <= 8, "{l}");
            assert!(words(l).last().unwrap().chars().count() > 2, "{l}");
        }
        assert_eq!(super::cut("un deux\n\ntrois"), "un deux\ntrois");
        assert_eq!(super::cut("  "), "");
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
        assert_eq!(p.voice().map(|s| s.id), Some(id));
    }

    #[test]
    fn a_voice_that_starts_at_once_waits_for_the_picture() {
        let (mut p, id) = recorded(5.0);
        let taps = [0.1, 0.6, 1.0];
        p.speak("un deux\ntrois", &taps, Some(id)).unwrap();
        let s = p.voice().unwrap();
        assert!(s.offset == 0.0 && s.start > 0.1 && s.start <= LEAD, "{s:?}");
        let all = heard(&p).concat();
        assert!((all[0] - LEAD).abs() < 1e-3);
        for (t, tap) in all.iter().zip(taps) {
            assert!((t - s.start - (tap - HAND)).abs() < 1e-3, "{t} {tap}");
        }
        // Sans enregistrement, le premier appui est à zéro.
        p.speak("un deux\ntrois", &[0.0, 0.5, 0.9], None).unwrap();
        assert!((heard(&p).concat()[0] - LEAD).abs() < 1e-3 && p.voice().is_none());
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
    fn the_giant_word_follows_the_end_of_the_phrase() {
        let giants = |s: &Scene| -> Vec<String> {
            let big = s.layers.iter().filter(|l| l.speech().is_none()).filter_map(Layer::text);
            big.filter(|t| t.size > 200.0).map(|t| t.text.clone()).collect()
        };
        for (a, _) in Aspect::ALL {
            let t = templates::ALL.iter().find(|t| t.name == "Affiches animées").unwrap();
            let mut p = (t.build)(a);
            let before = p.clone();
            p.speak("un\nla plus belle des persévérances !\ntrois\nquatre\ncinq\nquelle fierté", &[], None).unwrap();
            assert_eq!(giants(&p.scenes[1]), ["PERSÉVÉRANCES"]);
            assert_eq!(giants(&p.scenes[5]), ["fierté"; 3]);
            // Un mot plus long rétrécit : il tient dans l'image, ou garde la largeur du mot qui en débordait exprès.
            let wide = |s: &Scene| -> f32 {
                let big = |l: &&Layer| l.speech().is_none() && l.text().is_some_and(|t| t.size > 200.0);
                s.layers.iter().filter(big).map(|l| (content_area(l, 0.0).x1 - content_area(l, 0.0).x0) * l.scale.v.x).fold(0.0, f32::max)
            };
            let (now, was) = (wide(&p.scenes[1]), wide(&before.scenes[1]));
            assert!(now <= was.max(p.width as f32 * 0.96) + 0.5 && now > was * 0.9, "{a:?} {now} {was}");
            p.speak(&before.script(), &[], None).unwrap();
            for (i, s) in p.scenes.iter().enumerate() {
                let same = |s: &Scene| s.layers.iter().filter(|l| l.speech().is_none()).map(|l| (l.text().map(|t| t.text.clone()), content_area(l, 0.0))).collect::<Vec<_>>();
                assert_eq!(same(s), same(&before.scenes[i]), "{a:?} {i}");
            }
        }
    }

    #[test]
    fn a_film_without_scenes_is_spoken_the_same_way() {
        for text in ["un deux\ntrois quatre cinq\nsix", "a\nb\nc\nd\ne\nf\ng\nh"] {
            let mut p = posters();
            let mut q = p.clone().unrolled();
            assert_eq!(p.script(), q.script());
            p.speak(text, &[], None).unwrap();
            q.speak(text, &[], None).unwrap();
            assert_eq!((q.script().as_str(), q.is_unrolled()), (text, true));
            let r = p.unrolled();
            assert!((r.duration() - q.duration()).abs() < 1e-3, "{} {}", r.duration(), q.duration());
            let list = |p: &Project, f: &dyn Fn(&Layer) -> bool| {
                let mut out: Vec<(i64, i64)> = p.layers().filter(|l| f(l)).map(|l| ((l.start * 1e3).round() as i64, (l.end * 1e3).round() as i64)).collect();
                out.sort();
                out
            };
            for f in [&(|l: &Layer| l.speech().is_some()) as &dyn Fn(&Layer) -> bool, &|l| matches!(l.kind, Kind::Ground), &|l| matches!(l.kind, Kind::Pass(_))] {
                assert_eq!(list(&r, f), list(&q, f));
            }
        }
    }

    #[test]
    fn a_project_without_a_phrase_receives_one() {
        let mut p = Project::blank(Aspect::Wide);
        assert_eq!((p.script(), p.spoken_scenes()), (String::new(), 1));
        p.speak("bonjour à tous\net bienvenue", &[], None).unwrap();
        assert_eq!((p.scenes.len(), p.script().as_str()), (1, "bonjour à tous\net bienvenue"));
        let said: Vec<&Layer> = p.layers().filter(|l| l.speech().is_some()).collect();
        assert!(said.len() == 2 && (said[1].start - said[0].end).abs() < 1e-6);
        let l = said[0];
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
