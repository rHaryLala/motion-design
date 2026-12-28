//! Lecture du son. La carte son vit sur son propre fil : absente, occupée ou débranchée,
//! elle ne peut ni bloquer l'interface ni empêcher le logiciel de démarrer.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use motion_core::audio::{Audio, Frame, Mix, RATE};
use motion_core::Project;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Au-delà de cet écart avec l'image, le son se recale.
const DRIFT: f64 = 0.05;
/// Fondu très court à chaque départ, arrêt ou saut : sans lui, on entendrait un claquement.
const SMOOTH: usize = 256;
/// Sans lecture pendant ce temps, on rend la carte son.
const IDLE: Duration = Duration::from_secs(120);
/// Une carte son qui marche demande la suite sans arrêt. Muette aussi longtemps, elle est à rouvrir.
const MUTE: Duration = Duration::from_millis(1500);
/// On regarde si elle marche encore à ce rythme.
const WATCH: Duration = Duration::from_millis(500);

/// Ce qui doit s'entendre : l'instant `from` de la vidéo a été affiché à `since`.
#[derive(Clone)]
struct Cue {
    mix: Arc<Mix>,
    since: Instant,
    from: f64,
}

enum Msg {
    Open,
    Lost,
}

#[derive(Default)]
struct Shared {
    cue: Mutex<Option<Cue>>,
    /// Son écouté seul, et son numéro : le même, relancé, repart du début.
    solo: Mutex<Option<(u64, Arc<Mix>)>>,
    /// Quand le dernier son écouté seul est sorti des haut-parleurs, et son numéro.
    heard: Mutex<Option<(u64, Instant)>>,
    trouble: Mutex<Option<String>>,
    /// Avance chaque fois que la carte son demande la suite.
    pulse: AtomicU64,
}

impl Shared {
    fn wanted(&self) -> bool {
        lock(&self.cue).is_some() || lock(&self.solo).is_some()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Player {
    shared: Arc<Shared>,
    tx: Sender<Msg>,
    mix: Arc<Mix>,
    since: Option<Instant>,
    told: bool,
    /// Nombre de sons écoutés seuls.
    solos: u64,
    waiting: bool,
}

impl Player {
    pub fn new() -> Player {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let (s, t) = (shared.clone(), tx.clone());
        std::thread::spawn(move || device(&s, &rx, || open(&s, &t)));
        Player { shared, tx, mix: Default::default(), since: None, told: false, solos: 0, waiting: false }
    }

    /// À appeler à chaque image de l'interface. `play` : instant de départ et temps de la vidéo.
    /// `raw` : fichier dont on écoute l'original, sans ses améliorations.
    /// Renvoie un message la première fois que le son ne peut pas être joué.
    pub fn update(&mut self, p: &Project, raw: Option<u64>, play: Option<(Instant, f64)>) -> Option<String> {
        let mix = Mix::preview(p, raw);
        if mix != *self.mix {
            let was = self.mix.is_silent();
            self.mix = Arc::new(mix);
            if was && !self.mix.is_silent() {
                // Ouverte d'avance, la carte son est prête dès la première lecture.
                _ = self.tx.send(Msg::Open);
            }
        }
        let play = play.filter(|_| !self.mix.is_silent());
        if play.is_some() && play.map(|p| p.0) != self.since {
            _ = self.tx.send(Msg::Open);
        }
        self.since = play.map(|p| p.0);
        *lock(&self.shared.cue) = play.map(|(since, from)| Cue { mix: self.mix.clone(), since, from });
        let e = lock(&self.shared.trouble).take()?;
        let wanted = play.is_some() || std::mem::take(&mut self.waiting);
        (wanted && !std::mem::replace(&mut self.told, true)).then_some(e)
    }

    /// Fait entendre un son tout de suite, par-dessus la lecture s'il y en a une.
    pub fn listen(&mut self, a: Arc<Audio>) {
        self.solos += 1;
        self.waiting = true;
        *lock(&self.shared.solo) = Some((self.solos, Arc::new(Mix::solo(a))));
        _ = self.tx.send(Msg::Open);
    }

    /// Instant où le son lancé par `listen` a vraiment commencé à s'entendre.
    pub fn heard(&self) -> Option<Instant> {
        lock(&self.shared.heard).filter(|h| h.0 == self.solos).map(|h| h.1)
    }

    /// Ouvre la carte son d'avance : le prochain son part aussitôt.
    pub fn wake(&self) {
        _ = self.tx.send(Msg::Open);
    }

    pub fn hush(&mut self) {
        *lock(&self.shared.solo) = None;
    }
}

/// Garde la carte son ouverte tant qu'on en a besoin. Elle peut s'arrêter sans prévenir (veille, casque, pilote) :
/// on la rouvre alors, au lieu de rester muet jusqu'au prochain démarrage du logiciel.
fn device<S>(shared: &Shared, rx: &Receiver<Msg>, mut open: impl FnMut() -> Result<S, String>) {
    let mut stream = None;
    let (mut used, mut pulse, mut alive) = (Instant::now(), 0, Instant::now());
    loop {
        let m = match rx.recv_timeout(WATCH) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let now = shared.pulse.load(Relaxed);
        if now != pulse {
            (pulse, alive) = (now, Instant::now());
        }
        let wanted = shared.wanted();
        if wanted || m.is_some() {
            used = Instant::now();
        }
        let silent = alive.elapsed() > MUTE;
        let again = match m {
            Some(Msg::Lost) => true,
            Some(Msg::Open) => stream.is_none() || silent,
            None => wanted && silent,
        };
        if again {
            drop(stream.take());
            if matches!(m, Some(Msg::Lost)) {
                // Un casque qu'on débranche : le système met un instant à choisir une autre sortie.
                std::thread::sleep(Duration::from_millis(400));
            }
            // Les autres demandes disaient la même chose.
            while rx.try_recv().is_ok() {}
            match open() {
                Ok(s) => stream = Some(s),
                Err(e) => *lock(&shared.trouble) = Some(e),
            }
            alive = Instant::now();
        } else if used.elapsed() > IDLE {
            stream = None;
        }
    }
}

fn open(shared: &Arc<Shared>, tx: &Sender<Msg>) -> Result<cpal::Stream, String> {
    let bad = |e: cpal::Error| {
        format!("Le son ne peut pas être joué sur cet ordinateur ({e}). La vidéo exportée l'aura quand même.")
    };
    let none = "Aucun haut-parleur ni casque trouvé. La vidéo exportée aura quand même le son.";
    let dev = cpal::default_host().default_output_device().ok_or(none)?;
    let conf = dev.default_output_config().map_err(bad)?;
    let format = conf.sample_format();
    let conf: cpal::StreamConfig = conf.into();
    let s = match format {
        SampleFormat::I16 => build::<i16>(&dev, conf, shared, tx),
        SampleFormat::I32 => build::<i32>(&dev, conf, shared, tx),
        SampleFormat::U16 => build::<u16>(&dev, conf, shared, tx),
        SampleFormat::U8 => build::<u8>(&dev, conf, shared, tx),
        _ => build::<f32>(&dev, conf, shared, tx),
    }
    .map_err(bad)?;
    s.play().map_err(bad)?;
    Ok(s)
}

fn build<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    conf: cpal::StreamConfig,
    shared: &Arc<Shared>,
    tx: &Sender<Msg>,
) -> Result<cpal::Stream, cpal::Error> {
    let (shared, tx) = (shared.clone(), tx.clone());
    let n = conf.channels.max(1) as usize;
    let mut r = Renderer::new(conf.sample_rate);
    let mut buf: Vec<Frame> = Vec::new();
    let mut ear = Ear::new(conf.sample_rate);
    dev.build_output_stream(
        conf,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            shared.pulse.fetch_add(1, Relaxed);
            let t = info.timestamp();
            let late = t.playback.checked_duration_since(t.callback).unwrap_or_default();
            buf.resize(out.len() / n, [0.0; 2]);
            let cue = lock(&shared.cue).clone();
            let heard = Instant::now() + late.min(Duration::from_secs(1));
            // Une erreur ici arrêterait le son pour de bon : ce petit bout reste muet, et la suite s'entend.
            let play = || {
                r.fill(cue.as_ref(), heard, &mut buf);
                ear.add(lock(&shared.solo).clone(), heard, &mut buf);
            };
            if catch_unwind(AssertUnwindSafe(play)).is_err() {
                buf.resize(out.len() / n, [0.0; 2]);
                buf.fill([0.0; 2]);
            }
            *lock(&shared.heard) = ear.now.as_ref().map(|(n, c)| (*n, c.since));
            for (o, f) in out.chunks_mut(n).zip(&buf) {
                for (c, v) in o.iter_mut().enumerate() {
                    *v = T::from_sample(match c {
                        0 if n == 1 => (f[0] + f[1]) / 2.0,
                        0 | 1 => f[c],
                        _ => 0.0,
                    });
                }
            }
        },
        move |e| {
            use cpal::ErrorKind::*;
            // Tout le reste arrête la carte son, même ce que le système explique mal.
            if !matches!(e.kind(), Xrun | DeviceChanged | RealtimeDenied) {
                _ = tx.send(Msg::Lost);
            }
        },
        None,
    )
}

/// Le son écouté seul. Il commence au premier échantillon joué : le temps d'ouvrir la carte son ne le coupe pas.
struct Ear {
    r: Renderer,
    now: Option<(u64, Cue)>,
    buf: Vec<Frame>,
}

impl Ear {
    fn new(rate: u32) -> Ear {
        Ear { r: Renderer::new(rate), now: None, buf: Vec::new() }
    }

    fn add(&mut self, solo: Option<(u64, Arc<Mix>)>, heard: Instant, out: &mut [Frame]) {
        if solo.as_ref().map(|s| s.0) != self.now.as_ref().map(|n| n.0) {
            self.now = solo.map(|(n, mix)| (n, Cue { mix, since: heard, from: 0.0 }));
            self.r.restart = true;
        }
        self.buf.resize(out.len(), [0.0; 2]);
        self.r.fill(self.now.as_ref().map(|n| &n.1), heard, &mut self.buf);
        for (o, s) in out.iter_mut().zip(&self.buf) {
            (o[0], o[1]) = ((o[0] + s[0]).clamp(-1.0, 1.0), (o[1] + s[1]).clamp(-1.0, 1.0));
        }
    }
}

/// Calcule les échantillons envoyés à la carte son, à sa propre cadence.
struct Renderer {
    /// Échantillons du mélange par échantillon joué.
    step: f64,
    now: Option<(Arc<Mix>, f64)>,
    raw: Vec<Frame>,
    /// Le prochain son part de son début, même si le précédent venait à peine de commencer.
    restart: bool,
}

impl Renderer {
    fn new(rate: u32) -> Renderer {
        Renderer { step: RATE as f64 / rate.max(1) as f64, now: None, raw: Vec::new(), restart: false }
    }

    /// `heard` : instant où le premier échantillon de `out` sortira des haut-parleurs.
    fn fill(&mut self, cue: Option<&Cue>, heard: Instant, out: &mut [Frame]) {
        out.fill([0.0; 2]);
        let old = self.now.take();
        let restart = std::mem::take(&mut self.restart);
        let new = cue.map(|c| {
            let ahead = heard.saturating_duration_since(c.since).as_secs_f64();
            let want = ((c.from + ahead) * RATE as f64).round();
            let pos = match &old {
                Some((_, p)) if !restart && (p - want).abs() < DRIFT * RATE as f64 => *p,
                _ => want,
            };
            (c.mix.clone(), pos)
        });
        let same = match (&old, &new) {
            (Some(a), Some(b)) => Arc::ptr_eq(&a.0, &b.0) && a.1 == b.1,
            (a, b) => a.is_none() && b.is_none(),
        };
        // Passage de l'ancien son au nouveau sans claquement.
        let k = |i: usize| if same { 1.0 } else { ((i + 1) as f32 / SMOOTH as f32).min(1.0) };
        if let Some((mix, pos)) = old.filter(|_| !same) {
            let n = out.len().min(SMOOTH);
            self.add(&mix, pos, &mut out[..n], |i| 1.0 - k(i));
        }
        if let Some((mix, pos)) = new {
            self.add(&mix, pos, out, k);
            self.now = Some((mix, pos + out.len() as f64 * self.step));
        }
    }

    fn add(&mut self, mix: &Mix, pos: f64, out: &mut [Frame], gain: impl Fn(usize) -> f32) {
        let exact = self.step == 1.0;
        // Un échantillon avant et deux après, pour l'interpolation.
        let first = (pos.floor() as u64).saturating_sub(!exact as u64);
        self.raw.resize((out.len() as f64 * self.step).ceil() as usize + 4, [0.0; 2]);
        mix.read(first, &mut self.raw);
        for (i, d) in out.iter_mut().enumerate() {
            let s = if exact {
                self.raw[i]
            } else {
                let x = pos + i as f64 * self.step - first as f64;
                cubic(&self.raw, x)
            };
            let g = gain(i);
            (d[0], d[1]) = (d[0] + s[0] * g, d[1] + s[1] * g);
        }
    }
}

/// Interpolation d'Hermite entre les deux échantillons voisins de `x`.
fn cubic(s: &[Frame], x: f64) -> Frame {
    let (i, f) = (x.floor() as usize, (x - x.floor()) as f32);
    let at = |k: usize| s[k.min(s.len() - 1)];
    let (a, b, c, d) = (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2));
    std::array::from_fn(|k| {
        let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
        let (m, n) = ((c - a) / 2.0, (d - b) / 2.0);
        let (p, q) = (2.0 * (b - c) + m + n, 3.0 * (c - b) - 2.0 * m - n);
        ((p * f + q) * f + m) * f + b
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::audio::wav;
    use motion_core::Aspect;

    /// Une note tenue pendant quatre secondes.
    fn note() -> Project {
        let mut p = Project::blank(Aspect::Wide);
        let pcm: Vec<[i16; 2]> = (0..RATE as usize * 4)
            .map(|i| [((i as f64 / RATE as f64 * 300.0 * std::f64::consts::TAU).sin() * 16_000.0) as i16; 2])
            .collect();
        let a = Audio::decode("note", wav(&pcm, RATE)).unwrap();
        let (id, key) = (p.new_id(), p.new_id());
        p.sounds.push(motion_core::audio::Sound::new(id, key, &a, 0.0));
        p.audios.insert(key, Arc::new(a));
        p
    }

    fn cue(p: &Project, since: Instant, from: f64) -> Cue {
        Cue { mix: Arc::new(Mix::new(p)), since, from }
    }

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    fn jump(v: &[Frame]) -> f32 {
        v.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn playback_matches_the_export_sample_for_sample() {
        let (p, t) = (note(), Instant::now());
        let c = cue(&p, t, 1.0);
        let mut r = Renderer::new(RATE);
        let mut heard = Vec::new();
        for i in 0..20 {
            let mut b = vec![[0.0; 2]; 480];
            // L'horloge du système et celle de la carte ne battent jamais exactement ensemble.
            r.fill(Some(&c), t + ms(i * 10) + Duration::from_micros(i * 137 % 900), &mut b);
            heard.extend(b);
        }
        let mut want = vec![[0.0; 2]; heard.len()];
        c.mix.read(RATE as u64, &mut want);
        assert!(heard[SMOOTH..] == want[SMOOTH..]);
    }

    #[test]
    fn sound_catches_up_with_the_picture_after_a_hiccup() {
        let (p, t) = (note(), Instant::now());
        let c = cue(&p, t, 0.0);
        let mut r = Renderer::new(RATE);
        let mut b = vec![[0.0; 2]; 480];
        r.fill(Some(&c), t, &mut b);
        // Un petit écart est ignoré, un grand est corrigé.
        r.fill(Some(&c), t + ms(30), &mut b);
        assert_eq!(r.now.as_ref().unwrap().1, 960.0);
        r.fill(Some(&c), t + ms(500), &mut b);
        assert_eq!(r.now.as_ref().unwrap().1, 24_480.0);
    }

    #[test]
    fn starting_stopping_and_jumping_never_click() {
        let (p, t) = (note(), Instant::now());
        let mut r = Renderer::new(RATE);
        let mut all = Vec::new();
        let (a, b) = (cue(&p, t, 1.0008), cue(&p, t, 2.4003));
        for c in [None, Some(&a), Some(&a), Some(&b), Some(&b), None, None] {
            let mut out = vec![[0.0; 2]; 480];
            let n = all.len() as u64 / 48;
            r.fill(c, t + ms(n), &mut out);
            all.extend(out);
        }
        // Pente maximale de la note elle-même : environ 0,02 par échantillon.
        assert!(jump(&all) < 0.03, "{}", jump(&all));
        assert!(all[..480].iter().chain(&all[all.len() - 480..]).all(|f| *f == [0.0; 2]));
    }

    #[test]
    fn a_card_at_another_rate_plays_the_same_note() {
        let (p, t) = (note(), Instant::now());
        let c = cue(&p, t, 1.0);
        let mut r = Renderer::new(44_100);
        let mut heard = Vec::new();
        for i in 0..50u64 {
            let mut b = vec![[0.0; 2]; 441];
            r.fill(Some(&c), t + ms(i * 10), &mut b);
            heard.extend(b);
        }
        let worst = (SMOOTH..heard.len())
            .map(|i| {
                let x = 1.0 + i as f64 / 44_100.0;
                let want = (x * 300.0 * std::f64::consts::TAU).sin() * 16_000.0 / 32_767.0;
                (heard[i][0] as f64 - want).abs()
            })
            .fold(0.0, f64::max);
        assert!(worst < 1e-3, "{worst}");
    }

    #[test]
    fn a_sound_heard_alone_starts_at_its_beginning_and_restarts_on_a_second_click() {
        let p = note();
        let a = p.audios.values().next().unwrap().clone();
        let mix = Arc::new(Mix::solo(a));
        let t = Instant::now();
        let mut e = Ear::new(RATE);
        let mut want = vec![[0.0; 2]; 960];
        mix.read(0, &mut want);
        // La carte son met une demi-seconde à s'ouvrir.
        let mut heard = vec![[0.0; 2]; 960];
        e.add(Some((1, mix.clone())), t + ms(500), &mut heard);
        assert!(heard[SMOOTH..] == want[SMOOTH..]);
        e.add(Some((1, mix.clone())), t + ms(520), &mut heard);
        assert_eq!(e.r.now.as_ref().unwrap().1, 1920.0);
        e.add(Some((2, mix.clone())), t + ms(540), &mut heard);
        assert_eq!(e.r.now.as_ref().unwrap().1, 960.0);
        // Il s'ajoute à la lecture, puis se tait sans claquer.
        let mut out = vec![[0.25; 2]; 960];
        e.add(None, t + ms(560), &mut out);
        assert!(out[SMOOTH..].iter().all(|f| *f == [0.25; 2]));
    }

    #[test]
    fn listening_without_a_sound_card_tells_it_once_and_never_blocks() {
        let mut pl = Player::new();
        let (tx, _rx) = channel();
        pl.tx = tx;
        let a = note().audios.values().next().unwrap().clone();
        let p = Project::blank(Aspect::Wide);
        pl.listen(a.clone());
        *lock(&pl.shared.trouble) = Some("Aucun haut-parleur".into());
        assert!(pl.update(&p, None, None).is_some());
        pl.listen(a);
        *lock(&pl.shared.trouble) = Some("Aucun haut-parleur".into());
        assert!(pl.update(&p, None, None).is_none());
    }

    #[test]
    fn a_sound_card_that_stops_is_opened_again() {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let opened = Arc::new(AtomicU64::new(0));
        let (s, o) = (shared.clone(), opened.clone());
        let t = std::thread::spawn(move || {
            device(&s, &rx, || {
                o.fetch_add(1, Relaxed);
                Ok(())
            })
        });
        // Au temps réel, pas au nombre de tours : une machine chargée dort bien plus que demandé.
        let play = |ms: u64, beats: bool| {
            let since = Instant::now();
            while since.elapsed() < Duration::from_millis(ms) {
                shared.pulse.fetch_add(beats as u64, Relaxed);
                std::thread::sleep(Duration::from_millis(20));
            }
            opened.load(Relaxed)
        };
        let until = |n: u64| {
            let since = Instant::now();
            while opened.load(Relaxed) < n {
                assert!(since.elapsed() < Duration::from_secs(20), "la carte n'est pas rouverte");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        tx.send(Msg::Open).unwrap();
        *lock(&shared.cue) = Some(cue(&note(), Instant::now(), 0.0));
        // Elle marche : on n'y touche pas, même si on relance la lecture.
        until(1);
        assert_eq!(play(1800, true), 1);
        tx.send(Msg::Open).unwrap();
        assert_eq!(play(300, true), 1);
        // Elle s'arrête sans rien dire pendant la lecture.
        until(2);
        // À l'arrêt, personne n'attend de son ; la lecture suivante la rouvre aussitôt.
        *lock(&shared.cue) = None;
        let n = play(200, false);
        assert_eq!(play(2300, false), n);
        tx.send(Msg::Open).unwrap();
        until(n + 1);
        // Débranchée : les demandes accumulées n'en font qu'une.
        let n = play(200, false);
        tx.send(Msg::Lost).unwrap();
        tx.send(Msg::Lost).unwrap();
        assert_eq!(play(900, true), n + 1);
        drop(tx);
        t.join().unwrap();
    }

    #[test]
    fn a_silent_project_never_wakes_the_sound_card() {
        let mut pl = Player::new();
        let (tx, rx) = channel();
        pl.tx = tx;
        let p = Project::blank(Aspect::Wide);
        assert!(pl.update(&p, None, Some((Instant::now(), 0.0))).is_none());
        assert!(rx.try_recv().is_err());
        assert!(lock(&pl.shared.cue).is_none());
        pl.update(&note(), None, Some((Instant::now(), 0.0)));
        assert!(rx.try_recv().is_ok());
        assert!(lock(&pl.shared.cue).is_some());
    }
}
