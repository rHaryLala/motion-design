//! Copie légère d'une vidéo pour l'aperçu : des images JPEG réduites, chacune accessible directement.
//! Elle se prépare en tâche de fond et sert dès ses premières images.

use super::color;
use super::decode::{Planes, Reader};
use super::index::{Bytes, GAP, Index, Tint};
use super::{guarded, lock, threads};
use crate::model::Asset;
use crate::want::{Want, wish};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

/// Plus grand côté d'une image, réduit pour une vidéo de plus de cinq minutes.
const SIDE: usize = 1600;
const LONG_SIDE: usize = 1000;
/// Et davantage pour une vidéo de plus de vingt minutes.
const ENDLESS_SIDE: usize = 640;
/// Une vidéo si longue que sa copie met du temps à venir.
pub const ENDLESS: f64 = 1200.0;
/// Cadence au-delà de laquelle on saute des images.
pub const FPS: f64 = 30.0;
const QUALITY: u8 = 72;
/// Place maximale de toutes les copies.
const ROOM: u64 = 3 << 30;
const MAGIC: &[u8; 8] = b"MDCOPIE1";

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    rank: u32,
    at: u64,
    len: u32,
}

pub struct Light {
    file: Mutex<Option<File>>,
    spots: RwLock<Vec<Spot>>,
    /// Images du fichier d'origine déjà passées en revue.
    upto: AtomicUsize,
    total: usize,
    failed: AtomicBool,
    stop: AtomicBool,
    recent: Mutex<Vec<(u32, Arc<Asset>)>>,
}

/// Tenue par la vidéo : quand elle disparaît, la préparation s'arrête.
pub struct Handle(Arc<Light>);

impl std::ops::Deref for Handle {
    type Target = Arc<Light>;

    fn deref(&self) -> &Arc<Light> {
        &self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

impl Light {
    /// Reprend la copie d'une fois précédente, ou lance sa préparation.
    pub fn start(path: &Path, index: Arc<Index>, tint: Tint, dir: &Path) -> Handle {
        let light = Arc::new(Light {
            file: Mutex::new(None),
            spots: RwLock::default(),
            upto: AtomicUsize::new(0),
            total: index.len(),
            failed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            recent: Mutex::default(),
        });
        let target = dir.join(format!("{:016x}.apercu", key(path, &index)));
        if light.resume(&target).is_none() {
            let (me, path) = (light.clone(), path.to_owned());
            std::thread::spawn(move || {
                static COUNT: AtomicU64 = AtomicU64::new(0);
                let n = COUNT.fetch_add(1, Relaxed);
                let part = target.with_extension(format!("{}-{n}.part", std::process::id()));
                let done = guarded(|| me.make(&path, &index, tint, &part, &target));
                if done.is_err() {
                    me.failed.store(true, Relaxed);
                    *lock(&me.file) = None;
                    _ = fs::remove_file(&part);
                }
            });
        }
        Handle(light)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
    }

    pub fn has(&self, n: usize) -> bool {
        n < self.upto.load(Relaxed) || self.failed()
    }

    pub fn progress(&self) -> Option<f32> {
        let n = self.upto.load(Relaxed);
        (n < self.total && !self.failed()).then(|| n as f32 / self.total as f32)
    }

    /// Les deux images de la copie qui entourent celle de rang `n`.
    pub fn around(self: &Arc<Self>, n: usize) -> Option<(usize, usize)> {
        let spots = self.spots.read().unwrap_or_else(|e| e.into_inner());
        let i = spots.partition_point(|s| s.rank as usize <= n);
        if i > 0 && i == spots.len() && !self.has(self.total - 1) {
            // La suivante arrive : l'aperçu sera refait avec elle.
            let next = self.upto.load(Relaxed).max(n + 1).min(self.total - 1);
            wish(Want::Light(self.clone(), next));
        }
        Some((spots.get(i.checked_sub(1)?)?.rank as usize, spots.get(i)?.rank as usize))
    }

    /// Images de la copie juste avant et juste après celle de rang `n`.
    pub fn beside(&self, n: usize) -> (Option<usize>, Option<usize>) {
        let spots = self.spots.read().unwrap_or_else(|e| e.into_inner());
        let i = spots.partition_point(|s| (s.rank as usize) < n);
        let at = |i: Option<usize>| spots.get(i?).map(|s| s.rank as usize);
        (at(i.checked_sub(1)), at(Some(i + 1)))
    }

    /// Image de rang `n`, ou la plus proche déjà prête, avec son rang à elle.
    pub fn picture(self: &Arc<Self>, n: usize) -> Option<(usize, Arc<Asset>)> {
        if !self.has(n) {
            wish(Want::Light(self.clone(), n));
        }
        let spot = {
            let spots = self.spots.read().unwrap_or_else(|e| e.into_inner());
            *spots.get(spots.partition_point(|s| s.rank as usize <= n).max(1) - 1)?
        };
        if let Some(a) = lock(&self.recent).iter().find(|r| r.0 == spot.rank) {
            return Some((spot.rank as usize, a.1.clone()));
        }
        let mut b = vec![0; spot.len as usize];
        {
            let mut f = lock(&self.file);
            let f = f.as_mut()?;
            f.seek(SeekFrom::Start(spot.at)).ok()?;
            f.read_exact(&mut b).ok()?;
        }
        let img = image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg).ok()?.into_rgb8();
        let mut pm = tiny_skia::Pixmap::new(img.width(), img.height())?;
        for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(3)) {
            d.copy_from_slice(&[s[0], s[1], s[2], 255]);
        }
        let a = Arc::new(Asset::plain(pm));
        let mut recent = lock(&self.recent);
        recent.push((spot.rank, a.clone()));
        if recent.len() > 6 {
            recent.remove(0);
        }
        Some((spot.rank as usize, a))
    }

    /// Rouvre une copie terminée.
    fn resume(&self, target: &Path) -> Option<()> {
        let mut f = File::open(target).ok()?;
        let size = f.seek(SeekFrom::End(0)).ok()?;
        f.seek(SeekFrom::Start(size.checked_sub(16)?)).ok()?;
        let mut tail = [0; 16];
        f.read_exact(&mut tail).ok()?;
        let mut r = Bytes(&tail);
        let (n, total) = (r.u32()? as usize, r.u32()? as usize);
        if &tail[8..] != MAGIC || total != self.total || n == 0 {
            return None;
        }
        f.seek(SeekFrom::Start(size.checked_sub(16 + n as u64 * 16)?)).ok()?;
        let mut b = vec![0; n * 16];
        f.read_exact(&mut b).ok()?;
        let mut r = Bytes(&b);
        let spots: Option<Vec<Spot>> =
            (0..n).map(|_| Some(Spot { rank: r.u32()?, at: r.u64()?, len: r.u32()? })).collect();
        // Les copies les plus anciennes partent d'abord : celle-ci vient de resservir.
        _ = File::options().append(true).open(target).and_then(|f| f.set_modified(SystemTime::now()));
        *self.spots.write().ok()? = spots?;
        *lock(&self.file) = Some(f);
        self.upto.store(self.total, Relaxed);
        Some(())
    }

    fn make(&self, path: &Path, index: &Arc<Index>, tint: Tint, part: &Path, target: &Path) -> Result<(), String> {
        let io = |e: std::io::Error| e.to_string();
        let dir = target.parent().ok_or("dossier inconnu")?;
        fs::create_dir_all(dir).map_err(io)?;
        let mut out = File::create(part).map_err(io)?;
        *lock(&self.file) = Some(File::open(part).map_err(io)?);
        out.write_all(MAGIC).map_err(io)?;
        let mut reader = Reader::new(path, index.clone(), threads())?;
        reader.seek(index.first, 0)?;
        let lanes = threads();
        let side = if index.duration > ENDLESS { ENDLESS_SIDE } else if index.duration > 300.0 { LONG_SIDE } else { SIDE };
        let mut at = MAGIC.len() as u64;
        std::thread::scope(|sc| {
            let (mut give, mut take) = (Vec::new(), Vec::new());
            for _ in 0..lanes {
                let (tx, jobs) = sync_channel::<(u32, Planes)>(1);
                let (done, rx) = sync_channel::<(u32, Vec<u8>)>(1);
                give.push(tx);
                take.push(rx);
                sc.spawn(move || {
                    for (rank, p) in jobs {
                        let Some(b) = squeeze(&p, tint, index.track.turn, side, QUALITY) else { return };
                        if done.send((rank, b)).is_err() {
                            return;
                        }
                    }
                });
            }
            let (out, at) = (&mut out, &mut at);
            let writer = sc.spawn(move || {
                for lane in take.iter().cycle() {
                    let Ok((rank, b)) = lane.recv() else { break };
                    out.write_all(&b).map_err(io)?;
                    let spot = Spot { rank, at: *at, len: b.len() as u32 };
                    self.spots.write().unwrap_or_else(|e| e.into_inner()).push(spot);
                    self.upto.store(rank as usize + 1, Relaxed);
                    *at += b.len() as u64;
                }
                Ok::<_, String>(())
            });
            let (mut last, mut lane) = (f64::MIN, 0);
            while let Some((n, p)) = reader.next()? {
                if self.stop.load(Relaxed) {
                    return Err("abandon".into());
                }
                if n < index.first || index.pts(n) - last < GAP {
                    continue;
                }
                last = index.pts(n);
                if give[lane].send((n as u32, p)).is_err() {
                    break;
                }
                lane = (lane + 1) % lanes;
            }
            drop(give);
            writer.join().map_err(|_| "écriture interrompue")?
        })?;
        let spots = self.spots.read().unwrap_or_else(|e| e.into_inner()).clone();
        if spots.is_empty() {
            return Err("aucune image".into());
        }
        self.upto.store(self.total, Relaxed);
        // La copie sert déjà ; la ranger pour la prochaine fois est un plus.
        let mut tail = BufWriter::new(out);
        let saved = spots
            .iter()
            .try_for_each(|s| {
                tail.write_all(&s.rank.to_be_bytes())?;
                tail.write_all(&s.at.to_be_bytes())?;
                tail.write_all(&s.len.to_be_bytes())
            })
            .and_then(|_| tail.write_all(&(spots.len() as u32).to_be_bytes()))
            .and_then(|_| tail.write_all(&(self.total as u32).to_be_bytes()))
            .and_then(|_| tail.write_all(MAGIC))
            .and_then(|_| tail.flush());
        drop(tail);
        if saved.and_then(|_| fs::rename(part, target)).is_ok() {
            tidy(dir, ROOM);
        }
        Ok(())
    }
}

/// Réduit et compresse une image.
pub fn squeeze(p: &Planes, tint: Tint, turn: u8, side: usize, quality: u8) -> Option<Vec<u8>> {
    let shrink = (0..8).find(|s| p.w.max(p.h) >> s <= side)?;
    let pm = color::to_rgba(p, tint, turn, shrink)?;
    let (w, h) = (u16::try_from(pm.width()).ok()?, u16::try_from(pm.height()).ok()?);
    let mut out = Vec::new();
    let mut enc = Encoder::new(&mut out, quality);
    enc.set_sampling_factor(SamplingFactor::F_2_2);
    enc.encode(pm.data(), w, h, ColorType::Rgba).ok()?;
    Some(out)
}

/// Un fichier modifié ou remplacé donne une autre clé, une autre partie du même aussi.
pub fn key(path: &Path, index: &Index) -> u64 {
    let meta = fs::metadata(path).ok();
    let time = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
    let mut text = format!("{}|{}|{}", path.display(), meta.map_or(0, |m| m.len()), time.map_or(0, |t| t.as_nanos()));
    if let Some([a, b]) = index.span {
        text += &format!("|{a:.3}|{b:.3}");
    }
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Ne garde que les copies les plus récentes, et retire les restes d'une préparation interrompue.
fn tidy(dir: &Path, room: u64) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut all: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for e in list.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let (path, time) = (e.path(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        match path.extension().and_then(|e| e.to_str()) {
            Some("part") if time.elapsed().is_ok_and(|t| t > Duration::from_secs(86_400)) => _ = fs::remove_file(path),
            Some("apercu" | "decoupe" | "suivi" | "point" | "efface") => all.push((time, m.len(), path)),
            _ => {}
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    let mut sum = 0;
    // La plus récente vient d'être faite : elle reste, quelle que soit sa taille.
    for (_, size, path) in all.into_iter().skip(1) {
        sum += size;
        if sum > room {
            _ = fs::remove_file(path);
        }
    }
}
