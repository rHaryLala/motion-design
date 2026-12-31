//! Calage de la vidéo sur les temps d'une musique.

use crate::audio::Sound;
use crate::cue::{Hook, arrives};
use crate::model::{Kind, Layer, MIN_SCENE, Project, Scene, TransitionKind};
use crate::presets::LoopPreset;
use crate::rhythm::Beat;
use std::collections::HashMap;

/// Deux instants plus proches que cela sont le même.
const SAME: f64 = 1e-3;
/// Temps de lecture gardé, au moins, entre la dernière arrivée et la transition.
const READ: f64 = 0.4;

impl Project {
    /// Tempo d'un son : corrigé à la main, ou trouvé à l'écoute.
    pub fn beat_of(&self, s: &Sound) -> Option<Beat> {
        s.beat.or_else(|| self.audios.get(&s.audio)?.rhythm.beat)
    }

    /// La musique de la vidéo : parmi les sons qui ont un rythme, celui qu'on entend le plus longtemps.
    pub fn music(&self) -> Option<&Sound> {
        let end = self.duration();
        let heard = |s: &Sound| s.end().min(end) - s.start;
        let with_beat = self.sounds.iter().filter(|s| s.cue.is_none() && !s.muted && heard(s) > 0.0 && self.beat_of(s).is_some());
        with_beat.max_by(|a, b| heard(a).total_cmp(&heard(b)))
    }

    /// Temps qu'on entend dans ce son, en temps de la vidéo, jusqu'à l'instant `to`.
    pub fn beats(&self, s: &Sound, to: f64) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        let (Some(b), Some(a)) = (self.beat_of(s), self.audios.get(&s.audio)) else { return out };
        let (p, total, to) = (b.period(), a.duration(), to.min(s.end()));
        if total <= 0.0 {
            return out;
        }
        // Instant de la vidéo où commencerait le fichier, puis chacune de ses répétitions.
        let mut from = s.start - s.offset;
        loop {
            let first = b.first.rem_euclid(p);
            for k in 0..((total - first) / p).ceil().max(0.0) as usize {
                let t = from + first + k as f64 * p;
                if t < s.start - SAME || t > to + SAME {
                    continue;
                }
                // Au raccord d'une boucle, le début du fichier l'emporte sur la fin.
                if k == 0 && out.last().is_some_and(|l| t - l < p / 2.0) {
                    out.pop();
                }
                out.push(t);
            }
            from += total;
            if !s.looped || from > to {
                return out;
            }
        }
    }

    /// Place les changements de scène, l'arrivée des calques et les pulsations sur les temps du son
    /// `id`. Renvoie faux si tout y était déjà.
    pub fn sync(&mut self, id: u64) -> Result<bool, String> {
        if !self.is_single() {
            return self.sync_shots(id);
        }
        // Un film sans scènes se cale plan par plan.
        let mut r = self.rolled(false);
        let moved = r.film.sync_shots(id)?;
        if moved {
            *self = r.flat();
        }
        Ok(moved)
    }

    fn sync_shots(&mut self, id: u64) -> Result<bool, String> {
        let s = self.sounds.iter().find(|s| s.id == id).ok_or("Ce son n'existe plus.")?;
        let beat = self.beat_of(s).ok_or("Aucun rythme net dans ce son. Tu peux taper le tempo toi-même.")?;
        // Une scène allongée repousse les suivantes : on prévoit large.
        let to = self.duration() * 2.0 + beat.period() * self.scenes.len() as f64;
        let grid = Grid { at: self.beats(s, to), period: beat.period() };
        if grid.at.first().is_none_or(|t| *t > self.duration()) {
            return Err("Cette musique ne s'entend pas dans la vidéo.".into());
        }
        // Avec un bruitage, c'est son moment fort qui va sur le temps : son retard sur l'arrivée du calque,
        // ou son avance sur la fin de la scène.
        let (mut late, mut early) = (HashMap::new(), HashMap::new());
        for s in self.sounds.iter().filter(|s| !s.muted) {
            let Some(c) = s.cue else { continue };
            match c.on {
                Some(Hook::Enter(id)) => {
                    if let Some(l) = self.scenes.iter().find_map(|s| s.layer(id)) {
                        late.entry(id).or_insert(arrives(l) - arrival(l) + c.nudge);
                    }
                }
                Some(Hook::Scene(id)) => {
                    let end = self.scenes.iter().position(|s| s.id == id).map(|i| self.scene_start(i) + self.scenes[i].duration);
                    if let (Some(end), Some(t)) = (end, self.moment(Hook::Scene(id))) {
                        early.entry(id).or_insert(end - t - c.nudge);
                    }
                }
                _ => {}
            }
        }
        let (mut start, mut moved) = (0.0, false);
        let n = self.scenes.len();
        for (i, scene) in self.scenes.iter_mut().enumerate() {
            let before = scene.clone();
            let need = grid.place(scene, start, i + 1 < n, &late);
            let least = need.max(MIN_SCENE);
            let gap = early.get(&scene.id).copied().filter(|_| i + 1 < n).unwrap_or(0.0);
            let end = grid.near(start + scene.duration - gap, |t| t + gap >= start + least - SAME);
            let d = end.map_or(scene.duration.max(need), |t| t + gap - start);
            if (d - scene.duration).abs() > SAME {
                scene.set_duration(d);
            }
            moved |= *scene != before;
            start += scene.duration;
        }
        self.place_cues();
        Ok(moved)
    }
}

/// Instant de la scène où un calque commence à se montrer.
fn arrival(l: &Layer) -> f64 {
    l.start + l.entrance().map_or(0.0, |(a, _)| a as f64)
}

/// Instant de la scène où il est en place.
fn settled(l: &Layer) -> f64 {
    l.start + l.entrance().map_or(0.1, |(_, b)| b as f64)
}

struct Grid {
    at: Vec<f64>,
    period: f64,
}

impl Grid {
    /// Temps le plus proche de `t` parmi ceux qui conviennent. Rien quand la musique ne joue pas là.
    fn near(&self, t: f64, fits: impl Fn(f64) -> bool) -> Option<f64> {
        closest(t, self.at.iter().copied().filter(|_| self.covers(t)).filter(|b| fits(*b)))
    }

    fn covers(&self, t: f64) -> bool {
        let half = self.period / 2.0 + SAME;
        self.at.first().zip(self.at.last()).is_some_and(|(a, b)| t >= a - half && t <= b + half)
    }

    /// Cale les calques d'une scène qui commence à `from`. Renvoie la durée qu'il leur faut.
    /// `late` : ce qui sépare l'arrivée d'un calque du moment fort de son bruitage.
    fn place(&self, s: &mut Scene, from: f64, followed: bool, late: &HashMap<u64, f64>) -> f64 {
        let late = |l: &Layer| late.get(&l.id).copied().unwrap_or(0.0);
        let mark = |l: &Layer| arrival(l) + late(l);
        let old: Vec<f64> = s.layers.iter().map(settled).collect();
        let tail = if followed && s.transition.kind != TransitionKind::Cut { s.transition.dur as f64 } else { 0.0 };
        let mut order: Vec<usize> = (0..s.layers.len()).filter(|i| !s.layers[*i].locked && !s.layers[*i].is_whole()).collect();
        order.sort_by(|a, b| mark(&s.layers[*a]).total_cmp(&mark(&s.layers[*b])));
        let halves: Vec<f64> = self.at.windows(2).map(|w| (w[0] + w[1]) / 2.0).chain(self.at.iter().copied()).collect();
        // `was`, `now` : dernière arrivée, avant et après calage.
        let (mut was, mut now, mut shift) = (0.0, 0.0, 0.0);
        for i in order {
            let l = &mut s.layers[i];
            let (t, late) = (mark(l), late(l));
            // Une cascade rapide suit son premier calque : son enchaînement est un effet voulu.
            if t - was >= self.period / 4.0 {
                // Son animation ne peut pas commencer avant la scène.
                let fits = |b: f64| b >= from + (now + self.period / 8.0).max(late - SAME);
                let set = halves.iter().any(|h| (h - from - t).abs() < SAME) && fits(from + t);
                // Le temps le plus proche ; le demi-temps si un autre calque occupe déjà ce temps.
                let to = self.near(from + t, |_| true).filter(|b| fits(*b));
                let half = || closest(from + t, halves.iter().copied().filter(|b| self.covers(from + t) && fits(*b)));
                shift = if set { 0.0 } else { to.or_else(half).map_or(0.0, |b| b - from - t) };
                // Plus tard, il n'aurait plus le temps d'être lu : on le fait venir plus tôt.
                if shift > 0.0 && s.duration - tail - old[i] < shift + READ {
                    let sooner = halves.iter().copied().filter(|b| *b <= from + t && fits(*b));
                    shift = closest(from + t, sooner).map_or(shift, |b| b - from - t);
                }
            }
            (was, now) = (t, t + shift);
            if shift.abs() > SAME {
                slide(l, shift, s.duration);
            }
        }
        for l in &mut s.layers {
            self.pulse(l, from);
        }
        let mut need: f64 = 0.0;
        for (l, old) in s.layers.iter().zip(old) {
            // Un calque déjà coupé par la fin de la scène l'était exprès. Les autres gardent leur temps
            // de lecture, ou la part que la transition recouvrait déjà.
            if old <= s.duration + SAME {
                need = need.max(settled(l) + tail + (s.duration - tail - old).min(READ));
            }
        }
        need
    }

    /// Une pulsation est la plus forte sur le temps, un clignotement s'y allume.
    fn pulse(&self, l: &mut Layer, from: f64) {
        let t = from + arrival(l);
        let Some(m) = &mut l.repeat else { return };
        let peak = match m.preset {
            LoopPreset::Pulse => 0.25,
            LoopPreset::Blink | LoopPreset::Light => 0.0,
            _ => return,
        };
        let Some(b) = self.at.iter().find(|b| **b >= t - SAME) else { return };
        // Un cycle par temps, ou pour deux quand la musique est très rapide.
        let cycle = if self.period < 0.4 { self.period * 2.0 } else { self.period };
        m.speed = (1.0 / cycle) as f32;
        m.phase = (peak - (b - from - l.start) / cycle).rem_euclid(1.0) as f32;
    }
}

fn closest(t: f64, among: impl Iterator<Item = f64>) -> Option<f64> {
    among.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// Décale l'arrivée d'un calque : sa barre si elle commence après la scène, sinon son attente.
fn slide(l: &mut Layer, d: f64, scene: f64) {
    let mut bar = if l.start > SAME { d.max(-l.start) } else { 0.0 };
    if l.speech().is_some() {
        // Toute la phrase se décale : l'écart entre ses mots est celui de la voix.
        if let Kind::Text(t) = &mut l.kind {
            t.spoken.iter_mut().for_each(|s| *s = (*s as f64 + d - bar).max(0.0) as f32);
        }
    } else if let Some(m) = &mut l.enter {
        m.delay = (m.delay as f64 + d - bar).max(0.0) as f32;
    } else {
        bar = d;
    }
    // Un calque qui dure jusqu'au bout de la scène continue d'y finir.
    if (l.end - scene).abs() >= SAME {
        l.end += bar;
    }
    l.start = (l.start + bar).max(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TextProps;
    use crate::audio::{Audio, RATE, wav};
    use crate::model::{Aspect, Fill, ShapeKind, ShapeProps};
    use crate::presets::{LoopMotion, Motion, Preset, loop_fx};
    use crate::{Color, templates};
    use std::sync::{Arc, LazyLock};

    /// Vidéo aux durées données, avec une « musique » de 60 s au tempo imposé.
    fn video(durs: &[f64], bpm: f64, first: f64) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes.clear();
        for d in durs {
            let id = p.new_id();
            p.scenes.push(Scene::new(id, "s", *d, Fill::solid(Color::BLACK)));
        }
        static MUSIC: LazyLock<Arc<Audio>> =
            LazyLock::new(|| Arc::new(Audio::decode("m", wav(&vec![[0; 2]; RATE as usize * 60], RATE)).unwrap()));
        let a = MUSIC.clone();
        let (id, key) = (p.new_id(), p.new_id());
        let mut s = Sound::new(id, key, &a, 0.0);
        s.beat = Some(Beat { bpm, first });
        p.sounds.push(s);
        p.audios.insert(key, a);
        p
    }

    fn sync(p: &mut Project) -> bool {
        let id = p.sounds[0].id;
        p.sync(id).unwrap()
    }

    fn durs(p: &Project) -> Vec<f64> {
        p.scenes.iter().map(|s| (s.duration * 1000.0).round() / 1000.0).collect()
    }

    fn add(p: &mut Project, scene: usize, start: f64, enter: Option<(f32, f32)>) {
        let id = p.new_id();
        let end = p.scenes[scene].duration;
        let mut l = Layer::new(id, "c", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 10.0, 10.0)), start, end);
        l.enter = enter.map(|(delay, dur)| Motion::new(Preset::Fade, dur).delay(delay));
        p.scenes[scene].layers.push(l);
    }

    fn arrivals(p: &Project, scene: usize) -> Vec<f64> {
        p.scenes[scene].layers.iter().map(|l| (arrival(l) * 1000.0).round() / 1000.0).collect()
    }

    #[test]
    fn scenes_end_on_the_nearest_beat() {
        let mut p = video(&[2.4, 2.4, 2.2, 2.6, 3.0], 120.0, 0.0);
        assert!(sync(&mut p));
        assert_eq!(durs(&p), [2.5, 2.5, 2.0, 2.5, 3.0]);
        // Un deuxième clic ne change plus rien.
        let once = p.clone();
        assert!(!sync(&mut p));
        assert!(p == once);
    }

    #[test]
    fn the_first_beat_may_come_late() {
        let mut p = video(&[2.0, 2.0], 120.0, 0.2);
        sync(&mut p);
        assert_eq!(durs(&p), [2.2, 2.0]);
    }

    #[test]
    fn the_music_is_the_longest_sound_with_a_beat() {
        let mut p = video(&[10.0], 120.0, 0.0);
        let mut short = p.sounds[0].clone();
        (short.id, short.len) = (p.new_id(), 2.0);
        let mut noise = p.sounds[0].clone();
        (noise.id, noise.beat) = (p.new_id(), None);
        let (music, short_id) = (p.sounds[0].id, short.id);
        p.sounds.insert(0, short);
        p.sounds.insert(0, noise);
        assert_eq!(p.music().map(|s| s.id), Some(music));
        p.sounds[2].muted = true;
        assert_eq!(p.music().map(|s| s.id), Some(short_id));
    }

    #[test]
    fn beats_follow_what_is_heard() {
        let mut p = video(&[4.0], 60.0, 0.25);
        let s = &mut p.sounds[0];
        (s.start, s.offset, s.len) = (1.0, 10.0, 2.5);
        assert_eq!(p.beats(&p.sounds[0], 60.0), [1.25, 2.25, 3.25]);
        // En boucle, la grille repart avec le fichier.
        let s = &mut p.sounds[0];
        (s.start, s.offset, s.len, s.looped) = (0.0, 58.0, 9e3, true);
        s.beat = Some(Beat { bpm: 60.0 / 0.7, first: 0.0 });
        let b = p.beats(&p.sounds[0], 4.0);
        assert!(b.contains(&2.0) && b.last().is_some_and(|t| *t <= 4.0), "{b:?}");
        assert!(b.windows(2).all(|w| w[1] - w[0] > 0.35), "{b:?}");
    }

    #[test]
    fn scenes_without_music_keep_their_length() {
        let mut p = video(&[1.3, 1.3, 1.3, 1.3, 1.3], 120.0, 0.0);
        (p.sounds[0].start, p.sounds[0].len) = (2.0, 2.0);
        sync(&mut p);
        // La musique va de 2 à 4 s : seules les coupes qu'elle entoure bougent.
        assert_eq!(durs(&p), [1.3, 1.2, 1.5, 1.3, 1.3]);
        p.sounds[0].start = 50.0;
        let id = p.sounds[0].id;
        assert!(p.sync(id).is_err());
    }

    #[test]
    fn short_scenes_never_share_a_beat() {
        let mut p = video(&[0.5; 6], 60.0, 0.0);
        sync(&mut p);
        assert_eq!(durs(&p), [1.0; 6]);
    }

    #[test]
    fn layers_arrive_on_beats_and_keep_their_order() {
        let mut p = video(&[4.0], 120.0, 0.0);
        for t in [0.0, 0.3, 0.6, 0.9, 1.2, 1.5] {
            add(&mut p, 0, t, None);
        }
        // Une cascade rapide reste une cascade.
        for d in [2.1, 2.15, 2.2] {
            add(&mut p, 0, 0.0, Some((d, 0.3)));
        }
        sync(&mut p);
        assert_eq!(arrivals(&p, 0), [0.0, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.05, 2.1]);
        assert!(!sync(&mut p));
        // Un calque verrouillé reste où il est.
        let mut p = video(&[4.0], 120.0, 0.0);
        add(&mut p, 0, 1.1, None);
        p.scenes[0].layers[0].locked = true;
        assert!(!sync(&mut p));
    }

    #[test]
    fn a_spoken_sentence_moves_as_one() {
        let mut p = video(&[4.0], 120.0, 0.0);
        let mut t = TextProps::new("un deux trois", "Inter Tight", 700, 90.0);
        t.spoken = vec![0.62, 0.8, 1.31];
        p.scenes[0].layers.push(Layer::new(50, "phrase", Kind::Text(t), 0.0, 4.0));
        sync(&mut p);
        let l = &p.scenes[0].layers[0];
        let said = &l.text().unwrap().spoken;
        assert!((arrival(l) - 0.5).abs() < 1e-3, "{said:?}");
        assert!((said[1] - said[0] - 0.18).abs() < 1e-3 && (said[2] - said[0] - 0.69).abs() < 1e-3, "{said:?}");
        assert!(!sync(&mut p));
    }

    #[test]
    fn a_scene_is_never_too_short_for_its_entrances() {
        let mut p = video(&[2.2, 2.0], 120.0, 0.0);
        p.scenes[0].transition.kind = TransitionKind::Cut;
        add(&mut p, 0, 0.0, Some((1.5, 0.6)));
        sync(&mut p);
        assert_eq!(durs(&p), [2.5, 2.0]);
        // Ni pour la transition qui la suivait.
        let mut p = video(&[2.2, 2.0], 120.0, 0.0);
        p.scenes[0].transition.kind = TransitionKind::Whip;
        p.scenes[0].transition.dur = 0.35;
        add(&mut p, 0, 0.0, Some((1.0, 0.8)));
        sync(&mut p);
        assert_eq!(durs(&p), [2.5, 2.0]);
    }

    #[test]
    fn pulses_peak_on_the_beat_and_blinks_light_up_on_it() {
        for bpm in [96.0, 174.0] {
            let mut p = video(&[2.0, 6.0], bpm, 0.13);
            for preset in [LoopPreset::Pulse, LoopPreset::Blink, LoopPreset::Float] {
                add(&mut p, 1, 0.0, None);
                p.scenes[1].layers.last_mut().unwrap().repeat = Some(LoopMotion::new(preset));
            }
            sync(&mut p);
            let from = p.scene_start(1);
            let cycle = if bpm > 150.0 { 2.0 } else { 1.0 } * 60.0 / bpm;
            let at = |i: usize, t: f64| loop_fx(p.scenes[1].layers[i].repeat.as_ref().unwrap(), (t - from) as f32, 0, 1, 10.0);
            let b = p.beats(&p.sounds[0], 8.0).into_iter().find(|t| *t >= from).unwrap();
            // Le calque n'existe pas avant le début de la scène : on regarde à partir du cycle suivant.
            for k in 1..4 {
                let t = b + k as f64 * cycle;
                assert!((at(0, t).sx - 1.04).abs() < 1e-3, "{}", at(0, t).sx);
                assert!(at(1, t + 0.01).alpha == 1.0 && at(1, t - 0.01).alpha == 0.0);
            }
            // Un flottement garde son allure.
            assert_eq!(p.scenes[1].layers[2].repeat, Some(LoopMotion::new(LoopPreset::Float)));
        }
    }

    /// Temps qui reste pour lire la scène, une fois tout en place et avant la transition.
    fn hold(s: &Scene, last: bool) -> f64 {
        let tail = if last || s.transition.kind == TransitionKind::Cut { 0.0 } else { s.transition.dur as f64 };
        s.duration - tail - s.layers.iter().map(settled).fold(0.0, f64::max)
    }

    #[test]
    fn there_is_always_time_left_to_read() {
        for t in templates::ALL.iter() {
            for bpm in (60..=200).step_by(4) {
                let src = (t.build)(Aspect::Tall);
                let mut p = video(&[1.0], bpm as f64, 0.0);
                p.scenes = src.scenes.clone();
                sync(&mut p);
                let n = p.scenes.len();
                for (i, (a, b)) in src.scenes.iter().zip(&p.scenes).enumerate() {
                    let (was, now) = (hold(a, i + 1 == n), hold(b, i + 1 == n));
                    assert!(now >= was.min(0.4) - SAME, "{} à {bpm} : {was:.2} s de lecture → {now:.2} s", t.name);
                }
            }
        }
    }

    #[test]
    fn the_reel_template_keeps_its_pace() {
        let reel = templates::ALL.iter().find(|t| t.name == "Reel affiches").unwrap();
        let mut p = video(&[1.0], 120.0, 0.0);
        p.scenes = (reel.build)(Aspect::Tall).scenes;
        sync(&mut p);
        assert_eq!(durs(&p), [2.5, 2.5, 2.0, 2.5, 3.0]);
    }

    #[test]
    fn a_film_without_scenes_is_set_to_music_the_same_way() {
        for t in templates::ALL.iter() {
            for (bpm, first) in [(97.3, 0.1), (128.0, 0.0)] {
                let mut p = video(&[1.0], bpm, first);
                let src = (t.build)(Aspect::Tall);
                p.scenes = src.scenes;
                p.next_id = 100_000;
                let mut q = p.clone().unrolled();
                (sync(&mut p), sync(&mut q));
                let r = p.unrolled();
                assert!(q.is_unrolled() && !sync(&mut q), "{} à {bpm} : le deuxième clic bouge encore", t.name);
                for l in r.layers().filter(|l| l.id < 100_000) {
                    let m = q.layer(l.id).unwrap();
                    assert!((l.start - m.start).abs() < SAME && (l.end - m.end).abs() < SAME, "{} à {bpm} : {} {}..{} {}..{}", t.name, l.name, l.start, l.end, m.start, m.end);
                }
            }
        }
    }

    #[test]
    fn every_template_survives_any_tempo() {
        for t in templates::ALL.iter() {
            for (bpm, first) in [(62.0, 0.7), (97.3, 0.1), (128.0, 0.0), (200.0, 0.21)] {
                let src = (t.build)(Aspect::Tall);
                let mut p = video(&[1.0], bpm, first);
                p.scenes = src.scenes.clone();
                sync(&mut p);
                assert!(!sync(&mut p), "{} à {bpm} : le deuxième clic bouge encore", t.name);
                let beats = p.beats(&p.sounds[0], 60.0);
                for (i, (a, b)) in src.scenes.iter().zip(&p.scenes).enumerate() {
                    let end = p.scene_start(i) + b.duration;
                    assert!(beats.iter().any(|t| (t - end).abs() < SAME), "{} à {bpm}", t.name);
                    // Jamais plus d'un temps et demi de différence, et jamais d'entrée coupée.
                    assert!((a.duration - b.duration).abs() < 1.5 * 60.0 / bpm + SAME, "{} à {bpm} : {} → {}", t.name, a.duration, b.duration);
                    for (x, y) in a.layers.iter().zip(&b.layers) {
                        assert!(settled(x) > a.duration + SAME || settled(y) <= b.duration + SAME, "{} : {}", t.name, y.name);
                        assert!(y.start >= 0.0 && y.end > y.start && y.end <= b.duration + SAME || x.end > a.duration);
                    }
                }
            }
        }
    }
}
