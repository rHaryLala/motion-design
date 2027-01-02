//! Export : vidéo MP4 (H.264 et AAC) jusqu'à la 4K, ou images PNG avec fond transparent.
//! Tout est compilé dans le logiciel, rien à installer.

pub(crate) mod aac;
mod hard;
mod mp4;

use crate::Within;
use crate::gpu;
use hard::Hard;
use crate::audio::{Mix, RATE, to_i16, wav};
use crate::model::{Asset, Project};
use crate::render::{Options, Quality, render};
use crate::wipe::Wipe;
use crate::video::{For, Shot, Video};
use openh264::OpenH264API;
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile, QpRange,
    RateControlMode, VuiConfig,
};
use openh264::formats::YUVSlices;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::sync_channel;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Png,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Light,
    High,
    Max,
}

impl Level {
    pub const ALL: [(Level, &'static str); 3] =
        [(Level::Light, "Légère"), (Level::High, "Haute"), (Level::Max, "Maximale")];

    /// Bornes de quantification H.264 : plus c'est bas, plus c'est fidèle.
    fn qp(self) -> (u8, u8) {
        match self {
            Level::Light => (22, 30),
            Level::High => (16, 24),
            Level::Max => (10, 18),
        }
    }

    /// Bits par pixel visés.
    fn bpp(self) -> f64 {
        match self {
            Level::Light => 0.05,
            Level::High => 0.12,
            Level::Max => 0.28,
        }
    }

    /// Débit du son, en bits par seconde.
    fn sound(self) -> u32 {
        match self {
            Level::Light => 160_000,
            Level::High => 256_000,
            Level::Max => 320_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub format: Format,
    /// Plus petit côté de l'image : 1080 = Full HD, 2160 = 4K.
    pub side: u32,
    pub fps: u32,
    pub level: Level,
    pub transparent: bool,
}

pub const SIDES: [(u32, &str); 4] =
    [(720, "HD (720p)"), (1080, "Full HD (1080p)"), (1440, "2K (1440p)"), (2160, "4K (2160p)")];

impl Default for Settings {
    fn default() -> Self {
        Settings { format: Format::Mp4, side: 2160, fps: 30, level: Level::High, transparent: false }
    }
}

impl Settings {
    /// Taille exacte en pixels, toujours paire comme l'exige la vidéo.
    pub fn size(&self, p: &Project) -> (u32, u32) {
        let (w, h) = (p.width as f64, p.height as f64);
        let mut k = self.side as f64 / w.min(h);
        if self.format == Format::Mp4 {
            // Limite de l'encodeur : 3840 x 2160, dans un sens ou dans l'autre.
            k = k.min(3840.0 / w.max(h));
        }
        let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).max(16);
        (even(w), even(h))
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU32,
    pub total: AtomicU32,
    /// Détourage qui précède l'export, en millièmes. Zéro : rien à attendre.
    pub cutting: AtomicU32,
    pub cancel: AtomicBool,
}

pub const CANCELLED: &str = "Export annulé";

/// Lance l'export et ne rend la main qu'à la fin. `path` est le fichier MP4,
/// ou le dossier qui recevra les images.
pub fn run(p: &Project, s: &Settings, path: &Path, prog: &Progress) -> Result<(), String> {
    let p = &*p.flat();
    find_all(p)?;
    let (w, h) = s.size(p);
    let n = p.frame_count(s.fps);
    prog.total.store(n, Ordering::Relaxed);
    prog.done.store(0, Ordering::Relaxed);
    let times = |fps: u32| (0..n).map(move |i| i as f64 / fps as f64);
    cut_all(p, times(s.fps), prog)?;
    let o = Options {
        width: w,
        height: h,
        fps: s.fps as f64,
        transparent: s.transparent && s.format == Format::Png,
        quality: Quality::Full,
        show: None,
    };
    match s.format {
        Format::Mp4 => {
            // Un fichier incomplet ne doit jamais ressembler à une vidéo terminée.
            let tmp = path.with_extension("mp4.part");
            let r = video(p, s, &o, n, &tmp, prog).and_then(|_| {
                fs::rename(&tmp, path).map_err(|e| format!("Écriture impossible : {e}"))
            });
            if r.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            r
        }
        Format::Png => {
            fs::create_dir_all(path).map_err(|e| format!("Dossier impossible à créer : {e}"))?;
            let mix = Mix::new(p);
            if !mix.is_silent() {
                let mut all = vec![[0.0; 2]; samples(n, s.fps) as usize];
                mix.read(0, &mut all);
                let pcm: Vec<_> = to_i16(&all).collect();
                fs::write(path.join("son.wav"), wav(&pcm, RATE)).map_err(|e| format!("Écriture impossible : {e}"))?;
            }
            frames(
                p,
                s.fps,
                &o,
                n,
                prog,
                |i, pm| save_png(&pm, &path.join(format!("image_{:05}.png", i + 1))),
                |r: Result<(), String>| r,
            )
        }
    }
}

/// Le même petit export en 4K avec cette carte, puis avec le seul processeur : durée d'une image de chaque façon.
pub fn race(card: &str) -> Result<(Duration, Duration), String> {
    let g = gpu::named(card)?;
    let (p, o) = crate::render::sample(3840);
    let s = Settings::default();
    // Le milieu du modèle : ni son arrivée, ni sa sortie.
    let mut p = p.flat().into_owned();
    p.sounds.clear();
    let path = std::env::temp_dir().join(format!("hetsika-essai-{}.mp4", std::process::id()));
    let _tidy = hard::Tidy(path.clone());
    let go = |g: Option<Arc<gpu::Gpu>>, n: u32| {
        gpu::with(g, || {
            let t = Instant::now();
            video(&p, &s, &o, n, &path, &Progress::default()).map(|()| t.elapsed() / n)
        })
    };
    // Le premier passage prépare tout : il ne compte pas.
    go(Some(g.clone()), 4)?;
    let own = go(Some(g.clone()), 48)?;
    gpu::verdict(&g)?;
    Ok((own, go(None, 48)?))
}

/// Durée exacte de `n` images, en échantillons de son.
fn samples(n: u32, fps: u32) -> u64 {
    n as u64 * RATE as u64 / fps as u64
}

/// Enregistre l'image affichée à l'instant `t`.
pub fn snapshot(p: &Project, t: f64, s: &Settings, path: &Path) -> Result<(), String> {
    let p = &*p.flat();
    find_all(p)?;
    let (w, h) = Settings { format: Format::Png, ..s.clone() }.size(p);
    let o = Options {
        width: w,
        height: h,
        fps: s.fps as f64,
        transparent: s.transparent,
        quality: Quality::Full,
        show: None,
    };
    let _pass = Pass::new(p, 1, 0, 1);
    cut_all(p, std::iter::once(t), &Progress::default())?;
    let pm = render(p, t, &o);
    fault(p).map_or(Ok(()), Err)?;
    if path.extension().is_some_and(|e| e == "jpg") { save_jpg(&pm, path) } else { save_png(&pm, path) }
}

/// Une image vide à la place d'une vidéo passerait inaperçue : mieux vaut ne pas partir.
fn find_all(p: &Project) -> Result<(), String> {
    let names: Vec<_> = p.lost_videos().iter().map(|(_, v)| v.name.clone()).collect();
    match names[..] {
        [] => Ok(()),
        _ => Err(format!("Vidéo introuvable : {}. Retrouve-la ou retire son calque, puis exporte.", names.join(", "))),
    }
}

/// Termine tous les détourages et tous les suivis : aucune image ne doit partir avec son fond, sans ses retouches,
/// ou avec un calque à côté de son objet.
fn cut_all(p: &Project, times: impl Iterator<Item = f64> + Clone, prog: &Progress) -> Result<(), String> {
    let (photos, smudged) = (p.subjects(), p.smudged());
    let (people, brushed, mut quests, mut wiped) = (p.people(times.clone()), p.brushed(times.clone()), p.quests(times.clone()), p.wiped(times.clone()));
    let shaken = p.shaken(times);
    let used = |id: &u64| !people[id].is_empty() || !brushed[id].is_empty() || !quests[id].is_empty() || !wiped[id].is_empty() || !shaken[id].is_empty();
    let films: Vec<_> = p.videos.iter().filter(|(id, _)| used(id)).collect();
    photos.iter().for_each(|a| a.seek_mask());
    smudged.iter().for_each(|(a, w)| a.seek_wipe(w));
    for (id, v) in &films {
        v.find_people(For::Export, people[id].clone(), None, None);
        v.find_trail(For::Export, &brushed[id], None, None);
        v.find_paths(For::Export, quests.remove(id).unwrap_or_default(), None);
        v.find_wipes(For::Export, wiped.remove(id).unwrap_or_default(), None, None);
        v.find_sway(For::Export, &shaken[id], None, None);
    }
    let films: Vec<_> = films.into_iter().map(|f| f.1).collect();
    // Un pop-up cherche son sujet dans une image finie : ses photos et ses vidéos d'abord.
    let end = wait(&photos, &smudged, &films, prog).and_then(|()| {
        let posters = crate::render::posters(p, &Options { quality: Quality::Full, ..Options::fit(p, p.width) });
        posters.iter().for_each(|a| a.seek_mask());
        while !posters.iter().all(|a| a.mask_done()) {
            if prog.cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        crate::want::wanted();
        Ok(())
    });
    // Abandonné ou fini, l'export n'a plus rien à demander.
    for v in &films {
        v.find_people(For::Export, Default::default(), None, None);
        v.find_trail(For::Export, &[], None, None);
        v.find_paths(For::Export, Vec::new(), None);
        v.find_wipes(For::Export, Vec::new(), None, None);
        v.find_sway(For::Export, &[], None, None);
    }
    prog.cutting.store(0, Ordering::Relaxed);
    end
}

fn wait(photos: &[&Arc<Asset>], smudged: &[(&Arc<Asset>, &Wipe)], films: &[&Arc<Video>], prog: &Progress) -> Result<(), String> {
    let parts = (photos.len() + smudged.len() + films.len() * 5).max(1) as f32;
    loop {
        let fault = photos.iter().find_map(|a| a.mask_error());
        let fault = fault.or_else(|| films.iter().find_map(|v| v.people_error().or(v.trail_error()).or(v.paths_error()).or(v.sway_error())));
        let wiped = || smudged.iter().find_map(|(a, w)| a.wipe_error(w)).or_else(|| films.iter().find_map(|v| v.wipe_error()));
        if let Some(e) = fault.map(str::to_string).or_else(wiped) {
            return Err(e);
        }
        let found = photos.iter().filter(|a| a.mask_done()).count() + smudged.iter().filter(|(a, w)| a.wipe_done(w)).count();
        let of = |v: &&Arc<Video>| [v.people_progress(For::Export), v.trail_progress(For::Export), v.paths_progress(For::Export), v.wipe_progress(For::Export), v.sway_progress(For::Export)];
        let left = films.iter().flat_map(of);
        let left: Vec<_> = left.collect();
        if found == photos.len() + smudged.len() && left.iter().all(Option::is_none) {
            return Ok(());
        }
        if prog.cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let k = (found as f32 + left.iter().map(|l| l.unwrap_or(1.0)).sum::<f32>()) / parts;
        prog.cutting.store(((k * 1000.0) as u32).clamp(1, 1000), Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

fn fault(p: &Project) -> Option<String> {
    p.videos.values().find_map(|v| v.fault())
}

/// Prévient les vidéos des images à venir, pour que chacune ne soit décodée qu'une fois
/// alors que tous les cœurs y puisent. La mémoire est rendue à la fin.
struct Pass<'a>(&'a Project);

impl Pass<'_> {
    fn new(p: &Project, fps: u32, n: u32, workers: u32) -> Pass<'_> {
        let mut uses: BTreeMap<u64, (Vec<Shot>, usize, bool)> = p.videos.keys().map(|id| (*id, (Vec::new(), 0, false))).collect();
        // Passages d'une même vidéo visibles ensemble, image par image.
        let mut now: BTreeMap<u64, (usize, usize)> = BTreeMap::new();
        p.each_shot((0..n).map(|i| i as f64 / fps as f64), |i, l, _, shot| {
            let Some(u) = uses.get_mut(&l.asset) else { return };
            u.0.push(shot);
            let c = now.entry(l.asset).or_insert((i, 0));
            *c = if c.0 == i { (i, c.1 + 1) } else { (i, 1) };
            u.1 = u.1.max(c.1);
            u.2 |= l.neat.is_some_and(|n| !n.is_idle());
        });
        for (id, (times, layers, neat)) in uses {
            p.videos[&id].expect(times.into_iter(), workers as usize, layers, neat);
        }
        Pass(p)
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        self.0.videos.values().for_each(|v| v.release());
    }
}

fn save_jpg(pm: &Pixmap, path: &Path) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("Écriture impossible ({}) : {e}", path.display());
    let rgb: Vec<u8> = pm.data().chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut file = BufWriter::new(File::create(path).map_err(|e| err(&e))?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 93)
        .encode(&rgb, pm.width(), pm.height(), image::ExtendedColorType::Rgb8)
        .map_err(|e| err(&e))?;
    std::io::Write::flush(&mut file).map_err(|e| err(&e))
}

fn save_png(pm: &Pixmap, path: &Path) -> Result<(), String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let err = |e: &dyn std::fmt::Display| format!("Écriture impossible ({}) : {e}", path.display());
    let file = File::create(path).map_err(|e| err(&e))?;
    let (w, h) = (pm.width(), pm.height());
    PngEncoder::new_with_quality(BufWriter::new(file), CompressionType::Fast, FilterType::Up)
        .write_image(&pm.clone().take_demultiplied(), w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| err(&e))
}

/// Calcule les images sur tous les cœurs et les livre dans l'ordre à `sink`.
fn frames<T: Send>(
    p: &Project,
    fps: u32,
    o: &Options,
    n: u32,
    prog: &Progress,
    prepare: impl Fn(u32, Pixmap) -> T + Sync,
    mut sink: impl FnMut(T) -> Result<(), String>,
) -> Result<(), String> {
    let cores = std::thread::available_parallelism().map_or(4, |c| c.get()) as u32;
    // En 4K, chaque image en cours occupe plusieurs dizaines de Mo.
    let cap = if o.width as u64 * o.height as u64 > 4_000_000 { 12 } else { 24 };
    let workers = cores.within(1, cap).min(n);
    let _pass = Pass::new(p, fps, n, workers);
    let stop = AtomicBool::new(false);
    let forced = gpu::forced();
    std::thread::scope(|sc| {
        let mut lanes = Vec::new();
        for k in 0..workers {
            // Un canal par ouvrier : l'ordre est garanti et la mémoire bornée.
            let (tx, rx) = sync_channel::<T>(1);
            lanes.push(rx);
            let (stop, prepare, forced) = (&stop, &prepare, forced.clone());
            let work = move || {
                for i in (k..n).step_by(workers as usize) {
                    if stop.load(Ordering::Relaxed) || prog.cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let pm = render(p, i as f64 / fps as f64, o);
                    if tx.send(prepare(i, pm)).is_err() {
                        return;
                    }
                }
            };
            sc.spawn(|| gpu::passing(forced, work));
        }
        let mut go = || {
            for i in 0..n {
                if prog.cancel.load(Ordering::Relaxed) {
                    return Err(CANCELLED.to_string());
                }
                let Ok(f) = lanes[(i % workers) as usize].recv() else {
                    let msg = if prog.cancel.load(Ordering::Relaxed) {
                        CANCELLED
                    } else {
                        "Le calcul d'une image a échoué."
                    };
                    return Err(msg.to_string());
                };
                fault(p).map_or(Ok(()), Err)?;
                sink(f)?;
                prog.done.store(i + 1, Ordering::Relaxed);
            }
            Ok(())
        };
        let r = go();
        stop.store(true, Ordering::Relaxed);
        drop(lanes);
        r
    })
}

struct Yuv {
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

/// RVB vers YUV 4:2:0, norme BT.709 en plage limitée : celle qu'attendent les lecteurs vidéo.
fn to_yuv(pm: &Pixmap) -> Yuv {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let (cw, ch) = (w / 2, h / 2);
    let mut out = Yuv { y: vec![0; w * h], u: vec![0; cw * ch], v: vec![0; cw * ch] };
    let src = pm.data();
    // Coefficients en virgule fixe sur 16 bits.
    for (row, s) in out.y.chunks_exact_mut(w).zip(src.chunks_exact(w * 4)) {
        for (d, p) in row.iter_mut().zip(s.chunks_exact(4)) {
            let y = 11966 * p[0] as u32 + 40254 * p[1] as u32 + 4064 * p[2] as u32;
            *d = ((y + (16 << 16) + 32768) >> 16) as u8;
        }
    }
    for cy in 0..ch {
        let r0 = &src[cy * 2 * w * 4..][..w * 4];
        let r1 = &src[(cy * 2 + 1) * w * 4..][..w * 4];
        for cx in 0..cw {
            let i = cx * 8;
            let sum = |c: usize| {
                r0[i + c] as i32 + r0[i + 4 + c] as i32 + r1[i + c] as i32 + r1[i + 4 + c] as i32
            };
            let (r, g, b) = (sum(0), sum(1), sum(2));
            let u = -6596 * r - 22189 * g + 28784 * b;
            let v = 28784 * r - 26145 * g - 2640 * b;
            let k = (128 << 18) + (1 << 17);
            out.u[cy * cw + cx] = ((u + k) >> 18).clamp(16, 240) as u8;
            out.v[cy * cw + cx] = ((v + k) >> 18).clamp(16, 240) as u8;
        }
    }
    out
}

fn video(
    p: &Project,
    s: &Settings,
    o: &Options,
    n: u32,
    path: &Path,
    prog: &Progress,
) -> Result<(), String> {
    if gpu::allowed()
        && let Some(hard) = Hard::tried(hard::Shape::new(o.width, o.height, s.fps, s.level), path)
    {
        // Une panne de la carte en cours de route : on reprend tout avec le processeur, sans rien demander.
        let mut broken = false;
        let r = chip_video(p, s, o, n, path, prog, hard, &mut broken);
        if !broken || prog.cancel.load(Ordering::Relaxed) {
            return r;
        }
        prog.done.store(0, Ordering::Relaxed);
    }
    let (w, h) = (o.width as usize, o.height as usize);
    let bad = |e: openh264::Error| format!("Encodage vidéo impossible : {e}");
    let (lo, hi) = s.level.qp();
    let bps = (w * h) as f64 * s.fps as f64 * s.level.bpp();
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bps.min(200e6) as u32))
        .max_frame_rate(FrameRate::from_hz(s.fps as f32))
        .rate_control_mode(RateControlMode::Quality)
        .qp(QpRange::new(lo, hi))
        .skip_frames(false)
        .profile(Profile::High)
        .complexity(Complexity::Medium)
        // Une image de référence toutes les deux secondes : la vidéo reste facile à parcourir.
        .intra_frame_period(IntraFramePeriod::from_num_frames(s.fps * 2))
        .num_threads(std::thread::available_parallelism().map_or(4, |c| c.get()).min(8) as u16)
        .vui(VuiConfig::bt709());
    let mut enc = Encoder::with_api_config(OpenH264API::from_source(), config).map_err(bad)?;
    let mut out = start(p, s, o, n, path)?;
    let mut bits = Vec::new();
    frames(p, s.fps, o, n, prog, |_, pm| to_yuv(&pm), |f| {
        let src = YUVSlices::new((&f.y, &f.u, &f.v), (w, h), (w, w / 2, w / 2));
        bits.clear();
        enc.encode(&src).map_err(bad)?.write_vec(&mut bits);
        out.frame(&bits)
    })?;
    out.finish()
}

/// Le fichier, avec son son, prêt à recevoir les images.
fn start(p: &Project, s: &Settings, o: &Options, n: u32, path: &Path) -> Result<mp4::Writer<BufWriter<File>>, String> {
    let file = File::create(path).map_err(|e| format!("Écriture impossible : {e}"))?;
    let mix = Mix::new(p);
    let sound = (!mix.is_silent()).then(|| aac::encode(&mix, samples(n, s.fps), s.level.sound())).transpose()?;
    mp4::Writer::new(BufWriter::with_capacity(1 << 20, file), o.width, o.height, s.fps, sound)
}

/// La même vidéo, encodée par la carte graphique. `broken` : c'est elle qui a échoué.
#[allow(clippy::too_many_arguments)]
fn chip_video(p: &Project, s: &Settings, o: &Options, n: u32, path: &Path, prog: &Progress, mut hard: Hard, broken: &mut bool) -> Result<(), String> {
    let mut out = start(p, s, o, n, path)?;
    let mut full = None;
    let mut write = |b: &[u8]| out.frame(b).inspect_err(|e| full = Some(e.clone()));
    let r = frames(p, s.fps, o, n, prog, |_, pm| to_yuv(&pm), |f| {
        hard.push(&f, &mut write).inspect_err(|_| *broken = true)
    });
    let r = r.and_then(|()| hard.finish(&mut write).inspect_err(|_| *broken = true));
    // Un disque plein n'est pas une panne de la carte.
    if let Some(e) = full {
        *broken = false;
        return Err(e);
    }
    r?;
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn output_sizes() {
        let s = |side, format| Settings { side, format, ..Default::default() };
        let wide = Project::blank(Aspect::Wide);
        let tall = Project::blank(Aspect::Tall);
        let square = Project::blank(Aspect::Square);
        assert_eq!(s(2160, Format::Mp4).size(&wide), (3840, 2160));
        assert_eq!(s(2160, Format::Mp4).size(&tall), (2160, 3840));
        assert_eq!(s(2160, Format::Mp4).size(&square), (2160, 2160));
        assert_eq!(s(720, Format::Mp4).size(&wide), (1280, 720));
    }

    #[test]
    fn yuv_of_reference_colors() {
        let one = |c: [u8; 3]| {
            let mut pm = Pixmap::new(2, 2).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255));
            let f = to_yuv(&pm);
            (f.y[0], f.u[0], f.v[0])
        };
        assert_eq!(one([255, 255, 255]), (235, 128, 128));
        assert_eq!(one([0, 0, 0]), (16, 128, 128));
        assert_eq!(one([255, 0, 0]), (63, 102, 240));
        assert_eq!(one([0, 0, 255]), (32, 240, 118));
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("motion-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn short(aspect: Aspect) -> Project {
        let mut p = Project::blank(aspect);
        p.scenes[0].duration = 0.5;
        p
    }

    #[test]
    fn writes_a_video_and_leaves_no_partial_file() {
        let d = dir("mp4");
        let path = d.join("v.mp4");
        let s = Settings { side: 144, ..Default::default() };
        let prog = Progress::default();
        run(&short(Aspect::Wide), &s, &path, &prog).unwrap();
        assert_eq!(prog.done.load(Ordering::Relaxed), 15);
        let b = fs::read(&path).unwrap();
        assert_eq!(&b[4..8], b"ftyp");
        assert!(b.windows(4).any(|w| w == b"moov"));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cancelling_removes_the_file() {
        let d = dir("cancel");
        let prog = Progress::default();
        prog.cancel.store(true, Ordering::Relaxed);
        let s = Settings { side: 144, ..Default::default() };
        let r = run(&short(Aspect::Wide), &s, &d.join("v.mp4"), &prog);
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn png_sequence_is_numbered_and_transparent() {
        let d = dir("png");
        let s = Settings { format: Format::Png, side: 64, transparent: true, ..Default::default() };
        run(&short(Aspect::Square), &s, &d, &Progress::default()).unwrap();
        let first = image::open(d.join("image_00001.png")).unwrap().into_rgba8();
        assert_eq!(first.dimensions(), (64, 64));
        assert_eq!(first.get_pixel(5, 5).0[3], 0);
        assert!(d.join("image_00015.png").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn impossible_destination_is_reported() {
        let r = run(
            &short(Aspect::Wide),
            &Settings { side: 144, ..Default::default() },
            Path::new("/dossier/inexistant/v.mp4"),
            &Progress::default(),
        );
        assert!(r.unwrap_err().contains("Écriture impossible"));
    }

    /// Projet de deux secondes, avec un claquement net à l'instant demandé.
    fn clap(at: f64) -> Project {
        use crate::audio::{Audio, Sound};
        let mut p = short(Aspect::Wide);
        p.scenes[0].duration = 2.0;
        let mut pcm = vec![[0i16; 2]; 4800];
        pcm[..480].fill([20_000, 20_000]);
        let a = Audio::decode("Clap", wav(&pcm, RATE)).unwrap();
        let (id, key) = (p.new_id(), p.new_id());
        p.sounds.push(Sound::new(id, key, &a, at));
        p.audios.insert(key, std::sync::Arc::new(a));
        p
    }

    /// Instant du premier son net d'un fichier.
    fn first_sound(a: &crate::audio::Audio) -> f64 {
        (0..4000).map(|i| i as f64 / 1000.0).find(|t| a.peak(*t, *t) > 0.2).unwrap_or(-1.0)
    }

    #[test]
    fn the_video_carries_its_sound_on_time() {
        let d = dir("son");
        let path = d.join("v.mp4");
        let s = Settings { side: 144, ..Default::default() };
        run(&clap(1.0), &s, &path, &Progress::default()).unwrap();
        // Relu par un décodeur indépendant de notre encodeur.
        let a = crate::audio::Audio::decode("v", fs::read(&path).unwrap()).unwrap();
        // Ce lecteur ne saute pas le silence de l'encodeur : on le retire ici.
        let mix = Mix::new(&clap(1.0));
        let delay = aac::encode(&mix, 96_000, 256_000).unwrap().delay as f64 / RATE as f64;
        let t = first_sound(&a) - delay;
        assert!((t - 1.0).abs() < 0.012, "entendu à {t}");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_silent_project_has_no_sound_track() {
        let d = dir("muet");
        let mut p = clap(0.0);
        let has = |p: &Project| {
            let path = d.join("v.mp4");
            run(p, &Settings { side: 144, ..Default::default() }, &path, &Progress::default()).unwrap();
            fs::read(path).unwrap().windows(4).any(|w| w == b"mp4a")
        };
        assert!(has(&p));
        p.sounds[0].muted = true;
        assert!(!has(&p));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn an_image_sequence_comes_with_its_sound() {
        let d = dir("suite");
        let s = Settings { format: Format::Png, side: 32, ..Default::default() };
        run(&clap(0.5), &s, &d, &Progress::default()).unwrap();
        let a = crate::audio::Audio::decode("son", fs::read(d.join("son.wav")).unwrap()).unwrap();
        assert_eq!(a.duration(), 2.0);
        assert!((first_sound(&a) - 0.5).abs() < 0.006);
        fs::remove_dir_all(d).unwrap();
    }
}
