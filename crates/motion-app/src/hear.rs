//! Écouter des voix en arrière-plan, pendant qu'on continue de travailler, et en faire des sous-titres.

use crate::app::App;
use crate::ui::library::Tab;
use eframe::egui::Context;
use motion_core::listen::{self, Heard, Job};
use motion_core::{Audio, Kind, Script, Source, Video};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Où prendre la voix. Le son d'une vidéo se lit à part, ce qui peut demander un moment.
pub enum Voice {
    Sound(Arc<Audio>),
    Film(Arc<Video>),
}

type Words = Result<(Vec<Heard>, Script), String>;

/// Une écoute en cours. L'abandonner l'arrête.
pub struct Hearing {
    job: Arc<Job>,
    words: Receiver<Words>,
}

impl Hearing {
    pub fn start(voice: Voice, span: (f64, f64), ctx: &Context) -> Hearing {
        let (tx, words) = channel();
        let job = Arc::new(Job::default());
        let (own, ctx) = (job.clone(), ctx.clone());
        std::thread::spawn(move || {
            let sound = match &voice {
                Voice::Sound(a) => Ok(a.clone()),
                Voice::Film(v) => v.sound().cloned().ok_or_else(|| match v.sound_error() {
                    Some(e) => format!("Le son de cette vidéo ne se lit pas ({e})"),
                    None => "Cette vidéo n'a pas de son".into(),
                }),
            };
            let heard = |a: Arc<Audio>| {
                let words = listen::listen(&a, span, &own)?;
                let page = Script::write(&words, &a, span);
                Ok((words, page))
            };
            _ = tx.send(sound.and_then(heard));
            ctx.request_repaint();
        });
        Hearing { job, words }
    }

    /// Part déjà écoutée, de 0 à 1.
    pub fn progress(&self) -> f32 {
        self.job.progress()
    }

    /// Les mots, une fois l'écoute finie.
    pub fn done(&self) -> Option<Words> {
        match self.words.try_recv() {
            Ok(w) => Some(w),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("L'écoute s'est arrêtée toute seule. Réessaie.".into())),
        }
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.job.cancel();
    }
}

/// Une voix du projet qu'on peut sous-titrer.
#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub of: Source,
    pub name: String,
    /// Un son qui a un rythme est sans doute une musique.
    pub music: bool,
    /// Elle a déjà ses sous-titres.
    pub done: bool,
}

/// Ce qu'on fait des mots entendus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Captions,
    /// La page des paroles, pour monter la vidéo par son texte.
    Words,
}

/// Les voix qu'on est en train d'écouter.
pub struct Listening {
    goal: Goal,
    pub now: Speaker,
    rest: Vec<Speaker>,
    ear: Hearing,
    written: usize,
}

impl Listening {
    pub fn progress(&self) -> f32 {
        self.ear.progress()
    }
}

impl App {
    /// Les voix du projet, les musiques en dernier.
    pub fn speakers(&self) -> Vec<Speaker> {
        let p = &self.doc.project;
        let one = |of: Source| {
            let (name, music) = match of {
                Source::Video(id) => {
                    let v = p.videos.get(&id).filter(|v| v.has_sound())?;
                    let shows = |k: &Kind| matches!(k, Kind::Image(i) if i.asset == id && i.video.is_some());
                    let l = p.every().into_iter().find(|l| shows(&l.kind));
                    (l.map_or(v.name.clone(), |l| l.name.clone()), false)
                }
                Source::Sound(id) => {
                    let s = p.sounds.iter().find(|s| s.audio == id && s.cue.is_none())?;
                    (s.name.clone(), !s.voice && !p.audios[&id].is_filmed() && p.beat_of(s).is_some())
                }
            };
            let done = p.captions.as_ref().is_some_and(|t| t.items.iter().any(|c| c.of == Some(of)));
            Some(Speaker { of, name, music, done })
        };
        let mut out: Vec<Speaker> = p.voices().into_iter().filter_map(one).collect();
        out.sort_by_key(|s| s.music);
        out
    }

    /// Écoute ces voix l'une après l'autre et écrit leurs sous-titres.
    pub fn write_captions(&mut self, list: Vec<Speaker>) {
        self.outside();
        self.listening = None;
        self.next_voice(list, 0, Goal::Captions);
    }

    /// Écoute cette voix pour écrire sa page de paroles.
    pub fn write_words(&mut self, of: Source) {
        match self.speakers().into_iter().find(|s| s.of == of) {
            Some(s) => {
                self.outside();
                self.listening = None;
                self.next_voice(vec![s], 0, Goal::Words);
            }
            None => self.fail("On n'entend rien ici : il n'y a pas de voix à écouter"),
        }
    }

    /// La seule voix visée, celle d'une vidéo ou d'un son.
    pub fn caption_voice(&mut self, of: Source) {
        match self.speakers().into_iter().find(|s| s.of == of) {
            Some(s) => self.write_captions(vec![s]),
            None => self.fail("On n'entend rien ici : il n'y a pas de voix à écouter"),
        }
    }

    fn next_voice(&mut self, mut rest: Vec<Speaker>, mut written: usize, goal: Goal) {
        while !rest.is_empty() {
            let now = rest.remove(0);
            // Déjà écoutée pour ses paroles : ses sous-titres s'écrivent tout de suite.
            if goal == Goal::Captions && !now.done && let Some(s) = self.doc.project.whole_script(now.of).cloned() {
                written += self.write_down(&now, &s.words(), written == 0);
                continue;
            }
            let p = &self.doc.project;
            let voice = match now.of {
                Source::Video(id) => p.videos.get(&id).cloned().map(Voice::Film),
                Source::Sound(id) => p.audios.get(&id).cloned().map(Voice::Sound),
            };
            // La voix a pu être retirée pendant qu'on écoutait les autres.
            if let (Some(v), Some(span)) = (voice, p.voice_span(now.of)) {
                let ear = Hearing::start(v, span, &self.ctx);
                self.listening = Some(Listening { goal, now, rest, ear, written });
                return;
            }
        }
        if written > 0 {
            let s = if written > 1 { "s" } else { "" };
            self.say(format!("{written} sous-titre{s} écrit{s}. Clique sur un texte pour le corriger."));
        }
    }

    pub fn stop_listening(&mut self) {
        if self.listening.take().is_some() {
            self.say("Écoute arrêtée");
        }
    }

    /// Range les mots de la voix qu'on vient de finir d'écouter.
    pub fn hear(&mut self) {
        // Un bloc est ouvert : les sous-titres sont ceux de la vidéo, ils attendent qu'on y revienne.
        if self.doc.inside() {
            return;
        }
        let Some(words) = self.listening.as_ref().and_then(|l| l.ear.done()) else { return };
        let Some(Listening { goal, now, rest, written, .. }) = self.listening.take() else { return };
        let (words, page) = match words {
            Ok(w) => w,
            Err(e) => return self.fail(e),
        };
        let mut n = 0;
        if self.doc.project.voices().contains(&now.of) {
            if words.is_empty() {
                self.fail(format!("Personne ne parle dans « {} », ou le bruit couvre la voix", now.name));
            } else {
                self.doc.learn(now.of, page);
                if goal == Goal::Captions {
                    n = self.write_down(&now, &words, written == 0);
                }
            }
        }
        if n > 0 || !rest.is_empty() {
            self.next_voice(rest, written + n, goal);
        }
    }

    /// Fait des sous-titres avec ces mots. `first` : les premiers qu'on écrit, l'un d'eux se montre.
    fn write_down(&mut self, now: &Speaker, words: &[Heard], first: bool) -> usize {
        self.doc.commit();
        let n = self.doc.project.caption_words(now.of, words);
        self.library.tab = Tab::Captions;
        // Les réglages du style s'ouvrent, et l'image montre déjà un sous-titre : le premier de tous ceux qu'on vient d'écrire.
        let all = self.doc.project.subtitles();
        let ours = |id: u64| self.doc.project.captions.as_ref().and_then(|t| t.get(id)).is_some_and(|c| c.of == Some(now.of));
        if let Some(s) = all.into_iter().find(|s| ours(s.id)).filter(|_| first) {
            if !self.reading() {
                self.show_caption(&s);
            }
            self.doc.pick(&s);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(h: &Hearing) -> Words {
        let from = Instant::now();
        loop {
            if let Some(w) = h.done() {
                return w;
            }
            assert!(from.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_voice_is_heard_in_the_background_and_silence_gives_nothing() {
        let ctx = Context::default();
        let at = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/voix/francais.ogg");
        let a = Arc::new(Audio::decode("voix", std::fs::read(at).unwrap()).unwrap());
        let h = Hearing::start(Voice::Sound(a.clone()), (0.0, a.duration()), &ctx);
        assert!(h.done().is_none());
        let (words, page) = wait(&h).unwrap();
        assert_eq!(page.words().len(), words.len());
        assert!(words.len() > 5 && words.iter().all(|w| w.to <= a.duration() + 0.1));
        assert!((h.progress() - 1.0).abs() < 1e-6);
        let hush = Arc::new(Audio::decode("silence", motion_core::audio::wav(&vec![[0, 0]; 24_000], 8_000)).unwrap());
        assert!(wait(&Hearing::start(Voice::Sound(hush), (0.0, 3.0), &ctx)).unwrap().0.is_empty());
    }
}
