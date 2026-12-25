//! Lecture du son. La carte son vit sur son propre fil : absente, occupée ou débranchée,
//! elle ne peut ni bloquer l'interface ni empêcher le logiciel de démarrer.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use motion_core::audio::{Frame, Mix, RATE, Sound};
use motion_core::Project;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Au-delà de cet écart avec l'image, le son se recale.
const DRIFT: f64 = 0.05;
/// Fondu très court à chaque départ, arrêt ou saut : sans lui, on entendrait un claquement.
const SMOOTH: usize = 256;
/// Sans lecture pendant ce temps, on rend la carte son.
const IDLE: Duration = Duration::from_secs(120);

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
    trouble: Mutex<Option<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Player {
    shared: Arc<Shared>,
    tx: Sender<Msg>,
    mix: Arc<Mix>,
    /// Ce qui a servi à préparer `mix`.
    made: (Vec<Sound>, f64),
    since: Option<Instant>,
    told: bool,
}

impl Player {
    pub fn new() -> Player {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let (s, t) = (shared.clone(), tx.clone());
        std::thread::spawn(move || device(&s, &t, &rx));
        Player { shared, tx, mix: Default::default(), made: (Vec::new(), 0.0), since: None, told: false }
    }

    /// À appeler à chaque image de l'interface. `play` : instant de départ et temps de la vidéo.
    /// Renvoie un message la première fois que le son ne peut pas être joué.
    pub fn update(&mut self, p: &Project, play: Option<(Instant, f64)>) -> Option<String> {
        let d = p.duration();
        if self.made.0 != p.sounds || self.made.1 != d {
            let was = self.mix.is_silent();
            self.mix = Arc::new(Mix::new(p));
            self.made = (p.sounds.clone(), d);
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
        (play.is_some() && !std::mem::replace(&mut self.told, true)).then_some(e)
    }
}

fn device(shared: &Arc<Shared>, tx: &Sender<Msg>, rx: &Receiver<Msg>) {
    let mut stream = None;
    loop {
        match rx.recv_timeout(IDLE) {
            Ok(Msg::Open) if stream.is_some() => {}
            Ok(m) => {
                stream = None;
                if matches!(m, Msg::Lost) {
                    // Un casque qu'on débranche : le système met un instant à choisir une autre sortie.
                    std::thread::sleep(Duration::from_millis(400));
                }
                match open(shared, tx) {
                    Ok(s) => stream = Some(s),
                    Err(e) => *lock(&shared.trouble) = Some(e),
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if lock(&shared.cue).is_none() {
                    stream = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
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
    dev.build_output_stream(
        conf,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            let late = t.playback.checked_duration_since(t.callback).unwrap_or_default();
            buf.resize(out.len() / n, [0.0; 2]);
            let cue = lock(&shared.cue).clone();
            r.fill(cue.as_ref(), Instant::now() + late.min(Duration::from_secs(1)), &mut buf);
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
            if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                _ = tx.send(Msg::Lost);
            }
        },
        None,
    )
}

/// Calcule les échantillons envoyés à la carte son, à sa propre cadence.
struct Renderer {
    /// Échantillons du mélange par échantillon joué.
    step: f64,
    now: Option<(Arc<Mix>, f64)>,
    raw: Vec<Frame>,
}

impl Renderer {
    fn new(rate: u32) -> Renderer {
        Renderer { step: RATE as f64 / rate.max(1) as f64, now: None, raw: Vec::new() }
    }

    /// `heard` : instant où le premier échantillon de `out` sortira des haut-parleurs.
    fn fill(&mut self, cue: Option<&Cue>, heard: Instant, out: &mut [Frame]) {
        out.fill([0.0; 2]);
        let old = self.now.take();
        let new = cue.map(|c| {
            let ahead = heard.saturating_duration_since(c.since).as_secs_f64();
            let want = ((c.from + ahead) * RATE as f64).round();
            let pos = match &old {
                Some((_, p)) if (p - want).abs() < DRIFT * RATE as f64 => *p,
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
    use motion_core::audio::{Audio, wav};
    use motion_core::Aspect;

    /// Une note tenue pendant quatre secondes.
    fn note() -> Project {
        let mut p = Project::blank(Aspect::Wide);
        let pcm: Vec<[i16; 2]> = (0..RATE as usize * 4)
            .map(|i| [((i as f64 / RATE as f64 * 300.0 * std::f64::consts::TAU).sin() * 16_000.0) as i16; 2])
            .collect();
        let a = Audio::decode("note", wav(&pcm, RATE)).unwrap();
        let (id, key) = (p.new_id(), p.new_id());
        p.sounds.push(Sound::new(id, key, &a, 0.0));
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
    fn a_silent_project_never_wakes_the_sound_card() {
        let mut pl = Player::new();
        let (tx, rx) = channel();
        pl.tx = tx;
        let p = Project::blank(Aspect::Wide);
        assert!(pl.update(&p, Some((Instant::now(), 0.0))).is_none());
        assert!(rx.try_recv().is_err());
        assert!(lock(&pl.shared.cue).is_none());
        pl.update(&note(), Some((Instant::now(), 0.0)));
        assert!(rx.try_recv().is_ok());
        assert!(lock(&pl.shared.cue).is_some());
    }
}
