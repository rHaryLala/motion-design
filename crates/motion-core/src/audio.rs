//! Son : lecture des fichiers, réglages d'un son posé sur la vidéo, et mélange.
//! La lecture dans l'application et l'export passent par le même `Mix` : ils sonnent pareil.

use crate::Within;
use crate::anim::Anim;
use crate::apart;
use crate::model::{ImageProps, Kind, Project, Take};
use crate::pace::Paced;
use crate::ramp::Pace;
use crate::cue::Cue;
use crate::rhythm::{Beat, Rhythm};
use crate::studio::{Care, Shelf};
use crate::talk::Said;
use crate::video::Video;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// Cadence de travail, celle de la vidéo : les sons y sont ramenés à l'ouverture.
pub const RATE: u32 = 48_000;
pub const EXTENSIONS: [&str; 10] = ["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac", "aif", "aiff"];
/// Au-delà, un son occuperait trop de mémoire. Un peu plus que la plus longue vidéo : le son d'un de ses morceaux se relit.
const MAX_MINUTES: usize = 80;
/// Échantillons résumés par une valeur de l'onde : 5 ms.
const BUCKET: usize = 240;
/// Un son plus long est une musique, plus court un bruitage.
pub const MUSIC: f64 = 10.0;

pub type Frame = [f32; 2];

/// Un fichier son décodé. Le fichier d'origine est gardé pour être rangé dans le projet.
pub struct Audio {
    pub name: String,
    pub bytes: Vec<u8>,
    pub(crate) pcm: Arc<Vec<[i16; 2]>>,
    peaks: Vec<u8>,
    pub rhythm: Rhythm,
    pub(crate) shelf: Shelf,
    pub(crate) said: Said,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Audio({}, {:.2} s)", self.name, self.duration())
    }
}

impl Audio {
    pub fn decode(name: &str, bytes: Vec<u8>) -> Result<Audio, String> {
        let bytes = Arc::new(bytes);
        let src = std::io::Cursor::new(Shared(bytes.clone()));
        let (mut pcm, _) = take(Box::new(src), None).map_err(|e| format!("Son illisible ({name}) : {e}"))?;
        if let Some((skip, keep)) = apart::window(&bytes) {
            pcm.drain(..skip.min(pcm.len()));
            pcm.resize(keep.min(pcm.len() + skip + RATE as usize), [0; 2]);
        }
        let peaks = peaks(&pcm);
        let bytes = Arc::try_unwrap(bytes).unwrap_or_else(|b| b.to_vec());
        let rhythm = Rhythm::listen(&pcm);
        Ok(Audio { name: name.into(), bytes, pcm: Arc::new(pcm), peaks, rhythm, shelf: Shelf::default(), said: Said::default() })
    }

    /// Échantillons d'un fichier déjà en 48 kHz, sans rien mesurer.
    pub(crate) fn frames_of(bytes: &'static [u8]) -> Result<Vec<Frame>, String> {
        let (raw, rate) = read(Box::new(std::io::Cursor::new(bytes)))?;
        if rate == RATE { Ok(raw) } else { Err(format!("{rate} Hz")) }
    }

    /// Son d'un fichier vidéo, calé sur ses images : il commence et finit avec elles.
    /// `shift` : décalage à ajouter aux instants du fichier.
    pub fn of_video(src: Box<dyn MediaSource>, shift: f64, duration: f64) -> Result<Audio, String> {
        let (mut pcm, start) = take(src, Some([-shift, duration - shift]))?;
        let late = ((start + shift) * RATE as f64).round() as i64;
        if late < 0 {
            pcm.drain(..(-late as usize).min(pcm.len()));
        }
        let quiet = vec![[0; 2]; late.within(0, (duration * RATE as f64) as i64) as usize];
        pcm.splice(..0, quiet);
        pcm.resize((duration * RATE as f64).round() as usize, [0; 2]);
        Ok(Audio::made(pcm))
    }

    /// Son d'un fichier dont on ne sait lire que cela.
    pub(crate) fn of_file(path: &std::path::Path) -> Result<Audio, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        Ok(Audio::made(take(Box::new(file), None)?.0))
    }

    /// Durée annoncée par un fichier son, sans le lire en entier.
    pub fn length(path: &std::path::Path) -> Option<f64> {
        let mss = MediaSourceStream::new(Box::new(std::fs::File::open(path).ok()?), MediaSourceStreamOptions::default());
        let f = symphonia::default::get_probe().probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default()).ok()?;
        let t = f.default_track(TrackType::Audio)?;
        let rate = t.codec_params.as_ref().and_then(|c| c.audio()).and_then(|a| a.sample_rate)?;
        Some(t.num_frames? as f64 / rate.max(1) as f64)
    }

    /// Une partie d'un long enregistrement, entre deux instants du fichier, prête à être rangée dans un projet.
    pub fn of_part(path: &std::path::Path, part: [f64; 2], name: &str) -> Result<Audio, String> {
        let bad = |e: String| format!("Son illisible ({name}) : {e}");
        let file = std::fs::File::open(path).map_err(|e| bad(e.to_string()))?;
        Audio::of_video(Box::new(file), -part[0], part[1] - part[0]).and_then(|a| a.kept(name)).map_err(bad)
    }

    /// Son déjà à la bonne cadence, sans nom ni fichier.
    pub(crate) fn made(pcm: Vec<[i16; 2]>) -> Audio {
        let peaks = peaks(&pcm);
        Audio { name: String::new(), bytes: Vec::new(), pcm: Arc::new(pcm), peaks, rhythm: Rhythm::default(), shelf: Shelf::default(), said: Said::default() }
    }

    /// Le même, sans nom ni fichier, sans recopier ses échantillons.
    pub(crate) fn bare(&self) -> Audio {
        let (pcm, peaks) = (self.pcm.clone(), self.peaks.clone());
        Audio { name: String::new(), bytes: Vec::new(), pcm, peaks, rhythm: Rhythm::default(), shelf: Shelf::default(), said: Said::default() }
    }

    pub fn duration(&self) -> f64 {
        self.pcm.len() as f64 / RATE as f64
    }

    /// Niveau le plus fort entre deux instants du fichier, de 0 à 1.
    pub fn peak(&self, a: f64, b: f64) -> f32 {
        let at = |t: f64| (t.max(0.0) * RATE as f64) as usize / BUCKET;
        let (a, n) = (at(a), self.peaks.len());
        if a >= n {
            return 0.0;
        }
        let b = at(b).within(a, n - 1);
        *self.peaks[a..=b].iter().max().unwrap() as f32 / 255.0
    }
}

fn peaks(pcm: &[[i16; 2]]) -> Vec<u8> {
    let peak = |c: &[[i16; 2]]| {
        let m = c.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0);
        (m.min(32767) >> 7) as u8
    };
    pcm.chunks(BUCKET).map(peak).collect()
}

/// Permet à la bibliothèque de lire les octets sans les recopier.
#[derive(Clone)]
struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Décode le son au fil de la lecture, et donne chaque morceau avec sa cadence et l'instant où il commence. On peut
/// s'arrêter en route. `part` : instants du fichier qui comptent, le reste n'est pas décodé.
pub(crate) fn stream(src: Box<dyn MediaSource>, part: Option<[f64; 2]>, give: &mut dyn FnMut(&[Frame], u32, f64) -> bool) -> Result<(), String> {
    let known = |e: Error| match e {
        Error::Unsupported(_) => "ce format n'est pas pris en charge".to_string(),
        e => e.to_string(),
    };
    let mss = MediaSourceStream::new(src, MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(known)?;
    let track = format.default_track(TrackType::Audio).ok_or("aucun son dans ce fichier")?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|c| c.audio()).ok_or("format inconnu")?;
    let base = track.time_base;
    let mut dec = codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(known)?;
    let (mut rate, mut buf, mut out) = (0, Vec::new(), Vec::new());
    // Un fichier coupé net reste utilisable jusqu'à la coupure.
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let at = base.and_then(|b| b.calc_time(packet.pts)).map(|t| t.as_secs_f64());
        if let (Some([from, to]), Some(t)) = (part, at) {
            // Un décodeur s'appuie sur ce qui précède : on part un peu avant.
            if t < from - 1.0 {
                continue;
            }
            if t > to + 1.0 {
                break;
            }
        }
        match dec.decode(&packet) {
            Ok(a) => {
                let n = a.spec().channels().count();
                if rate == 0 {
                    rate = a.spec().rate();
                    if !(4_000..=768_000).contains(&rate) {
                        break;
                    }
                }
                buf.resize(a.samples_interleaved(), 0.0f32);
                a.copy_to_slice_interleaved(&mut buf);
                out.clear();
                out.extend(buf.chunks_exact(n.max(1)).map(stereo));
                if !give(&out, rate, at.unwrap_or(0.0)) {
                    return Ok(());
                }
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    Ok(())
}

/// Son décodé, à sa cadence.
fn read(src: Box<dyn MediaSource>) -> Result<(Vec<Frame>, u32), String> {
    let (mut out, mut rate) = (Vec::new(), 0);
    stream(src, None, &mut |f, r, _| {
        out.extend_from_slice(f);
        rate = r;
        true
    })?;
    if out.is_empty() { Err("aucun son dans ce fichier".into()) } else { Ok((out, rate)) }
}

/// Son décodé et ramené à notre cadence, et l'instant de son premier échantillon.
fn take(src: Box<dyn MediaSource>, part: Option<[f64; 2]>) -> Result<(Vec<[i16; 2]>, f64), String> {
    let (mut bend, mut start, mut long) = (None::<Bend>, 0.0, false);
    stream(src, part, &mut |f, rate, at| {
        let b = bend.get_or_insert_with(|| {
            start = at;
            Bend::new(rate)
        });
        b.push(f);
        long = b.seen > rate as usize * 60 * MAX_MINUTES;
        !long
    })?;
    if long {
        return Err(format!("il dure plus de {MAX_MINUTES} minutes. Passe par « Shorts automatiques », à l'accueil, pour en choisir une partie"));
    }
    let pcm = bend.map(Bend::end).unwrap_or_default();
    if pcm.is_empty() { Err("aucun son dans ce fichier".into()) } else { Ok((pcm, start)) }
}

/// Les décodeurs de la bibliothèque, et l'Opus des enregistrements d'écran et du web.
fn codecs() -> &'static CodecRegistry {
    static ALL: std::sync::OnceLock<CodecRegistry> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<symphonia_opus::OpusDecoder>();
        r
    })
}

/// Ramène n'importe quel nombre de voies à deux.
fn stereo(s: &[f32]) -> Frame {
    match s {
        [m] => [*m, *m],
        [l, r] => [*l, *r],
        // Voie centrale, puis voies arrière du 5.1.
        s => {
            let side = |i: usize| s[i] + 0.7 * s[2] + 0.7 * s.get(4 + i).copied().unwrap_or(0.0);
            [side(0) / 2.4, side(1) / 2.4]
        }
    }
}

/// Fonction de Bessel I0, pour la fenêtre de Kaiser.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / 2.0 / k as f64).powi(2);
        sum += term;
    }
    sum
}

/// Change la cadence sans repliement ni perte d'aigus audible : sinus cardinal fenêtré. Le son arrive par morceaux, et
/// le résultat est le même que d'un seul coup : un enregistrement de plusieurs heures ne remplit pas la mémoire.
struct Bend {
    rate: u32,
    up: usize,
    down: usize,
    half: usize,
    table: Vec<f32>,
    src: Vec<Frame>,
    /// Échantillons déjà oubliés au début de `src`, et tous ceux qu'on a reçus.
    gone: usize,
    seen: usize,
    out: Vec<[i16; 2]>,
}

fn quant(v: f32) -> i16 {
    (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

impl Bend {
    fn new(rate: u32) -> Bend {
        let gcd = |mut a: u32, mut b: u32| {
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let g = gcd(rate, RATE);
        let (up, down) = ((RATE / g) as usize, (rate / g) as usize);
        let cut = (RATE as f64 / rate as f64).min(1.0) * 0.95;
        let half = (24.0 / cut).ceil() as usize;
        let mut table = vec![0.0f32; if rate == RATE { 0 } else { up * half * 2 }];
        for (phase, row) in table.chunks_exact_mut(half * 2).enumerate() {
            let mut w: Vec<f64> = (0..half * 2)
                .map(|k| {
                    let x = k as f64 - (half - 1) as f64 - phase as f64 / up as f64;
                    let a = std::f64::consts::PI * x * cut;
                    let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                    sinc * bessel(8.0 * (1.0 - (x / half as f64).powi(2)).max(0.0).sqrt())
                })
                .collect();
            let sum: f64 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            row.iter_mut().zip(w).for_each(|(d, v)| *d = v as f32);
        }
        Bend { rate, up, down, half, table, src: Vec::new(), gone: 0, seen: 0, out: Vec::new() }
    }

    fn push(&mut self, f: &[Frame]) {
        self.seen += f.len();
        if self.rate == RATE {
            return self.out.extend(f.iter().map(|f| f.map(quant)));
        }
        self.src.extend_from_slice(f);
        if self.src.len() > 1 << 20 {
            self.run(((self.seen - self.half - 1) as u64 * self.up as u64 / self.down as u64) as usize);
            let keep = (self.out.len() as u64 * self.down as u64 / self.up as u64) as usize;
            let old = keep.saturating_sub(self.half + 1).saturating_sub(self.gone);
            self.src.drain(..old);
            self.gone += old;
        }
    }

    fn end(mut self) -> Vec<[i16; 2]> {
        if self.rate != RATE {
            self.run((self.seen as u64 * self.up as u64).div_ceil(self.down as u64) as usize);
        }
        self.out
    }

    /// Calcule les échantillons jusqu'au rang `to`.
    fn run(&mut self, to: usize) {
        let first = self.out.len();
        self.out.resize(to.max(first), [0; 2]);
        let (src, half, gone, table) = (&self.src, self.half, self.gone, &self.table);
        let (up, down) = (self.up as u64, self.down as u64);
        let one = |i: usize| {
            let at = i as u64 * down;
            let (base, phase) = ((at / up) as usize, (at % up) as usize);
            let row = &table[phase * half * 2..][..half * 2];
            let mut acc = [0.0f32; 2];
            // Le premier coefficient correspond à l'échantillon base - half + 1.
            let skip = (half - 1).saturating_sub(base);
            let from = (base + skip + 1).saturating_sub(half) - gone;
            for (w, s) in row[skip..].iter().zip(src.get(from..).unwrap_or(&[])) {
                acc[0] += w * s[0];
                acc[1] += w * s[1];
            }
            acc.map(quant)
        };
        let out = &mut self.out[first..];
        let cores = std::thread::available_parallelism().map_or(4, |c| c.get());
        let size = out.len().div_ceil(cores).max(1);
        std::thread::scope(|sc| {
            for (k, part) in out.chunks_mut(size).enumerate() {
                let one = &one;
                sc.spawn(move || part.iter_mut().enumerate().for_each(|(i, d)| *d = one(first + k * size + i)));
            }
        });
    }
}

// ---------------------------------------------------------------- sons posés sur la vidéo

/// Un son placé sur la vidéo entière : il continue d'une scène à l'autre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub id: u64,
    pub name: String,
    pub audio: u64,
    /// Début dans la vidéo, en secondes.
    pub start: f64,
    /// Partie sautée au début du fichier.
    pub offset: f64,
    /// Durée sur la vidéo.
    pub len: f64,
    /// 1 : volume d'origine. Ses images clés comptent depuis le début du son.
    #[serde(with = "crate::anim::level")]
    pub volume: Anim<f32>,
    pub fade_in: f32,
    pub fade_out: f32,
    pub looped: bool,
    pub muted: bool,
    /// Tempo corrigé à la main ; sinon, celui que l'écoute a trouvé.
    #[serde(default)]
    pub beat: Option<Beat>,
    /// Un bruitage : son moment fort, et ce à quoi il est attaché.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue: Option<Cue>,
    /// La voix sur laquelle les mots de la vidéo sont calés.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice: bool,
    /// Volume, de 0 à 1, auquel ce son descend quand quelqu'un parle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<f32>,
}

pub const MIN_SOUND: f64 = 0.1;

impl Sound {
    /// Une musique part du début de la vidéo et finit en douceur ; un bruitage se pose à `at`.
    pub fn new(id: u64, audio: u64, a: &Audio, at: f64) -> Sound {
        let len = a.duration();
        let music = len > MUSIC;
        Sound {
            id,
            name: a.name.clone(),
            audio,
            start: if music { 0.0 } else { at.max(0.0) },
            offset: 0.0,
            len: len.max(MIN_SOUND),
            volume: 1.0.into(),
            fade_in: 0.0,
            fade_out: if music { 1.5 } else { 0.0 },
            looped: false,
            muted: false,
            beat: None,
            cue: None,
            voice: false,
            under: None,
        }
    }

    pub fn end(&self) -> f64 {
        self.start + self.len
    }

    /// Instant du fichier entendu `x` secondes après le début du son.
    pub fn source(&self, x: f64, total: f64) -> f64 {
        let t = self.offset + x;
        if self.looped && total > 0.0 { t.rem_euclid(total) } else { t }
    }

    /// Durée maximale : sans boucle, on s'arrête où le fichier s'arrête.
    pub fn max_len(&self, total: f64) -> f64 {
        if self.looped { f64::MAX } else { (total - self.offset).max(MIN_SOUND) }
    }

    /// Déplace le début sans décaler ce qu'on entend ensuite.
    pub fn trim_start(&mut self, t: f64, total: f64) {
        let lo = if self.looped { 0.0 } else { (self.start - self.offset).max(0.0) };
        let t = t.within(lo, (self.end() - MIN_SOUND).max(lo));
        let d = t - self.start;
        self.offset = self.source(d, total).max(0.0);
        self.start = t;
        self.len -= d;
        self.volume.shift_keys(-d);
    }

    /// Coupe en deux à l'instant `t` de la vidéo ; renvoie la seconde moitié.
    pub fn split(&mut self, t: f64, id: u64, total: f64) -> Option<Sound> {
        if t < self.start + MIN_SOUND || t > self.end() - MIN_SOUND {
            return None;
        }
        let mut b = Sound { id, fade_in: 0.0, ..self.clone() };
        b.trim_start(t, total);
        self.len = t - self.start;
        self.fade_out = 0.0;
        self.keep_part();
        b.keep_part();
        b.cue.iter_mut().for_each(|c| c.on = None);
        Some(b)
    }

    pub(crate) fn sanitize(&mut self) {
        let ok = |v: &mut f64, lo: f64| *v = if v.is_finite() { v.within(lo, 36_000.0) } else { lo };
        ok(&mut self.start, 0.0);
        ok(&mut self.offset, 0.0);
        ok(&mut self.len, MIN_SOUND);
        for (v, hi) in [(&mut self.fade_in, 60.0), (&mut self.fade_out, 60.0)] {
            *v = if v.is_finite() { v.within(0.0, hi) } else { 0.0 };
        }
        self.volume.sane_level();
        self.under = self.under.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        self.cue = self.cue.map(Cue::sane);
        self.beat = self.beat.filter(|b| b.first.is_finite() && (20.0..=400.0).contains(&b.bpm));
    }
}

// ---------------------------------------------------------------- mélange

/// Fondu trop court pour s'entendre, qui évite un claquement là où une vidéo est coupée.
const SEAM: f32 = 0.004;

struct Voice {
    audio: Arc<Audio>,
    /// Le même son à la vitesse de la vidéo ; les places ci-dessous s'y rapportent.
    paced: Option<Arc<Paced>>,
    start: u64,
    end: u64,
    /// Début de la partie qui tourne en boucle, puis avance dans cette partie.
    base: u64,
    offset: u64,
    volume: f32,
    /// Ce qui fait monter ou descendre le volume, au temps de la vidéo : images clés, voix qui passe devant.
    curves: Vec<Anim<f32>>,
    fade_in: f32,
    fade_out: f32,
    looped: bool,
}

/// Tous les sons d'un projet, prêts à être additionnés.
#[derive(Default, PartialEq)]
pub struct Mix {
    voices: Vec<Voice>,
}

impl PartialEq for Voice {
    fn eq(&self, o: &Voice) -> bool {
        let times = |v: &Voice| (v.start, v.end, v.base, v.offset, v.looped);
        Arc::ptr_eq(&self.audio, &o.audio)
            && self.paced.as_ref().map(Arc::as_ptr) == o.paced.as_ref().map(Arc::as_ptr)
            && times(self) == times(o)
            && (self.volume, self.fade_in, self.fade_out) == (o.volume, o.fade_in, o.fade_out)
            && self.curves == o.curves
    }
}

/// Le volume fixe, et la courbe qui le remplace s'il change, posée à l'instant `from` de la vidéo.
fn loudness(v: &Anim<f32>, from: f64) -> (f32, Vec<Anim<f32>>) {
    if !v.animated() {
        return (v.v, Vec::new());
    }
    let mut c = v.clone();
    c.shift_keys(from);
    (1.0, vec![c])
}

/// Écart entre deux points calculés d'une courbe de volume. Le son passe de l'un à l'autre en ligne droite.
const STEP: u64 = 64;

/// Rang de l'échantillon entendu à cet instant.
fn place(t: f64) -> u64 {
    (t * RATE as f64).round() as u64
}

impl Voice {
    /// Le son d'un passage de vidéo, entendu de `start` à `end`. `from` : début de son calque dans la vidéo.
    fn film(video: &Video, t: &Take, from: f64, audio: Arc<Audio>, paced: Option<Arc<Paced>>, start: u64, end: u64) -> Voice {
        let looped = t.looped && video.duration - t.from > 0.05;
        let skip = t.skip / t.speed;
        let (volume, curves) = loudness(&t.volume, from);
        Voice {
            audio,
            paced,
            start,
            end,
            base: place(t.between(0.0, t.from)),
            offset: place(if looped { skip.rem_euclid(t.between(t.from, video.duration)) } else { skip.max(0.0) }),
            volume,
            curves,
            fade_in: SEAM * RATE as f32,
            fade_out: SEAM * RATE as f32,
            looped,
        }
    }

    /// Ce que valent les courbes à l'échantillon `t` de la vidéo.
    fn curve(&self, t: u64) -> f32 {
        self.curves.iter().map(|c| c.at(t as f64 / RATE as f64)).product()
    }

    fn len(&self) -> u64 {
        self.paced.as_ref().map_or(self.audio.pcm.len() as u64, |p| p.len())
    }

    fn at(&self, i: u64) -> Frame {
        match &self.paced {
            Some(p) => p.at(i),
            None => self.audio.pcm.get(i as usize).map_or([0.0; 2], |f| f.map(f32::from)),
        }
    }
}

/// Deux morceaux d'une même vidéo qui se suivent sans rien sauter : la voix passe de l'un à l'autre sans s'effacer.
fn join(voices: &mut [Voice]) {
    for i in 0..voices.len() {
        for j in 0..voices.len() {
            let (a, b) = (&voices[i], &voices[j]);
            // Les deux places sont arrondies chacune de leur côté, à un échantillon près.
            let next = a.base + a.offset + (b.start.saturating_sub(a.start));
            let same = Arc::ptr_eq(&a.audio, &b.audio) && a.paced.as_ref().map(Arc::as_ptr) == b.paced.as_ref().map(Arc::as_ptr);
            let seam = i != j && a.end == b.start && same && !a.looped && !b.looped && (a.volume * a.curve(a.end) - b.volume * b.curve(b.start)).abs() < 1e-3;
            if seam && next.abs_diff(b.base + b.offset) <= 2 && next >= b.base {
                voices[j].offset = next - voices[j].base;
                (voices[i].fade_out, voices[j].fade_in) = (0.0, 0.0);
            }
        }
    }
}

impl Mix {
    /// Tous les sons, en attendant que ceux des vidéos soient lus.
    pub fn new(p: &Project) -> Mix {
        Mix::with(p, None, |v| v.sound().cloned(), |a, c| a.cared(c), Video::paced_on, true)
    }

    /// Les sons déjà lus : pendant la préparation d'une vidéo, elle est muette.
    pub fn ready(p: &Project) -> Mix {
        Mix::preview(p, None)
    }

    /// Les sons déjà lus. Celui du fichier `raw` s'entend sans ses améliorations, pour comparer.
    pub fn preview(p: &Project, raw: Option<u64>) -> Mix {
        Mix::with(p, raw, |v| v.sound_ready().cloned(), |a, c| a.cared_near(c), Video::paced_near, false)
    }

    /// Vrai si rien ne s'entendra dans la vidéo.
    pub fn is_mute(p: &Project) -> bool {
        Mix::with(p, None, |v| v.sound().cloned(), |a, _| a.clone(), Video::paced_on, false).is_silent()
    }

    fn with(
        p: &Project,
        raw: Option<u64>,
        sound: impl Fn(&Video) -> Option<Arc<Audio>>,
        care: impl Fn(&Arc<Audio>, &Care) -> Arc<Audio>,
        paced: impl Fn(&Video, Pace, &Arc<Audio>) -> Option<Arc<Paced>>,
        wait: bool,
    ) -> Mix {
        let better = |id: u64, a: &Arc<Audio>| p.care_of(id).filter(|_| raw != Some(id)).map_or_else(|| a.clone(), |c| care(a, c));
        let at = place;
        let total = at(p.duration());
        let mut voices = Vec::new();
        for s in p.sounds.iter().filter(|s| !s.muted && s.volume.most() > 0.0 && !p.unheard(s)) {
            let Some(audio) = p.audios.get(&s.audio).map(|a| better(s.audio, a)) else { continue };
            // Un bruitage pris en cours de route ne doit pas claquer.
            let (cut_in, cut_out) = s.cue.map_or((0.0, 0.0), |_| {
                let short = s.offset + s.len < audio.duration() - 0.001;
                (if s.offset > 0.0 { 0.025 } else { 0.0 }, if short { 0.012 } else { 0.0 })
            });
            let (volume, mut curves) = loudness(&s.volume, s.start);
            curves.extend(p.ducking(s, wait));
            voices.push(Voice {
                audio,
                paced: None,
                start: at(s.start),
                end: at(s.end()).min(total),
                base: 0,
                offset: at(s.offset),
                volume,
                curves,
                fade_in: s.fade_in.max(cut_in) * RATE as f32,
                // Le fondu suit la fin réelle, même si la vidéo a raccourci.
                fade_out: s.fade_out.max(cut_out) * RATE as f32,
                looped: s.looped,
            });
        }
        for (i, s) in p.parts() {
            let from = p.scene_start(i);
            for l in s.spread().iter().filter(|l| l.visible) {
                let l = &*l.within();
                let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &l.kind else { continue };
                let video = p.videos.get(asset).filter(|_| !t.muted && t.volume.most() > 0.0);
                let Some((video, audio)) = video.and_then(|v| Some((v, better(*asset, &sound(v)?)))) else { continue };
                let pace = t.pace();
                let paced = if pace.is_plain() { None } else { paced(video, pace, &audio) };
                if !pace.is_plain() && paced.is_none() {
                    continue;
                }
                let (start, end) = (at(from + l.start.max(0.0)), at(from + l.end.min(s.duration)));
                voices.push(Voice::film(video, t, from + l.start, audio, paced, start, end));
            }
        }
        Mix::of(voices)
    }

    fn of(voices: Vec<Voice>) -> Mix {
        let mut mix = Mix { voices };
        mix.trim();
        join(&mut mix.voices);
        // Raccorder deux morceaux en décale un d'un rien : le dernier ne doit pas dépasser son fichier.
        mix.trim();
        mix
    }

    /// Un passage d'une vidéo, seul, posé au début.
    pub(crate) fn take(video: &Video, t: &Take, audio: Arc<Audio>, paced: Option<Arc<Paced>>, len: f64) -> Mix {
        let mut mix = Mix { voices: vec![Voice::film(video, t, 0.0, audio, paced, 0, place(len))] };
        mix.trim();
        mix
    }

    /// Sans boucle, une voix s'arrête où son fichier s'arrête.
    fn trim(&mut self) {
        for v in self.voices.iter_mut().filter(|v| !v.looped) {
            v.end = v.end.min(v.start + v.len().saturating_sub(v.base + v.offset));
        }
        self.voices.retain(|v| v.end > v.start && v.len() > v.base);
    }

    /// Un seul son, du début à la fin.
    pub fn solo(audio: Arc<Audio>) -> Mix {
        let end = audio.pcm.len() as u64;
        let (fade_in, fade_out) = (0.0, 0.0);
        let v = Voice { audio, paced: None, start: 0, end, base: 0, offset: 0, volume: 1.0, curves: Vec::new(), fade_in, fade_out, looped: false };
        Mix { voices: if end > 0 { vec![v] } else { Vec::new() } }
    }

    pub fn is_silent(&self) -> bool {
        self.voices.is_empty()
    }

    /// Remplit `out` avec le son de la vidéo à partir de l'échantillon `from`.
    pub fn read(&self, from: u64, out: &mut [Frame]) {
        out.fill([0.0; 2]);
        let to = from + out.len() as u64;
        for v in &self.voices {
            let (a, b) = (from.max(v.start), to.min(v.end));
            let n = v.len() - v.base;
            // Les deux points de la courbe entre lesquels on se trouve.
            let mut span = None;
            for t in a..b {
                let (x, left) = (t - v.start, v.end - t);
                let i = v.offset + x;
                let s = v.at(v.base + if v.looped { i % n } else { i });
                let g = v.volume * ramp(x as f32, v.fade_in) * ramp(left as f32, v.fade_out) / 32767.0;
                let g = if v.curves.is_empty() {
                    g
                } else {
                    let k = t / STEP;
                    let (_, a, b) = match span {
                        Some(s @ (i, _, _)) if i == k => s,
                        Some((i, _, b)) if i + 1 == k => (k, b, v.curve((k + 1) * STEP)),
                        _ => (k, v.curve(k * STEP), v.curve((k + 1) * STEP)),
                    };
                    span = Some((k, a, b));
                    g * (a + (b - a) * (t % STEP) as f32 / STEP as f32)
                };
                let d = &mut out[(t - from) as usize];
                d[0] += s[0] * g;
                d[1] += s[1] * g;
            }
        }
        out.iter_mut().flatten().for_each(|v| *v = soft(*v));
    }
}

fn ramp(x: f32, len: f32) -> f32 {
    if x >= len {
        return 1.0;
    }
    let k = x / len;
    k * k * (3.0 - 2.0 * k)
}

/// Arrondit les dépassements au lieu de les couper net. Intact en dessous de 0,9.
fn soft(v: f32) -> f32 {
    const T: f32 = 0.9;
    let a = v.abs();
    if a <= T { v } else { (T + (1.0 - T) * ((a - T) / (1.0 - T)).tanh()).copysign(v) }
}

/// Fichier WAV 16 bits stéréo. Sert à l'export en images et aux essais.
pub fn wav(frames: &[[i16; 2]], rate: u32) -> Vec<u8> {
    let n = frames.len() as u32 * 4;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 2, 0]);
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4).to_le_bytes());
    b.extend([4, 0, 16, 0]);
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    b.extend(frames.iter().flatten().flat_map(|v| v.to_le_bytes()));
    b
}

/// Passe du mélange aux échantillons d'un fichier.
pub fn to_i16(f: &[Frame]) -> impl Iterator<Item = [i16; 2]> + '_ {
    f.iter().map(|f| f.map(|v| (v * 32767.0).round() as i16))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Aspect;

    fn tone(hz: f64, secs: f64, rate: u32, amp: f64) -> Audio {
        let f: Vec<[i16; 2]> = (0..(secs * rate as f64) as usize)
            .map(|i| {
                let v = (i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() * amp * 32767.0;
                [v as i16; 2]
            })
            .collect();
        Audio::decode("note", wav(&f, rate)).unwrap()
    }

    /// Projet de 2 secondes contenant un son.
    fn with(a: Audio, set: impl FnOnce(&mut Sound)) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 2.0;
        let (id, key) = (p.new_id(), p.new_id());
        let mut s = Sound::new(id, key, &a, 0.0);
        set(&mut s);
        p.audios.insert(key, Arc::new(a));
        p.sounds.push(s);
        p
    }

    fn level(p: &Project, a: f64, b: f64) -> f32 {
        let mut out = vec![[0.0; 2]; ((b - a) * RATE as f64) as usize];
        Mix::new(p).read((a * RATE as f64) as u64, &mut out);
        out.iter().flatten().fold(0.0, |m, v| v.abs().max(m))
    }

    /// Une vidéo coupée partout, puis lue jusqu'au dernier échantillon de son fichier.
    #[test]
    fn a_cut_clip_never_reads_past_the_end_of_its_file() {
        let audio = Arc::new(Audio::made(vec![[9000; 2]; RATE as usize * 2 + 17]));
        for cut in 1..400 {
            // Les bords d'un clip coupé s'arrondissent chacun de leur côté.
            for early in 0..3 {
                let at = cut * 211;
                let voice = |start: u64, end: u64, offset: u64| Voice {
                    audio: audio.clone(), paced: None, start, end, base: 0, offset, volume: 1.0, curves: Vec::new(), fade_in: 0.0, fade_out: 0.0, looped: false,
                };
                let mix = Mix::of(vec![voice(100, 100 + at, 0), voice(100 + at, 100 + RATE as u64 * 3, at - early)]);
                let mut out = vec![[0.0; 2]; RATE as usize * 3];
                mix.read(0, &mut out);
                assert!(mix.voices.iter().all(|v| v.base + v.offset + v.end - v.start <= v.len()), "coupe {at}, écart {early}");
                assert_eq!(out[100 + RATE as usize], out[200]);
            }
        }
    }

    #[test]
    fn the_volume_follows_its_key_images() {
        let mut p = with(tone(440.0, 1.6, RATE, 0.5), |s| {
            s.start = 0.4;
            s.volume.put_key(0.4, 1.0);
            s.volume.put_key(0.8, 0.2);
            s.volume.keys[0].ease = crate::anim::Ease::Linear;
        });
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} au lieu de {b}");
        near(level(&p, 0.5, 0.7), 0.5);
        near(level(&p, 0.995, 1.0), 0.302);
        near(level(&p, 1.3, 1.6), 0.1);
        // Lu par petits bouts, c'est le même son.
        let mix = Mix::new(&p);
        let (mut all, mut bits) = (vec![[0.0; 2]; 9000], vec![[0.0; 2]; 9000]);
        mix.read(38_000, &mut all);
        bits.chunks_mut(701).enumerate().for_each(|(i, c)| mix.read(38_000 + 701 * i as u64, c));
        assert!(all.iter().zip(&bits).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5));
        // Coupé, ou rogné, chaque moitié garde sa part de la courbe.
        let b = p.sounds[0].split(1.0, 77, 1.6).unwrap();
        p.sounds.push(b);
        near(level(&p, 0.995, 1.0), 0.302);
        near(level(&p, 1.3, 1.6), 0.1);
        // Sans image clé, un volume s'écrit comme avant.
        let mut s = p.sounds[0].clone();
        assert_eq!(serde_json::from_str::<Sound>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
        s.volume = 0.3.into();
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains("\"volume\":0.3,") && !text.contains("under"), "{text}");
        assert_eq!(serde_json::from_str::<Sound>(&text).unwrap(), s);
    }

    #[test]
    fn resampling_keeps_length_pitch_and_level() {
        for rate in [8_000, 22_050, 44_100, 48_000, 96_000] {
            let a = tone(1000.0, 1.0, rate, 0.5);
            assert!((a.duration() - 1.0).abs() < 1e-3, "{rate} : {}", a.duration());
            // Comparaison avec la note idéale, loin des bords.
            let worst = (4800..43_200)
                .map(|i| {
                    let t = i as f64 / RATE as f64;
                    let want = (t * 1000.0 * std::f64::consts::TAU).sin() * 0.5;
                    (a.pcm[i][0] as f64 / 32767.0 - want).abs()
                })
                .fold(0.0, f64::max);
            assert!(worst < 2e-3, "{rate} : écart {worst}");
        }
    }

    #[test]
    fn sounds_too_high_for_the_target_rate_do_not_fold_back() {
        // 30 kHz n'existe pas à 48 kHz : il doit disparaître, pas devenir 18 kHz.
        let a = tone(30_000.0, 0.5, 96_000, 0.8);
        let max = a.pcm[2400..21_600].iter().flatten().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(max < 33, "{max}");
    }

    #[test]
    fn unreadable_files_are_explained() {
        let e = Audio::decode("photo", b"\x89PNG\r\n\x1a\n pas un son".repeat(20)).unwrap_err();
        assert!(e.contains("Son illisible (photo)"), "{e}");
        assert!(Audio::decode("vide", Vec::new()).is_err());
        assert!(Audio::decode("muet", wav(&[], 44_100)).is_err());
    }

    #[test]
    fn music_starts_the_video_and_an_effect_starts_at_the_playhead() {
        let music = Sound::new(1, 2, &tone(100.0, 11.0, 8_000, 0.1), 3.0);
        assert_eq!((music.start, music.fade_out), (0.0, 1.5));
        let fx = Sound::new(1, 2, &tone(100.0, 0.5, 8_000, 0.1), 3.0);
        assert_eq!((fx.start, fx.fade_out), (3.0, 0.0));
    }

    #[test]
    fn a_sound_is_heard_only_where_it_is_placed() {
        let p = with(tone(440.0, 0.5, RATE, 0.5), |s| s.start = 1.0);
        assert_eq!(level(&p, 0.0, 1.0), 0.0);
        assert!((level(&p, 1.0, 1.5) - 0.5).abs() < 0.01);
        assert_eq!(level(&p, 1.5, 2.0), 0.0);
        // Au-delà de la vidéo, silence.
        assert_eq!(level(&with(tone(440.0, 5.0, RATE, 0.5), |_| {}), 2.0, 3.0), 0.0);
    }

    #[test]
    fn volume_mute_and_loop() {
        let half = with(tone(440.0, 0.5, RATE, 0.5), |s| s.volume = 0.5.into());
        assert!((level(&half, 0.0, 0.5) - 0.25).abs() < 0.01);
        let mute = with(tone(440.0, 0.5, RATE, 0.5), |s| s.muted = true);
        assert!(Mix::new(&mute).is_silent());
        let again = with(tone(440.0, 0.5, RATE, 0.5), |s| (s.looped, s.len) = (true, 9.0));
        assert!(level(&again, 1.8, 2.0) > 0.45);
    }

    #[test]
    fn the_fade_out_follows_the_real_end_of_the_video() {
        let mut p = with(tone(440.0, 30.0, RATE, 0.5), |s| s.fade_out = 1.0);
        assert!(level(&p, 0.9, 1.0) > 0.45);
        assert!(level(&p, 1.45, 1.5) < 0.3);
        assert!(level(&p, 1.98, 2.0) < 0.01);
        p.scenes[0].duration = 4.0;
        assert!(level(&p, 1.9, 2.0) > 0.45);
        assert!(level(&p, 3.98, 4.0) < 0.01);
    }

    #[test]
    fn reading_in_pieces_gives_the_same_sound() {
        let p = with(tone(330.0, 1.3, RATE, 0.9), |s| (s.start, s.fade_in, s.volume) = (0.2, 0.3, 1.8.into()));
        let m = Mix::new(&p);
        let mut whole = vec![[0.0; 2]; 96_000];
        m.read(0, &mut whole);
        let mut parts = Vec::new();
        while parts.len() < whole.len() {
            let mut b = vec![[0.0; 2]; 701.min(whole.len() - parts.len())];
            m.read(parts.len() as u64, &mut b);
            parts.extend(b);
        }
        assert!(whole == parts);
        // Même poussé trop fort, rien ne dépasse.
        assert!(whole.iter().flatten().all(|v| v.abs() <= 1.0));
    }

    #[test]
    fn trimming_and_splitting_keep_the_music_in_place() {
        let mut s = Sound::new(1, 2, &tone(100.0, 11.0, 8_000, 0.1), 0.0);
        s.trim_start(2.0, 11.0);
        assert_eq!((s.start, s.offset, s.len), (2.0, 2.0, 9.0));
        // On peut revenir en arrière, mais pas avant le début du fichier.
        s.trim_start(-5.0, 11.0);
        assert_eq!((s.start, s.offset, s.len), (0.0, 0.0, 11.0));
        let b = s.split(4.0, 9, 11.0).unwrap();
        assert_eq!((s.start, s.len, s.fade_out), (0.0, 4.0, 0.0));
        assert_eq!((b.id, b.start, b.offset, b.len, b.fade_out), (9, 4.0, 4.0, 7.0, 1.5));
        assert!(s.split(4.0, 10, 11.0).is_none());
    }
}
