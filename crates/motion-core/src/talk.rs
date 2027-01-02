//! Quand quelqu'un parle, et ce que la musique fait pendant ce temps : elle descend juste avant la voix, et remonte
//! une fois la phrase finie. Rien n'est figé : un clip déplacé, coupé ou retiré emporte sa voix avec lui.

use crate::anim::{Anim, Ease, Key};
use crate::audio::{Audio, RATE, Sound};
use crate::captions::Source;
use crate::model::{ImageProps, Kind, Project};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

/// Passages parlés d'un fichier, écoutés une seule fois.
#[derive(Default)]
pub(crate) struct Said {
    spans: OnceLock<Vec<[f64; 2]>>,
    sung: OnceLock<Vec<[f64; 2]>>,
    busy: AtomicBool,
    busy_sung: AtomicBool,
}

impl Audio {
    /// Début et fin de chaque passage parlé, en secondes du fichier.
    pub fn said(&self) -> &[[f64; 2]] {
        self.said.spans.get_or_init(|| find(&slow(&self.pcm), self.duration()))
    }

    /// Les longs passages chantés ou joués d'un enregistrement où quelqu'un parle aussi, en secondes du fichier.
    pub fn sung(&self) -> &[[f64; 2]] {
        self.said.sung.get_or_init(|| crate::service::sung(&slow(&self.pcm), self.said()))
    }

    /// Les mêmes, si on les connaît déjà. Sinon on les cherche en tâche de fond.
    pub fn sung_ready(self: &Arc<Self>) -> Option<&[[f64; 2]]> {
        let known = self.said.sung.get();
        if known.is_none() && !self.said.busy_sung.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.sung());
        }
        known.map(Vec::as_slice)
    }

    /// Les mêmes, si on les connaît déjà. Sinon l'écoute commence en tâche de fond.
    pub fn said_ready(self: &Arc<Self>) -> Option<&[[f64; 2]]> {
        let known = self.said.spans.get();
        if known.is_none() && !self.said.busy.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.said());
        }
        known.map(Vec::as_slice)
    }
}

// ---------------------------------------------------------------- reconnaître une voix

/// Écoute à 8 000 échantillons par seconde : une voix y est tout entière reconnaissable.
const DOWN: usize = RATE as usize / 8000;
const HOP: usize = 128;
const WIN: usize = 320;
const HOPS: f64 = 8000.0 / HOP as f64;

/// Ce qu'on retient d'un instant : sa force en décibels, et s'il a une note, comme une voyelle, de 0 à 1.
struct Look {
    db: f32,
    tone: f32,
}

fn slow(pcm: &[[i16; 2]]) -> Vec<f32> {
    pcm.chunks(DOWN).map(|c| c.iter().map(|f| f[0] as f32 + f[1] as f32).sum::<f32>() / (c.len() as f32 * 65536.0)).collect()
}

fn looks(x: &[f32]) -> Vec<Look> {
    let mut x = x.to_vec();
    // Sans les grondements : vent, moteur, ventilateur.
    for _ in 0..2 {
        let (mut last, mut y) = (0.0, 0.0f32);
        for v in &mut x {
            y = 0.93 * (y + *v - last);
            last = std::mem::replace(v, y);
        }
    }
    // Un enregistrement très faible reste une voix : on juge par rapport à ce qu'il a de plus fort.
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let floor = (20.0 * peak.max(1e-6).log10() - 50.0).max(-90.0);
    let one = |i: usize| {
        let w = &x[i * HOP..(i * HOP + WIN).min(x.len())];
        let e: f32 = w.iter().map(|v| v * v).sum();
        let db = 10.0 * (e / w.len().max(1) as f32).max(1e-12).log10();
        if db < floor || w.len() < WIN {
            return Look { db, tone: 0.0 };
        }
        // De 75 à 400 Hz : du plus grave des hommes aux enfants.
        let tone = (20..=106).map(|lag| {
            let (a, b) = (&w[..WIN - lag], &w[lag..]);
            let (mut ab, mut aa, mut bb) = (0.0f32, 1e-9f32, 1e-9f32);
            for (a, b) in a.iter().zip(b) {
                (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
            }
            ab / (aa * bb).sqrt()
        });
        Look { db, tone: tone.fold(0.0, f32::max) }
    };
    let n = x.len().div_ceil(HOP);
    let cores = std::thread::available_parallelism().map_or(4, |c| c.get()).min(8);
    let size = n.div_ceil(cores).max(1);
    let one = &one;
    std::thread::scope(|s| {
        let all: Vec<_> = (0..n).step_by(size).map(|a| s.spawn(move || (a..(a + size).min(n)).map(one).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// De part et d'autre de l'instant jugé, ce qu'on écoute pour savoir si c'est une voix : une seconde et demie.
const AROUND: usize = 94;
/// On ne refait ce jugement que de temps en temps.
const EACH: usize = 6;

/// Une voix alterne sans cesse syllabes et creux, notes et souffles. Une musique, un moteur ou la mer, non.
/// Rend la force au-dessus de laquelle c'est une syllabe.
fn lively(all: &[Look]) -> Option<f32> {
    let n = all.len() as f32;
    let mut db: Vec<f32> = all.iter().map(|l| l.db).collect();
    db.sort_by(f32::total_cmp);
    let high = db[((db.len() - 1) as f32 * 0.9) as usize];
    let hollow = all.iter().filter(|l| l.db < high - 10.0).count() as f32 / n;
    let sung = all.iter().filter(|l| l.tone > 0.7).count() as f32 / n;
    let stir = all.windows(2).map(|w| (w[1].db - w[0].db).abs()).sum::<f32>() / n;
    let mean = all.iter().map(|l| l.tone).sum::<f32>() / n;
    let vary = (all.iter().map(|l| (l.tone - mean).powi(2)).sum::<f32>() / n).sqrt();
    (hollow > 0.12 && sung > 0.13 && stir > 0.95 && vary > 0.165).then_some(high - 18.0)
}

/// Passages parlés d'un son à 8 000 échantillons par seconde, qui dure `end`.
pub(crate) fn find(x: &[f32], end: f64) -> Vec<[f64; 2]> {
    let all = looks(x);
    if all.is_empty() {
        return Vec::new();
    }
    let mut db: Vec<f32> = all.iter().map(|l| l.db).collect();
    db.sort_by(f32::total_cmp);
    let top = db[((db.len() - 1) as f32 * 0.95) as usize];
    // Un silence n'est pas une voix, même très faible.
    if top < -80.0 {
        return Vec::new();
    }
    // Des syllabes, réunies en passages.
    let mut runs: Vec<[usize; 2]> = Vec::new();
    for from in (0..all.len()).step_by(EACH) {
        let near = &all[from.saturating_sub(AROUND)..(from + AROUND).min(all.len())];
        let Some(level) = lively(near).filter(|l| *l > top - 48.0) else { continue };
        for (i, _) in all.iter().enumerate().skip(from).take(EACH).filter(|(_, l)| l.tone > 0.6 && l.db > level) {
            match runs.last_mut() {
                Some(r) if (i - r[1]) as f64 <= 0.5 * HOPS => r[1] = i,
                _ => runs.push([i, i]),
            }
        }
    }
    let long = runs.into_iter().filter(|r| (r[1] - r[0]) as f64 >= 0.25 * HOPS);
    // Les consonnes du début et de la fin n'ont pas de note.
    long.map(|[a, b]| [(a as f64 / HOPS - 0.12).max(0.0), (b as f64 / HOPS + 0.16).min(end)]).collect()
}

// ---------------------------------------------------------------- baisser la musique

/// Volume pendant la voix, quand on n'a rien réglé.
pub const UNDER: f32 = 0.25;
/// La musique a fini de descendre quand la voix commence, et prend son temps pour remonter.
const DOWNWARD: f64 = 0.35;
const LINGER: f64 = 0.25;
const UPWARD: f64 = 0.9;
/// Entre deux phrases plus proches que cela, elle reste en bas : la faire remonter pour si peu s'entendrait.
const BREATH: f64 = 1.6;

/// Courbe de volume qui laisse la place à ces passages, au temps de la vidéo.
fn dip(spans: &[[f64; 2]], low: f32) -> Anim<f32> {
    let mut a: Anim<f32> = 1.0.into();
    let key = |t: f64, v: f32| Key { t, v, ease: Ease::Smooth };
    for [from, to] in spans {
        a.keys.extend([key(from - DOWNWARD, 1.0), key(*from, low), key(to + LINGER, low), key(to + LINGER + UPWARD, 1.0)]);
    }
    a
}

/// Passages qui se chevauchent ou se suivent de près, réunis.
fn gather(mut all: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(l) if s[0] - l[1] < BREATH => l[1] = l[1].max(s[1]),
            _ => out.push(s),
        }
    }
    out
}

/// Place dans la vidéo les passages d'un fichier. `base` : début de la partie qu'on entend, `skip` : avance dans cette
/// partie, `turn` : sa durée si elle tourne en boucle.
fn lay(said: impl Iterator<Item = [f64; 2]>, base: f64, skip: f64, turn: Option<f64>, on: [f64; 2], out: &mut Vec<[f64; 2]>) {
    for [a, b] in said {
        let mut at = on[0] - base - skip;
        loop {
            // Une boucle ne reprend que depuis le début de sa partie.
            let from = if turn.is_some() { a.max(base) } else { a };
            let (x, y) = ((from + at).max(on[0]), (b + at).min(on[1]));
            if y - x > 0.05 {
                out.push([x, y]);
            }
            match turn.filter(|t| *t > 0.05) {
                Some(t) if a + at + t < on[1] => at += t,
                _ => break,
            }
        }
    }
}

impl Project {
    /// Vrai si ce son peut faire baisser la musique : ni un bruitage, ni un son qui baisse lui-même.
    fn may_speak(&self, s: &Sound) -> bool {
        s.under.is_none() && s.cue.is_none() && !s.muted && s.volume.most() > 0.0
    }

    /// Une musique, reconnaissable à son rythme, peut par moments ressembler à une voix. Une vraie voix, à qui on
    /// trouve parfois un rythme, parle presque tout le temps.
    fn mostly_music(&self, s: &Sound, a: &Audio, said: &[[f64; 2]]) -> bool {
        let words = || self.captions.as_ref().is_some_and(|t| t.items.iter().any(|c| c.of == Some(Source::Sound(s.audio))));
        let sure = || s.voice || self.care.contains_key(&s.audio) || words();
        let part = said.iter().map(|s| s[1] - s[0]).sum::<f64>() / a.duration().max(0.1);
        part < 0.4 && self.beat_of(s).is_some() && !sure()
    }

    /// Passages de la vidéo où quelqu'un parle, et vrai s'il reste des sons à écouter. `wait` : les écouter maintenant.
    pub fn spoken(&self, wait: bool) -> (Vec<[f64; 2]>, bool) {
        let total = self.duration();
        let (mut out, mut late) = (Vec::new(), false);
        let mut hear = |a: &Arc<Audio>| -> Option<Vec<[f64; 2]>> {
            if wait {
                return Some(a.said().to_vec());
            }
            let known = a.said_ready().map(<[_]>::to_vec);
            late |= known.is_none();
            known
        };
        for s in self.sounds.iter().filter(|s| self.may_speak(s)) {
            let Some(a) = self.audios.get(&s.audio) else { continue };
            let Some(said) = hear(a).filter(|said| !self.mostly_music(s, a, said)) else { continue };
            let turn = s.looped.then(|| a.duration());
            lay(said.into_iter(), 0.0, s.offset, turn, [s.start, s.end().min(total)], &mut out);
        }
        let mut waiting = false;
        for (i, part) in self.parts() {
            let from = self.scene_start(i);
            for l in part.spread().iter().filter(|l| l.visible) {
                let l = &*l.within();
                let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &l.kind else { continue };
                let Some(v) = self.videos.get(asset).filter(|_| !t.muted && t.volume.most() > 0.0) else { continue };
                let Some(a) = (if wait { v.sound() } else { v.sound_ready() }) else {
                    waiting |= !wait && v.has_sound() && v.sound_error().is_none();
                    continue;
                };
                let Some(said) = hear(a) else { continue };
                // Au temps de l'écran, comme si la vidéo passait en entier à cette vitesse.
                let said = said.into_iter().map(|s| s.map(|u| t.between(0.0, u)));
                let turn = (t.looped && v.duration - t.from > 0.05).then(|| t.between(t.from, v.duration));
                let on = [from + l.start.max(0.0), from + l.end.min(part.duration)];
                let mut skip = t.skip / t.speed;
                if let Some(turn) = turn {
                    skip = skip.rem_euclid(turn);
                }
                lay(said, t.between(0.0, t.from), skip, turn, on, &mut out);
            }
        }
        (gather(out), late || waiting)
    }

    /// Ce que devient ce son quand quelqu'un parle, au temps de la vidéo. Rien s'il ne doit pas baisser.
    pub fn ducking(&self, s: &Sound, wait: bool) -> Option<Anim<f32>> {
        let low = s.under?;
        Some(dip(&self.spoken(wait).0, low)).filter(Anim::animated)
    }

    /// Transforme cette baisse automatique en images clés, à retoucher une par une.
    pub fn settle_ducking(&mut self, id: u64) -> bool {
        let Some(s) = self.sounds.iter().find(|s| s.id == id) else { return false };
        let Some(curve) = self.ducking(s, true) else { return false };
        let (start, len, was) = (s.start, s.len, s.volume.clone());
        let mut times: Vec<f64> = curve.keys.iter().map(|k| k.t - start).chain(was.keys.iter().map(|k| k.t)).collect();
        times.retain(|t| (0.0..=len).contains(t));
        times.extend([0.0, len]);
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 0.02);
        let v = |t: f64| was.at(t) * curve.at(t + start);
        let mut keys: Vec<Key<f32>> = times.iter().map(|t| Key { t: *t, v: v(*t), ease: Ease::Smooth }).collect();
        // Le début et la fin du son ne servent que s'ils disent quelque chose de plus que leur voisine.
        if keys.len() > 1 && (keys[0].v - keys[1].v).abs() < 1e-3 {
            keys.remove(0);
        }
        if keys.len() > 1 && (keys[keys.len() - 1].v - keys[keys.len() - 2].v).abs() < 1e-3 {
            keys.pop();
        }
        let s = self.sounds.iter_mut().find(|s| s.id == id).unwrap();
        (s.volume.keys, s.under) = (keys, None);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Mix, wav};
    use crate::model::Aspect;

    fn voice() -> Audio {
        Audio::decode("voix", include_bytes!("../tests/voix/francais.ogg").to_vec()).unwrap()
    }

    /// Un accord tenu, qui ressemble à une musique douce.
    fn chord(secs: f64) -> Audio {
        let f: Vec<[i16; 2]> = (0..(secs * RATE as f64) as usize)
            .map(|i| {
                let t = i as f64 / RATE as f64 * std::f64::consts::TAU;
                [([220.0, 277.0, 330.0].iter().map(|h| (t * h).sin()).sum::<f64>() * 3000.0) as i16; 2]
            })
            .collect();
        Audio::decode("accord", wav(&f, RATE)).unwrap()
    }

    /// Dix secondes de musique, et une voix posée à trois secondes.
    fn film() -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 14.0;
        for (key, a, at) in [(90, chord(14.0), 0.0), (91, voice(), 4.0)] {
            let mut s = Sound::new(key + 10, key, &a, at);
            (s.start, s.fade_out) = (at, 0.0);
            p.sounds.push(s);
            p.audios.insert(key, Arc::new(a));
        }
        p.sounds[0].under = Some(0.2);
        p
    }

    #[test]
    fn a_voice_is_found_and_a_chord_is_not() {
        let said = gather(voice().said().to_vec());
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0][1] - said[0][0] > 2.5, "{said:?}");
        let quiet = Audio::decode("voice", include_bytes!("../tests/voix/anglais.ogg").to_vec()).unwrap();
        let long: f64 = quiet.said().iter().map(|s| s[1] - s[0]).sum();
        assert!(long > 2.5, "{:?}", quiet.said());
        assert!(chord(6.0).said().is_empty() && Audio::made(Vec::new()).said().is_empty());
        assert!(Audio::made(vec![[0; 2]; 96_000]).said().is_empty());
    }

    #[test]
    fn the_music_steps_back_while_someone_speaks() {
        let mut p = film();
        let (spans, late) = p.spoken(true);
        assert!(!late && spans.len() == 1 && spans[0][0] >= 4.0, "{spans:?}");
        let c = p.ducking(&p.sounds[0], true).unwrap();
        let mid = (spans[0][0] + spans[0][1]) / 2.0;
        assert_eq!((c.at(0.0), c.at(spans[0][0]), c.at(mid), c.at(13.9)), (1.0, 0.2, 0.2, 1.0));
        // Elle suit la voix qu'on déplace, et ne baisse plus quand elle se tait.
        p.sounds[1].start = 6.0;
        assert!((p.spoken(true).0[0][0] - spans[0][0] - 2.0).abs() < 1e-9);
        p.sounds[1].muted = true;
        assert!(p.spoken(true).0.is_empty() && p.ducking(&p.sounds[0], true).is_none());
        // Ce qu'on entend vraiment, une fois la voix retirée du mélange.
        p.sounds[1].muted = false;
        p.sounds[1].volume = 0.0001.into();
        let level = |p: &Project, at: f64| {
            let mut out = vec![[0.0; 2]; 4800];
            Mix::new(p).read((at * RATE as f64) as u64, &mut out);
            out.iter().fold(0.0f32, |m, v| m.max(v[0].abs()))
        };
        let part = level(&p, mid + 2.0) / level(&p, 1.0);
        assert!((part - 0.2).abs() < 0.02, "{part}");
        // Pendant qu'on travaille, l'écoute se fait à côté, puis donne la même chose.
        while p.spoken(false).1 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(p.spoken(false).0, p.spoken(true).0);
        assert!(Mix::ready(&p) == Mix::new(&p));
    }

    #[test]
    fn the_automatic_dip_becomes_key_images() {
        let mut p = film();
        p.sounds[0].start = 1.0;
        p.sounds[0].volume = 0.5.into();
        let c = p.ducking(&p.sounds[0], true).unwrap();
        assert!(p.settle_ducking(100) && !p.settle_ducking(100));
        let s = &p.sounds[0];
        assert!(s.under.is_none() && s.volume.keys.len() == 4, "{:?}", s.volume);
        for t in [1.0, 3.9, 4.5, 8.0, 12.0] {
            assert!((s.volume.at(t - 1.0) - 0.5 * c.at(t)).abs() < 1e-4, "{t}");
        }
    }

    #[test]
    fn a_loop_repeats_its_voice() {
        let mut out = Vec::new();
        lay([[1.0, 2.0]].into_iter(), 0.0, 0.5, Some(3.0), [10.0, 18.0], &mut out);
        assert_eq!(out, [[10.5, 11.5], [13.5, 14.5], [16.5, 17.5]]);
        out.clear();
        lay([[1.0, 2.0], [5.0, 6.0]].into_iter(), 1.5, 0.0, None, [0.0, 3.0], &mut out);
        assert_eq!(out, [[0.0, 0.5]]);
    }
}
