//! Les modèles qu'on se fait : une partie d'un montage mise de côté, puis reposée dans d'autres.

use crate::captions::Source;
use crate::cue::Hook;
use crate::model::{Asset, Layer, Project};
use crate::{Aspect, follow};
use std::collections::BTreeSet;
use std::sync::Arc;

fn owner(h: Hook) -> u64 {
    match h {
        Hook::Enter(id) | Hook::Exit(id) | Hook::Scene(id) => id,
    }
}

impl Project {
    /// Ces clips seuls, comptés depuis le premier, avec leurs bruitages et les fichiers dont ils ont besoin. Rien s'il
    /// n'y a là aucun calque.
    pub fn part_of_film(&self, ids: &[u64]) -> Option<Project> {
        let mut p = self.clone().unrolled();
        let mine = |l: &Layer| ids.contains(&l.id);
        // Ce qu'il suivait ne vient pas avec lui : il reste là où on le voit.
        let free: Vec<_> = p.scenes[0]
            .layers
            .iter()
            .filter(|l| mine(l) && l.follow.as_ref().is_some_and(|f| !ids.contains(&f.on)))
            .filter_map(|l| Some((l.id, follow::anchor(&p, l, l.rest_time() - l.start)?)))
            .collect();
        p.scenes[0].layers.retain(mine);
        for (id, at) in free {
            p.scenes[0].layer_mut(id)?.unhook(at);
        }
        let first = p.scenes[0].layers.iter().map(|l| l.start).reduce(f64::min)?;
        p.scenes[0].layers.iter_mut().for_each(|l| (l.start, l.end) = (l.start - first, l.end - first));
        let own: BTreeSet<u64> = p.every().iter().map(|l| l.id).collect();
        p.sounds.retain(|s| ids.contains(&s.id) || s.cue.and_then(|c| c.on).is_some_and(|h| own.contains(&owner(h))));
        for s in &mut p.sounds {
            s.start = (s.start - first).max(0.0);
            if let Some(c) = &mut s.cue {
                c.on = c.on.filter(|h| own.contains(&owner(*h)));
            }
        }
        if let Some(t) = &mut p.captions {
            t.items.retain(|c| ids.contains(&c.id));
            for c in t.items.iter_mut().filter(|c| c.of.is_none()) {
                c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]).for_each(|v| *v = (*v - first).max(0.0));
            }
        }
        p.waived.clear();
        p.drop_unused_assets();
        if p.captions.as_ref().is_some_and(|t| t.items.is_empty()) {
            p.captions = None;
        }
        p.fit_length();
        p.place_cues();
        p.tidy_links();
        Some(p)
    }

    /// Pose un modèle qu'on s'est fait, comme [`Project::lay`], avec tous ses sons, musique comprise.
    pub fn lay_own(&mut self, other: Project, t: f64) -> Vec<u64> {
        let mut other = other;
        other.unroll();
        let free: Vec<_> = other.sounds.extract_if(.., |s| s.cue.is_none_or(|c| c.on.is_none())).collect();
        // Une voix et ses sous-titres vont ensemble : ils changent de numéro en même temps.
        let mut voices = Vec::new();
        for mut s in free {
            let Some(a) = other.audios.get(&s.audio).cloned() else { continue };
            let (id, old) = (self.new_id(), s.audio);
            (s.id, s.start, s.audio) = (id, s.start + t, self.keep_audio(a));
            if let Some(c) = other.care.get(&old) {
                self.care.entry(s.audio).or_insert(*c);
            }
            voices.push((old, s.audio));
            self.sounds.push(s);
        }
        let mut said = Vec::new();
        if let Some(track) = &mut other.captions {
            said = track.items.extract_if(.., |c| matches!(c.of, Some(Source::Sound(_)))).collect();
        }
        let look = other.captions.as_ref().map(|t| (t.look.clone(), t.arranged));
        let known = self.captions.is_some();
        let ids = self.lay(other, t, false);
        said.retain_mut(|c| match &mut c.of {
            Some(Source::Sound(id)) => voices.iter().find(|v| v.0 == *id).map(|v| *id = v.1).is_some(),
            _ => false,
        });
        for c in &mut said {
            c.id = self.new_id();
        }
        if let (false, Some(track)) = (said.is_empty(), self.captions.as_mut()) {
            if let (false, Some((look, arranged))) = (known, look) {
                (track.look, track.arranged) = (look, arranged);
            }
            track.items.extend(said);
        }
        ids
    }

    /// Le même, sans ses sons et avec de petites images : de quoi dessiner sa vignette sans garder ses photos en mémoire.
    pub fn light(mut self) -> Project {
        const MOST: u32 = 560;
        for a in self.assets.values_mut() {
            *a = Arc::new(a.small(MOST));
        }
        self.sounds.clear();
        self.audios.clear();
        self.care.clear();
        self
    }

    /// Le format dont celui-ci est le plus proche.
    pub fn aspect(&self) -> Aspect {
        match self.width as f32 / self.height as f32 {
            r if r > 1.2 => Aspect::Wide,
            r if r < 0.85 => Aspect::Tall,
            _ => Aspect::Square,
        }
    }
}

impl Asset {
    /// La même image, pas beaucoup plus grande que `most` pixels de côté, avec le sujet déjà reconnu. Elle n'a plus de
    /// fichier : elle se montre, elle ne s'enregistre pas.
    pub fn small(&self, most: u32) -> Asset {
        let side = self.image.width().max(self.image.height()) as f32;
        let a = Asset::plain(self.level(most as f32 / side).clone());
        a.know_mask(self);
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Audio;
    use crate::{Cue, Fill, Kind, Sound, TextProps, templates, vec2};

    fn text(p: &mut Project, s: &str, a: f64, b: f64) -> u64 {
        let id = p.new_id();
        let mut l = Layer::new(id, s, Kind::Text(TextProps::new(s, "Inter", 700, 60.0)), a, b);
        (l.pos, l.track) = (vec2(400.0, 900.0).into(), Some(p.scenes[0].layers.len() as u8));
        p.scenes[0].layers.push(l);
        p.fit_length();
        id
    }

    fn beep(secs: f64) -> Arc<Audio> {
        let frame = |i: usize| [(((i as f32) * 0.05).sin() * 9000.0) as i16; 2];
        let w = crate::audio::wav(&(0..(secs * 48000.0) as usize).map(frame).collect::<Vec<_>>(), 48000);
        Arc::new(Audio::decode("bip.wav", w).unwrap())
    }

    fn sound(p: &mut Project, at: f64, on: Option<Hook>) -> u64 {
        let a = beep(0.5);
        let audio = p.keep_audio(a.clone());
        let id = p.new_id();
        let mut s = Sound::new(id, audio, &a, at);
        s.cue = on.map(|h| Cue { hit: 0.0, on: Some(h), nudge: 0.0, from: 0.0, to: 0.5 });
        p.sounds.push(s);
        p.place_cues();
        id
    }

    #[test]
    fn what_is_chosen_leaves_alone_and_starts_at_zero() {
        let mut p = Project::fresh(Aspect::Wide);
        let far = text(&mut p, "Ailleurs", 0.0, 3.0);
        let a = text(&mut p, "Nom", 12.0, 16.0);
        let b = text(&mut p, "Fonction", 12.5, 16.0);
        p.link(&[a, b]);
        sound(&mut p, 0.0, Some(Hook::Enter(far)));
        let hit = sound(&mut p, 12.0, Some(Hook::Enter(a)));
        sound(&mut p, 1.0, None);
        let q = p.part_of_film(&[a, b]).unwrap();
        let of = |id| q.layer(id).map(|l| (l.start, l.end));
        assert_eq!((of(far), of(a), of(b)), (None, Some((0.0, 4.0)), Some((0.5, 4.0))));
        assert_eq!(q.sounds.iter().map(|s| s.id).collect::<Vec<_>>(), [hit]);
        assert_eq!((q.audios.len(), q.duration(), q.linked(a).len()), (1, 4.0, 2));
        // Le montage d'origine n'a pas bougé, et une liste vide ne donne rien.
        assert_eq!(p.layer(a).unwrap().start, 12.0);
        assert!(p.part_of_film(&[]).is_none());
    }

    #[test]
    fn it_survives_its_file_and_comes_back_with_its_sounds() {
        let mut p = Project::fresh(Aspect::Wide);
        let a = text(&mut p, "Bienvenue", 2.0, 6.0);
        let hit = sound(&mut p, 2.0, Some(Hook::Enter(a)));
        let music = sound(&mut p, 3.0, None);
        let q = p.part_of_film(&[a, hit, music]).unwrap();
        let q = Project::from_json(&q.to_json().unwrap()).unwrap();
        let mut film = Project::fresh(Aspect::Wide);
        text(&mut film, "Déjà là", 0.0, 20.0);
        let ids = film.lay_own(q, 10.0);
        let l = film.layer(ids[0]).unwrap();
        assert_eq!((ids.len(), l.start, l.end, l.track), (1, 10.0, 14.0, Some(1)));
        assert_eq!(film.sounds.len(), 2);
        assert!(film.sounds.iter().any(|s| s.cue.is_none() && (s.start - 11.0).abs() < 1e-6));
        assert!(film.sounds.iter().any(|s| s.cue.is_some_and(|c| c.on == Some(Hook::Enter(ids[0])))));
        assert!(film.sounds.iter().all(|s| film.audios.contains_key(&s.audio)));
    }

    #[test]
    fn each_format_keeps_its_own_touch() {
        let mut p = Project::fresh(Aspect::Wide);
        let a = text(&mut p, "Nom", 1.0, 5.0);
        p.turn(1080, 1920);
        p.scenes[0].layer_mut(a).unwrap().pos = vec2(333.0, 1234.0).into();
        p.turn(1920, 1080);
        let q = p.part_of_film(&[a]).unwrap();
        let mut film = Project::fresh(Aspect::Tall);
        let id = film.lay_own(q, 0.0)[0];
        assert_eq!(film.layer(id).unwrap().pos.v, vec2(333.0, 1234.0));
    }

    #[test]
    fn colour_styles_come_along() {
        let mut p = Project::fresh(Aspect::Wide);
        let a = text(&mut p, "Teinté", 0.0, 3.0);
        let c = crate::grade::Cube::read("un", "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        let id = p.keep_lut(c);
        let mut g = crate::grade::Grade::default();
        g.steps.push(crate::grade::Step::new("Style"));
        g.steps.last_mut().unwrap().recipe.lut = Some(crate::grade::Lut { id, force: 1.0 });
        p.scenes[0].layer_mut(a).unwrap().kind = Kind::Adjust(g.into());
        let q = p.part_of_film(&[a]).unwrap();
        assert!(q.luts.contains_key(&id));
        let mut film = Project::fresh(Aspect::Wide);
        film.lay_own(q, 0.0);
        assert!(film.luts.contains_key(&id));
    }

    #[test]
    fn whole_templates_can_be_kept_and_laid_again() {
        for t in templates::ALL {
            let p = t.make(Aspect::Wide).unrolled();
            let all: Vec<u64> = p.layers().map(|l| l.id).chain(p.sounds.iter().map(|s| s.id)).collect();
            let q = p.part_of_film(&all).unwrap();
            assert_eq!((q.layers().count(), q.sounds.len()), (p.layers().count(), p.sounds.len()), "{}", t.name);
            let mut film = Project::fresh(Aspect::Tall);
            film.lay_own(q, 0.0);
            assert_eq!(film.sounds.len(), p.sounds.len(), "{}", t.name);
            assert!((film.duration() - p.duration()).abs() < 0.3, "{}", t.name);
        }
    }

    #[test]
    fn a_light_one_weighs_little_and_looks_the_same() {
        let p = templates::ALL.iter().find(|t| t.name == "Question d'ouverture").unwrap().make(Aspect::Wide);
        let q = p.clone().light();
        assert!(q.assets.values().all(|a| a.image.width().max(a.image.height()) <= 1120));
        assert!(q.sounds.is_empty() && q.layers().count() == p.layers().count());
    }

    #[test]
    fn a_plain_background_is_enough() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].background = Fill::solid(crate::Color::hex(0x123456));
        let p = p.unrolled();
        let id = p.layers().next().unwrap().id;
        assert!(p.part_of_film(&[id]).is_some());
    }
}
