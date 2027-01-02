//! Table des images d'un fichier vidéo : où est chacune, quand la montrer, d'où repartir pour la décoder.
//! Les données elles-mêmes ne sont pas parcourues : un fichier de plusieurs Go s'ouvre aussitôt.

use super::{mkv, mp4};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
}

/// Une image dans le fichier. Rangées dans l'ordre de décodage.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub at: u64,
    pub size: u32,
    /// Instant où elle s'affiche, en secondes.
    pub pts: f64,
    /// Image complète, qu'on peut décoder sans les précédentes.
    pub key: bool,
}

/// Codes de couleur de la norme H.273. 2 : inconnu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
    pub full: bool,
}

impl Default for Tint {
    fn default() -> Tint {
        Tint { primaries: 2, transfer: 2, matrix: 2, full: false }
    }
}

/// Ce qu'un lecteur de conteneur a trouvé.
#[derive(Debug)]
pub struct Track {
    pub codec: Codec,
    /// Réglages du décodeur, tels que le conteneur les range (`avcC` ou `hvcC`).
    pub config: Vec<u8>,
    /// Octets retirés du début de chaque image par le conteneur.
    pub prefix: Vec<u8>,
    pub samples: Vec<Sample>,
    /// Largeur d'un pixel divisée par sa hauteur.
    pub pixel: f64,
    /// Quarts de tour à faire dans le sens des aiguilles d'une montre.
    pub turn: u8,
    pub tint: Option<Tint>,
    /// Durée annoncée par la liste de montage.
    pub len: Option<f64>,
    pub sound: bool,
    /// Places de quatre octets à remplacer par « free » pour ne laisser voir que le son.
    pub hidden: Vec<u64>,
    /// Décalage à ajouter aux instants du son.
    pub sound_shift: f64,
}

#[derive(Debug)]
pub struct Index {
    pub track: Track,
    /// Rang d'affichage vers rang de décodage, et l'inverse.
    pub order: Vec<u32>,
    pub rank: Vec<u32>,
    /// Première image montrée, en rang d'affichage.
    pub first: usize,
    /// Durée moyenne d'une image.
    pub step: f64,
    /// Durée habituelle d'une image, sans compter les arrêts d'un enregistrement d'écran.
    pub usual: f64,
    pub duration: f64,
    /// Nombre d'images que le décodeur doit garder avant d'être sûr de l'ordre d'affichage.
    pub depth: usize,
    /// Les instants du fichier où elle commence et finit, quand ce n'en est qu'une partie.
    pub span: Option<[f64; 2]>,
}

/// Écart minimal entre deux images de la copie légère.
pub const GAP: f64 = 0.75 / super::light::FPS;
/// Images par seconde à partir desquelles un mouvement paraît fluide : 24, aux arrondis près.
const FLUID: f64 = 23.8;

/// Au-delà, le son et la copie légère prendraient trop de place.
pub const MAX_MINUTES: f64 = 75.0;

/// Ce qu'on prend d'un fichier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Tout, s'il n'est pas trop long.
    All,
    /// Tout, même très long : pour en regarder des images, pas pour le monter.
    Whole,
    /// Ce qui va d'un instant à un autre. Le reste du fichier n'existe plus.
    Span([f64; 2]),
}

pub fn read(f: &mut File, part: Part) -> Result<Index, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(|_| "le fichier est vide ou incomplet")?;
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let track = match &head {
        [0x1A, 0x45, 0xDF, 0xA3, ..] => mkv::read(f, len)?,
        [_, _, _, _, b'f', b't', b'y', b'p', ..]
        | [_, _, _, _, b'm', b'o', b'o', b'v', ..]
        | [_, _, _, _, b'w', b'i', b'd', b'e', ..]
        | [_, _, _, _, b'f', b'r', b'e', b'e', ..]
        | [_, _, _, _, b'm', b'd', b'a', b't', ..] => mp4::read(f, len)?,
        _ => return Err("ce type de fichier n'est pas pris en charge (MP4, MOV et MKV le sont)".into()),
    };
    Index::new(track, len, part)
}

impl Index {
    fn new(mut t: Track, len: u64, part: Part) -> Result<Index, String> {
        // Un enregistrement interrompu reste utilisable jusqu'à la coupure.
        t.samples.retain(|s| s.pts.is_finite() && s.size > 0);
        let whole = t.samples.iter().position(|s| s.at.saturating_add(s.size as u64) > len);
        t.samples.truncate(whole.unwrap_or(usize::MAX));
        // Avant la première image complète, rien n'est décodable.
        let start = t.samples.iter().position(|s| s.key).unwrap_or(0);
        t.samples.drain(..start);
        if t.samples.is_empty() {
            return Err("il ne contient aucune image lisible".into());
        }
        let n = t.samples.len();
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|a, b| t.samples[*a as usize].pts.total_cmp(&t.samples[*b as usize].pts));
        let mut rank = vec![0; n];
        order.iter().enumerate().for_each(|(r, i)| rank[*i as usize] = r as u32);
        let pts = |r: usize| t.samples[order[r] as usize].pts;
        // Une liste de montage peut cacher le début : la première image est la dernière avant zéro.
        let first = order.partition_point(|i| t.samples[*i as usize].pts <= 1e-4).saturating_sub(1);
        let origin = pts(first).max(0.0);
        let last = pts(n - 1);
        let step = if n - first > 1 { (last - pts(first)) / (n - 1 - first) as f64 } else { 1.0 / 30.0 };
        let step = if step > 1e-4 { step } else { 1.0 / 30.0 };
        let end = last + step - origin;
        let duration = t.len.map_or(end, |l| if l > step { end.min(l) } else { end });
        if let Part::Span([a, b]) = part {
            let (a, b) = (a.max(0.0), b.min(duration));
            if !(b - a >= step) {
                return Err("cette partie est vide".into());
            }
            let pts = |i: usize| t.samples[i].pts - origin;
            // De la dernière image complète d'avant, à la première d'après : un décodeur ne peut ni partir ni finir ailleurs.
            let head = (0..n).rev().find(|i| t.samples[*i].key && pts(*i) <= a + 1e-4).unwrap_or(0);
            let tail = (head + 1..n).find(|i| t.samples[*i].key && pts(*i) >= b).unwrap_or(n);
            t.samples.truncate(tail);
            t.samples.drain(..head);
            t.samples.iter_mut().for_each(|s| s.pts -= origin + a);
            (t.sound_shift, t.len) = (t.sound_shift - origin - a, Some(b - a));
            return Ok(Index { span: Some([a, b]), ..Index::new(t, u64::MAX, Part::All)? });
        }
        if part == Part::All && duration > MAX_MINUTES * 60.0 {
            return Err(format!("elle dure plus de {MAX_MINUTES:.0} minutes. Ouvre-la seule pour en choisir une partie"));
        }
        // Images déjà décodées qui doivent encore attendre celle-ci.
        let depth = (0..n)
            .map(|i| (i.saturating_sub(16)..i).filter(|j| rank[*j] > rank[i]).count())
            .max()
            .unwrap_or(0);
        let mut gaps: Vec<f64> = (first + 1..n).map(|r| pts(r) - pts(r - 1)).filter(|d| *d > 1e-4).collect();
        let half = gaps.len() / 2;
        let usual = if gaps.is_empty() { step } else { *gaps.select_nth_unstable_by(half, f64::total_cmp).1 };
        for s in &mut t.samples {
            s.pts -= origin;
        }
        t.sound_shift -= origin;
        Ok(Index { track: t, order, rank, first, step, usual, duration, depth, span: None })
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn pts(&self, r: usize) -> f64 {
        self.track.samples[self.order[r] as usize].pts
    }

    /// Image affichée à l'instant `t`, en rang d'affichage. Les instants du fichier sont souvent
    /// arrondis : une image attendue dans un instant est déjà la bonne.
    pub fn at(&self, t: f64) -> usize {
        let t = t + (self.step * 0.25).min(0.008);
        let r = self.order.partition_point(|i| self.track.samples[*i as usize].pts <= t);
        r.saturating_sub(1).max(self.first)
    }

    /// Dernière image commencée à l'instant `t`, sans arrondi.
    pub fn begun(&self, t: f64) -> usize {
        let r = self.order.partition_point(|i| self.track.samples[*i as usize].pts <= t + 1e-5);
        r.saturating_sub(1).max(self.first)
    }

    /// Part de l'image `b` dans son mélange avec `a`, qui la précède, à l'instant `t` d'une vidéo
    /// ralentie à `speed`. `usual` : durée habituelle d'une image.
    pub fn share(&self, a: usize, b: usize, t: f64, speed: f64, usual: f64) -> f32 {
        let (from, to) = (self.pts(a), self.pts(b));
        // Une image restée longtemps à l'écran ne se fond qu'à la fin de son arrêt.
        let gap = to - from;
        let span = gap.min(usual * 1.1);
        // Dans un MKV, les durées sont arrondies au millième : on juge sur la plus courte.
        if span < 1e-4 || speed / gap.min(usual) >= FLUID { 0.0 } else { (1.0 - (to - t) / span).clamp(0.0, 1.0) as f32 }
    }

    /// Images de la copie légère et du suivi : toutes, sauf si la cadence dépasse 30 par seconde.
    pub fn spaced(&self) -> Vec<u32> {
        let mut last = f64::MIN;
        let keep = |n: &usize| {
            let far = self.pts(*n) - last >= GAP;
            if far {
                last = self.pts(*n);
            }
            far
        };
        (self.first..self.len()).filter(keep).map(|n| n as u32).collect()
    }

    /// Image complète d'où partir pour décoder l'image de rang `r`.
    pub fn key(&self, r: usize) -> usize {
        let s = &self.track.samples;
        let i = self.order[r] as usize;
        // Une image affichée avant l'image complète qui la précède dans le fichier a besoin de la précédente.
        (0..=i).rev().find(|k| s[*k].key && self.rank[*k] as usize <= r).unwrap_or(0)
    }
}

/// Nom courant d'un format qu'on ne sait pas lire.
pub fn refused(name: &str) -> String {
    format!("ses images sont en {name}. Convertis-la d'abord en MP4 (H.264)")
}

/// Lecture d'entiers dans un tableau d'octets, sans jamais en sortir.
pub struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    pub fn uint(&mut self, n: usize) -> Option<u64> {
        Some(self.take(n)?.iter().fold(0, |v, b| v << 8 | *b as u64))
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.uint(1).map(|v| v as u8)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.uint(2).map(|v| v as u16)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.uint(4).map(|v| v as u32)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.uint(8)
    }
}

/// Fichier vidéo dont on ne laisse voir que les pistes de son : la bibliothèque qui le lit
/// n'a pas à comprendre les autres.
pub struct SoundOnly {
    file: File,
    at: u64,
    hidden: Vec<u64>,
}

impl SoundOnly {
    pub fn open(path: &std::path::Path, hidden: &[u64]) -> std::io::Result<SoundOnly> {
        Ok(SoundOnly { file: File::open(path)?, at: 0, hidden: hidden.to_vec() })
    }
}

impl Read for SoundOnly {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        for h in &self.hidden {
            for (k, c) in b"free".iter().enumerate() {
                let i = (h + k as u64).checked_sub(self.at).map(|i| i as usize);
                if let Some(b) = i.and_then(|i| buf[..n].get_mut(i)) {
                    *b = *c;
                }
            }
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for SoundOnly {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = self.file.seek(to)?;
        Ok(self.at)
    }
}

impl symphonia::core::io::MediaSource for SoundOnly {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.file.metadata().ok().map(|m| m.len())
    }
}
