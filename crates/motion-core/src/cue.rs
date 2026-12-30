//! Bruitages accrochés : leur moment fort tombe quand un calque arrive ou part, ou au milieu d'une transition,
//! et y reste quand la vidéo change.

use crate::Within;
use crate::audio::{Audio, MIN_SOUND, MUSIC, RATE, Sound, to_i16, wav};
use crate::model::{Kind, Layer, Project, TransitionKind};
use crate::presets::{Motion, Unit};
use crate::sfx::Sfx;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

/// Ce qu'un bruitage accompagne.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hook {
    /// L'arrivée d'un calque.
    Enter(u64),
    /// Son départ.
    Exit(u64),
    /// La transition qui suit une scène.
    Scene(u64),
}

impl Hook {
    /// Le calque qu'elle désigne.
    pub fn layer(self) -> Option<u64> {
        match self {
            Hook::Enter(id) | Hook::Exit(id) => Some(id),
            Hook::Scene(_) => None,
        }
    }

    /// La même attache sur une copie, d'après les paires (ancien, nouveau).
    pub fn moved(self, pairs: &[(u64, u64)]) -> Option<Hook> {
        let new = |id: u64| pairs.iter().find(|p| p.0 == id).map(|p| p.1);
        match self {
            Hook::Enter(id) => new(id).map(Hook::Enter),
            Hook::Exit(id) => new(id).map(Hook::Exit),
            Hook::Scene(id) => new(id).map(Hook::Scene),
        }
    }
}

/// Ce qui fait d'un son un bruitage. `start`, `offset` et `len` du son en découlent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    /// Moment fort, en secondes dans le fichier.
    pub hit: f64,
    /// Sans attache, le bruitage reste où on l'a posé.
    pub on: Option<Hook>,
    /// Décalage voulu par rapport à ce qu'il accompagne.
    #[serde(default)]
    pub nudge: f64,
    /// Partie du fichier qu'on garde.
    pub from: f64,
    pub to: f64,
}

/// Décalage le plus grand, dans un sens ou dans l'autre.
pub const NUDGE: f64 = 5.0;

impl Cue {
    pub(crate) fn sane(mut self) -> Cue {
        let ok = |v: f64, lo: f64, hi: f64| if v.is_finite() { v.within(lo, hi) } else { lo.max(0.0) };
        self.from = ok(self.from, 0.0, 36_000.0);
        self.to = ok(self.to, self.from + MIN_SOUND, 36_001.0);
        self.hit = ok(self.hit, 0.0, 36_000.0);
        self.nudge = ok(self.nudge, -NUDGE, NUDGE);
        self
    }
}

impl Sound {
    /// Un bruitage libre, dont le moment fort `hit` tombe à l'instant `at` de la vidéo.
    pub fn cue(id: u64, audio: u64, a: &Audio, hit: f64, at: f64) -> Sound {
        let mut s = Sound::new(id, audio, a, 0.0);
        s.fade_out = 0.0;
        s.cue = Some(Cue { hit, on: None, nudge: 0.0, from: 0.0, to: s.len });
        s.strike(at);
        s
    }

    /// Instant de la vidéo où tombe son moment fort.
    pub fn struck(&self) -> Option<f64> {
        self.cue.map(|c| self.start - self.offset + c.hit)
    }

    /// Fait tomber son moment fort à l'instant `t`. Trop long pour le temps qui précède, il commence en cours de
    /// route : c'est ce moment qui compte.
    pub fn strike(&mut self, t: f64) {
        let Some(c) = self.cue else { return };
        self.offset = c.from.max(c.hit - t).min(c.to - MIN_SOUND).max(0.0);
        self.start = (t - c.hit + self.offset).max(0.0);
        self.len = (c.to - self.offset).max(MIN_SOUND);
    }

    /// Retient la partie du fichier entendue maintenant. Le bruitage ne bouge pas.
    pub(crate) fn keep_part(&mut self) {
        let (from, to) = (self.offset, self.offset + self.len);
        if let Some(c) = &mut self.cue {
            let hit = c.hit.within(from, to);
            c.nudge += hit - c.hit;
            (c.hit, c.from, c.to) = (hit, from, to);
        }
    }

    /// Pendant qu'on tire un bord : retient la partie gardée, sans toucher au moment fort.
    pub fn trimmed(&mut self) {
        let Some(c) = &mut self.cue else { return };
        // Un début sauté faute de place n'est pas une coupe.
        let from = if self.offset > c.from && self.start <= 0.0 { c.from } else { self.offset };
        (c.from, c.to) = (from, (self.offset + self.len).max(from + MIN_SOUND));
    }

    /// Une fois le bord lâché : si le moment fort est coupé, il est cherché dans ce qui reste.
    pub fn recut(&mut self, a: &Audio) {
        let Some(c) = &mut self.cue else { return };
        if (c.from..=c.to).contains(&c.hit) {
            return;
        }
        c.hit = a.strong(c.from, c.to);
        // Attaché, le morceau gardé tombe juste à son tour. Libre, il reste où il est.
        if c.on.is_some() {
            c.nudge = 0.0;
        }
    }
}

impl Audio {
    /// Moment fort entre deux instants du fichier : l'attaque la plus nette près du passage le plus fort, ou ce
    /// passage quand le son y monte peu à peu. Une musique n'en a pas : c'est son début.
    pub fn strong(&self, from: f64, to: f64) -> f64 {
        const STEP: usize = RATE as usize / 200;
        let at = |t: f64| ((t.max(0.0) * RATE as f64) as usize).min(self.pcm.len());
        let (a, b) = (at(from), at(to));
        if to - from > MUSIC || b <= a {
            return from.max(0.0);
        }
        let force = |c: &[[i16; 2]]| {
            let sum: f64 = c.iter().flatten().map(|v| (*v as f64).powi(2)).sum();
            (sum / c.len() as f64).sqrt()
        };
        let env: Vec<f64> = self.pcm[a..b].chunks(STEP).map(force).collect();
        // Le plus fort, sur 20 ms.
        let around = |i: usize| env[i..(i + 4).min(env.len())].iter().sum::<f64>();
        let Some(top) = (0..env.len()).max_by(|i, j| around(*i).total_cmp(&around(*j)).then(j.cmp(i))) else { return from };
        let peak = around(top) / 4.0;
        let sharp = |i: &usize| {
            let before = env[i.saturating_sub(4)..*i].iter().fold(if *i < 4 { 0.0 } else { f64::MAX }, |m, v| v.min(m));
            env[*i] >= peak * 0.5 && before <= env[*i] * 0.3
        };
        // L'attaque précède le sommet de peu, ou d'un grave tenu qui n'a pas faibli entre les deux.
        let held = (0..top).rev().take_while(|i| env[*i] >= peak * 0.4).last().unwrap_or(top);
        let hit = (top.saturating_sub(50).min(held)..=top).find(sharp).unwrap_or(top);
        from.max(0.0) + (hit * STEP) as f64 / RATE as f64
    }
}

/// Un bruitage du logiciel, prêt à poser, et son moment fort. Gardé tant que quelqu'un s'en sert : les 320 à la
/// fois tiendraient une place folle en mémoire.
pub fn ready(s: Sfx) -> (Arc<Audio>, f64) {
    static MADE: Mutex<BTreeMap<&str, (Weak<Audio>, f64)>> = Mutex::new(BTreeMap::new());
    let known = || MADE.lock().unwrap().get(s.label()).and_then(|(a, hit)| Some((a.upgrade()?, *hit)));
    known().unwrap_or_else(|| {
        let t = s.render();
        let pcm: Vec<[i16; 2]> = to_i16(&t.frames).collect();
        let a = Arc::new(Audio::decode(s.label(), wav(&pcm, RATE)).expect("bruitage du logiciel"));
        // Préparé deux fois en même temps, il ne doit compter que pour un.
        let mut made = MADE.lock().unwrap();
        let first = made.get(s.label()).and_then(|(a, _)| a.upgrade());
        let a = first.unwrap_or(a);
        made.insert(s.label(), (Arc::downgrade(&a), t.hit));
        (a, t.hit)
    })
}

/// Éléments animés l'un après l'autre.
fn parts(l: &Layer, m: &Motion) -> usize {
    let Kind::Text(t) = &l.kind else { return 1 };
    match m.unit {
        Unit::Whole => 1,
        Unit::Line => t.text.lines().count(),
        Unit::Word => crate::text::words(&t.text).len(),
        Unit::Letter => t.text.chars().filter(|c| !c.is_whitespace()).count(),
    }
}

/// Instant de la scène où l'œil voit arriver un calque.
pub fn arrives(l: &Layer) -> f64 {
    if let Kind::Pass(t) = &l.kind {
        return l.start + l.len() * t.kind.strike();
    }
    if let Some((t, _)) = l.speech() {
        return l.start + t.said(0).max(0.0) as f64;
    }
    l.start + l.enter.as_ref().map_or(0.0, |m| (m.delay + m.lands(parts(l, m))) as f64)
}

/// Instant de la scène où il part, au plus tard avec elle.
pub fn leaves(l: &Layer, scene: f64) -> f64 {
    let end = l.end.min(scene);
    let Some(m) = &l.exit else { return end };
    let n = parts(l, m);
    let own = m.dur * if n > 1 { 1.0 - m.stagger.clamp(0.0, 0.98) } else { 1.0 };
    (l.end - (m.dur - own + m.lands(n)) as f64).within(l.start.min(end), end)
}

impl Project {
    /// Un calque et sa partie. Dans un bloc, il est rendu à sa place dans le temps de la scène.
    fn owner(&self, layer: u64) -> Option<(usize, Cow<'_, Layer>)> {
        let here = self.parts().find_map(|(i, s)| Some((i, Cow::Borrowed(s.layer(layer)?))));
        here.or_else(|| {
            let i = self.part_of(self.block_of(layer)?)?;
            let all = self.part(i).spread().into_owned();
            Some((i, Cow::Owned(all.into_iter().find(|l| l.id == layer)?)))
        })
    }

    /// Instant de la vidéo que désigne une attache, si ce qu'elle accompagne existe encore.
    pub fn moment(&self, h: Hook) -> Option<f64> {
        match h {
            Hook::Enter(id) | Hook::Exit(id) => {
                let (i, l) = self.owner(id)?;
                let long = self.part(i).duration;
                let t = if h == Hook::Enter(id) { arrives(&l).min(long) } else { leaves(&l, l.held.map_or(long, |h| h.to.min(long))) };
                Some(self.scene_start(i) + t)
            }
            Hook::Scene(id) => {
                let i = self.scenes.iter().position(|s| s.id == id)?;
                let t = &self.scenes[i].transition;
                let left = if t.kind == TransitionKind::Cut { 0.0 } else { t.dur as f64 * (1.0 - t.kind.strike()) };
                Some(self.scene_start(i) + (self.scenes[i].duration - left).max(0.0))
            }
        }
    }

    /// Remet chaque bruitage attaché à sa place, et retire ceux dont le calque ou la scène n'existe plus.
    pub fn place_cues(&mut self) {
        let mut sounds = std::mem::take(&mut self.sounds);
        sounds.retain_mut(|s| {
            let Some((h, nudge)) = s.cue.and_then(|c| Some((c.on?, c.nudge))) else { return true };
            let Some(t) = self.moment(h) else { return false };
            s.strike((t + nudge).max(0.0));
            true
        });
        self.sounds = sounds;
    }

    /// Vrai quand un bruitage se tait parce que ce qu'il accompagne ne se voit pas.
    pub fn unheard(&self, s: &Sound) -> bool {
        match s.cue.and_then(|c| c.on) {
            None => false,
            Some(Hook::Scene(id)) => self.scenes.last().is_some_and(|s| s.id == id),
            Some(Hook::Enter(id) | Hook::Exit(id)) => {
                self.owner(id).is_none_or(|(i, l)| {
                    // Rogné hors de son bloc, un calque n'arrive jamais.
                    let out = |h: crate::block::Held| arrives(&l) < h.from - 0.05 || arrives(&l) >= h.to;
                    !l.visible || arrives(&l) >= self.part(i).duration || l.held.is_some_and(out)
                })
            }
        }
    }

    /// Recopie les bruitages attachés à d'anciens calques ou scènes sur leurs copies.
    pub fn copy_cues(&mut self, pairs: &[(u64, u64)]) {
        let mut more = Vec::new();
        for s in &self.sounds {
            let Some(c) = s.cue else { continue };
            let on = c.on.and_then(|h| h.moved(pairs));
            if on.is_some() {
                more.push(Sound { cue: Some(Cue { on, ..c }), ..s.clone() });
            }
        }
        for mut s in more {
            s.id = self.new_id();
            self.sounds.push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Mix;
    use crate::model::{Aspect, Fill, Scene, TextProps, Transition};
    use crate::presets::Preset;
    use crate::{Beat, Color};

    /// Deux scènes de 4 s, un titre dans chacune.
    fn project() -> (Project, u64, u64) {
        let mut p = Project::blank(Aspect::Wide);
        let mut ids = Vec::new();
        p.scenes.clear();
        for name in ["a", "b"] {
            let (id, lid) = (p.new_id(), p.new_id());
            let mut s = Scene::new(id, name, 4.0, Fill::solid(Color::WHITE));
            let mut l = Layer::new(lid, name, Kind::Text(TextProps::new("Titre", "Inter", 700, 90.0)), 1.0, 4.0);
            l.enter = Some(Motion::new(Preset::Slide, 0.5).delay(0.4));
            s.layers.push(l);
            p.scenes.push(s);
            ids.push(lid);
        }
        (p, ids[0], ids[1])
    }

    fn put(p: &mut Project, s: Sfx, on: Option<Hook>, at: f64) -> u64 {
        let (a, hit) = ready(s);
        let (id, key) = (p.new_id(), p.new_id());
        let mut x = Sound::cue(id, key, &a, hit, at);
        x.cue.as_mut().unwrap().on = on;
        p.audios.insert(key, a);
        p.sounds.push(x);
        p.place_cues();
        id
    }

    fn struck(p: &Project, id: u64) -> f64 {
        p.sounds.iter().find(|s| s.id == id).unwrap().struck().unwrap()
    }

    #[test]
    fn an_attached_sound_strikes_when_its_layer_arrives_and_follows_it() {
        let (mut p, _, b) = project();
        let id = put(&mut p, Sfx::Impact, Some(Hook::Enter(b)), 0.0);
        // 4 s de scène, 1 s de barre, 0,4 s d'attente, et le glissement est là pour l'œil après 0,2 s.
        assert!((struck(&p, id) - 5.6).abs() < 1e-6, "{}", struck(&p, id));
        p.scenes[0].set_duration(6.0);
        p.scenes[1].layers[0].start = 2.0;
        p.place_cues();
        assert!((struck(&p, id) - 8.6).abs() < 1e-6);
        p.scenes.swap(0, 1);
        p.sounds[0].cue.as_mut().unwrap().nudge = -0.25;
        p.place_cues();
        assert!((struck(&p, id) - 2.35).abs() < 1e-6);
        let before = p.sounds.clone();
        p.place_cues();
        assert_eq!(p.sounds, before);
    }

    #[test]
    fn a_long_rise_starts_midway_so_its_peak_stays_on_time() {
        let (mut p, a, _) = project();
        let id = put(&mut p, Sfx::LongRiser, Some(Hook::Enter(a)), 0.0);
        let s = p.sounds[0].clone();
        assert_eq!(s.start, 0.0);
        let peak = s.cue.unwrap().hit;
        assert!(peak > 3.0 && (s.offset - (peak - 1.6)).abs() < 1e-6 && (struck(&p, id) - 1.6).abs() < 1e-6);
        // Le titre arrive plus tard : le début du son revient.
        p.scenes[0].set_duration(9.0);
        p.scenes[0].layers[0].start = 5.0;
        p.place_cues();
        let s = &p.sounds[0];
        assert!(s.offset == 0.0 && (s.start - (5.6 - peak)).abs() < 1e-6 && (s.len - s.cue.unwrap().to).abs() < 1e-9);
    }

    #[test]
    fn a_transition_sound_strikes_in_the_middle_of_the_change() {
        let (mut p, ..) = project();
        let on = Hook::Scene(p.scenes[0].id);
        p.scenes[0].transition = Transition { kind: TransitionKind::Fade, dur: 0.6, ..Default::default() };
        let id = put(&mut p, Sfx::Whoosh, Some(on), 0.0);
        assert!((struck(&p, id) - 3.7).abs() < 1e-6);
        p.scenes[0].transition.kind = TransitionKind::Cut;
        p.place_cues();
        assert!((struck(&p, id) - 4.0).abs() < 1e-6 && !p.unheard(&p.sounds[0]));
        // Plus rien ne suit cette scène : il n'y a plus de transition à entendre.
        p.scenes.swap(0, 1);
        p.place_cues();
        assert!(p.unheard(&p.sounds[0]) && Mix::new(&p).is_silent());
    }

    #[test]
    fn a_sound_falls_on_the_strong_moment_of_a_new_transition() {
        use crate::model::Transition;
        let (mut p, ..) = project();
        let on = Hook::Scene(p.scenes[0].id);
        let id = put(&mut p, Sfx::Pop, Some(on), 0.0);
        let mut at = |k: TransitionKind| {
            p.scenes[0].transition = Transition { dur: 1.0, ..Transition::of(k) };
            p.place_cues();
            struck(&p, id)
        };
        assert!((at(TransitionKind::Fire) - 3.5).abs() < 1e-6);
        // Un pop-up s'entend quand le sujet surgit, bien avant la coupe.
        assert!((at(TransitionKind::Popup) - 3.13).abs() < 1e-6);
        // En calque, sur une coupe à deux secondes.
        p.scenes[0].layers.push(Layer::new(90, "Feu", Kind::Pass(Transition::of(TransitionKind::Fire)), 1.4, 2.6));
        let id = put(&mut p, Sfx::Fire, Some(Hook::Enter(90)), 0.0);
        assert!((struck(&p, id) - 2.0).abs() < 1e-6, "{}", struck(&p, id));
    }

    #[test]
    fn a_departure_sound_stays_inside_a_shortened_scene() {
        let (mut p, a, _) = project();
        p.scenes[0].layers[0].exit = Some(Motion::new(Preset::Slide, 0.5));
        let id = put(&mut p, Sfx::Whip, Some(Hook::Exit(a)), 0.0);
        assert!((struck(&p, id) - 3.8).abs() < 1e-6, "{}", struck(&p, id));
        p.scenes[0].duration = 3.0;
        p.place_cues();
        assert!((struck(&p, id) - 3.0).abs() < 1e-6);
    }

    #[test]
    fn a_hidden_layer_is_silent_and_a_deleted_one_takes_its_sound_away() {
        let (mut p, a, _) = project();
        put(&mut p, Sfx::Click, Some(Hook::Enter(a)), 0.0);
        let free = put(&mut p, Sfx::Click, None, 2.0);
        p.sounds[1].muted = true;
        assert!(!Mix::new(&p).is_silent());
        p.scenes[0].layers[0].visible = false;
        assert!(Mix::new(&p).is_silent());
        p.scenes[0].layers.clear();
        p.place_cues();
        assert_eq!(p.sounds.iter().map(|s| s.id).collect::<Vec<_>>(), [free]);
        assert!((struck(&p, free) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn aligning_on_the_beat_moves_the_sound_with_its_title() {
        let (mut p, a, _) = project();
        let id = put(&mut p, Sfx::Metal, Some(Hook::Enter(a)), 0.0);
        let pcm = vec![[3_000i16; 2]; 8_000 * 20];
        let music = Audio::decode("musique", wav(&pcm, 8_000)).unwrap();
        let (sid, key) = (p.new_id(), p.new_id());
        let mut s = Sound::new(sid, key, &music, 0.0);
        s.beat = Some(Beat { bpm: 60.0, first: 0.2 });
        p.audios.insert(key, Arc::new(music));
        p.sounds.push(s);
        // Même avec un tempo, un bruitage ne mène jamais la vidéo.
        p.sounds[0].beat = Some(Beat { bpm: 100.0, first: 0.0 });
        assert_eq!(p.music().unwrap().id, sid);
        // Un passage a le sien, qui tombe au milieu de la transition.
        p.scenes[0].transition = Transition { kind: TransitionKind::Whip, dur: 0.6, ..Default::default() };
        let on = Hook::Scene(p.scenes[0].id);
        let swish = put(&mut p, Sfx::Whoosh, Some(on), 0.0);
        assert!(p.sync(sid).unwrap());
        // Le coup, à 1,6 s, va sur le temps à 1,2 s. Le milieu du passage, à 3,7 s, sur celui à 4,2 s.
        assert!((struck(&p, id) - 1.2).abs() < 1e-3, "{}", struck(&p, id));
        let t = struck(&p, swish);
        assert!((t - 0.2 - (t - 0.2).round()).abs() < 1e-3, "{t}");
        assert!(!p.sync(sid).unwrap());
        // Un titre qui arrive dès le début de sa scène attend le temps suivant plutôt que d'être coupé.
        p.scenes[0].layers[0].start = 0.0;
        p.scenes[0].layers[0].enter.as_mut().unwrap().delay = 0.0;
        p.sync(sid).unwrap();
        assert!((struck(&p, id) - 0.2).abs() < 1e-3 || (struck(&p, id) - 1.2).abs() < 1e-3, "{}", struck(&p, id));
    }

    #[test]
    fn sounds_are_saved_with_their_attachment_and_old_projects_have_none() {
        let (mut p, a, _) = project();
        put(&mut p, Sfx::Pop, Some(Hook::Enter(a)), 0.0);
        p.sounds[0].cue.as_mut().unwrap().nudge = 0.1;
        p.place_cues();
        let text = p.to_json().unwrap();
        let q = Project::from_json(&text).unwrap();
        assert_eq!(q.sounds, p.sounds);
        // Un son ordinaire s'écrit comme avant.
        p.sounds[0].cue = None;
        assert!(!p.to_json().unwrap().contains("\"cue\""));
        // Un fichier abîmé ne casse rien.
        let broken = text.replace("\"nudge\":0.1", "\"nudge\":1e300").replace("\"from\":0.0", "\"from\":-4.0");
        let q = Project::from_json(&broken).unwrap();
        assert!(q.sounds[0].start.is_finite() && q.sounds[0].cue.unwrap().from == 0.0);
    }

    #[test]
    fn a_copied_scene_brings_its_sounds() {
        let (mut p, a, _) = project();
        put(&mut p, Sfx::Pop, Some(Hook::Enter(a)), 0.0);
        let on = Hook::Scene(p.scenes[0].id);
        put(&mut p, Sfx::Whoosh, Some(on), 0.0);
        let s = p.clone_scene(0);
        p.scenes.insert(1, s);
        p.place_cues();
        assert_eq!(p.sounds.len(), 4);
        assert!((p.sounds[2].struck().unwrap() - p.sounds[0].struck().unwrap() - 4.0).abs() < 1e-6);
        assert_eq!(p.sounds[3].cue.unwrap().on, Some(Hook::Scene(p.scenes[1].id)));
    }

    #[test]
    fn the_strong_moment_of_any_file_is_found() {
        let mut far = Vec::new();
        let sharp: Vec<Sfx> = Sfx::all().filter(|s| ["Souffles", "Chocs", "Cinéma", "Pops"].contains(&s.group())).collect();
        for s in sharp {
            let t = s.render();
            // Le même son dans un fichier qui commence par un silence, comme beaucoup de sons du commerce.
            let lead = vec![[0i16; 2]; RATE as usize / 3];
            let pcm: Vec<[i16; 2]> = lead.into_iter().chain(to_i16(&t.frames)).collect();
            let a = Audio::decode("x", wav(&pcm, RATE)).unwrap();
            let d = a.strong(0.0, a.duration()) - t.hit - 1.0 / 3.0;
            if d.abs() > 0.045 {
                far.push(format!("{} {d:+.3}", s.label()));
            }
        }
        // Deux longs coups de cinéma gagnent en force après leur attaque : seuls ceux-là peuvent s'écarter.
        assert!(far.len() <= 2, "{far:?}");
    }

    #[test]
    fn a_long_file_counts_from_its_start_and_silence_is_harmless() {
        let long = Audio::made(vec![[900; 2]; RATE as usize * 12]);
        assert_eq!(long.strong(0.0, 12.0), 0.0);
        assert_eq!(long.strong(1.0, 12.0), 1.0);
        let mute = Audio::made(vec![[0; 2]; 4_800]);
        assert!((0.0..=0.1).contains(&mute.strong(0.0, 0.1)));
        assert_eq!(Audio::made(Vec::new()).strong(0.0, 0.1), 0.0);
    }

    #[test]
    fn cutting_keeps_both_halves_in_place_and_trimming_finds_a_new_strong_moment() {
        // Deux coups dans le même fichier : à 0,5 s, puis à 1,5 s, moins fort.
        let hit = |t: f64, at: f64, k: f64| if t < at { 0.0 } else { k * (-(t - at) * 12.0).exp() * (t * 900.0).sin() };
        let pcm: Vec<[i16; 2]> = (0..RATE * 2)
            .map(|i| i as f64 / RATE as f64)
            .map(|t| [((hit(t, 0.5, 0.8) + hit(t, 1.5, 0.5)) * 30_000.0) as i16; 2])
            .collect();
        let a = Audio::made(pcm);
        assert!((a.strong(0.0, 2.0) - 0.5).abs() < 0.02 && (a.strong(1.0, 2.0) - 1.5).abs() < 0.02);
        let (mut p, t, _) = project();
        let mut s = Sound::cue(70, 71, &a, a.strong(0.0, 2.0), 0.0);
        s.cue.as_mut().unwrap().on = Some(Hook::Enter(t));
        p.sounds.push(s);
        p.audios.insert(71, Arc::new(a));
        p.place_cues();
        assert!((p.sounds[0].start - 1.1).abs() < 0.02);
        // Coupé en deux, chaque morceau reste où il était ; seul le premier suit encore le titre.
        let mut whole = p.sounds[0].clone();
        let b = whole.split(2.0, 72, 2.0).unwrap();
        assert!(b.cue.unwrap().on.is_none() && (b.start - 2.0).abs() < 1e-9);
        p.sounds.push(b);
        p.sounds[0] = whole.clone();
        p.place_cues();
        assert!((p.sounds[0].start - whole.start).abs() < 1e-9 && (p.sounds[0].end() - 2.0).abs() < 1e-6);
        // On ne garde que la fin : c'est le second coup qui tombe sur le titre.
        p.sounds.pop();
        let mut s = Sound::cue(70, 71, &p.audios[&71], 0.5, 1.5);
        s.cue.as_mut().unwrap().on = Some(Hook::Enter(t));
        s.trim_start(s.start + 1.0, 2.0);
        s.trimmed();
        s.recut(&p.audios[&71]);
        p.sounds[0] = s;
        p.place_cues();
        assert!((p.sounds[0].start - 1.1).abs() < 0.02, "{:?}", p.sounds[0]);
        assert!((p.sounds[0].offset - 1.0).abs() < 1e-6);
    }
}
