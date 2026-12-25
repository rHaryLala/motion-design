//! Écriture d'un fichier MP4 : une piste H.264 à cadence fixe et, s'il y a du son, une piste AAC.

use super::aac::{Aac, PACKET};
use crate::audio::RATE;
use std::io::{Seek, SeekFrom, Write};

/// Emplacement des morceaux d'une piste dans le fichier.
#[derive(Default)]
struct Track {
    /// Taille de chaque image ou paquet de son.
    sizes: Vec<u32>,
    /// Suites ininterrompues : position et nombre d'éléments.
    chunks: Vec<(u64, u32)>,
    end: u64,
}

impl Track {
    fn add(&mut self, at: u64, size: u32) {
        match self.chunks.last_mut() {
            Some(c) if self.end == at => c.1 += 1,
            _ => self.chunks.push((at, 1)),
        }
        self.sizes.push(size);
        self.end = at + size as u64;
    }

    /// Tables qui permettent au lecteur de retrouver chaque élément.
    fn tables(&self) -> [Vec<u8>; 3] {
        let mut runs: Vec<[u32; 3]> = Vec::new();
        for (i, c) in self.chunks.iter().enumerate() {
            if runs.last().is_none_or(|r| r[1] != c.1) {
                runs.push([i as u32 + 1, c.1, 1]);
            }
        }
        let stsc = atom(b"stsc", |b| {
            u32s(b, &[0, runs.len() as u32]);
            runs.iter().for_each(|r| u32s(b, r));
        });
        let stsz = atom(b"stsz", |b| {
            u32s(b, &[0, 0, self.sizes.len() as u32]);
            u32s(b, &self.sizes);
        });
        let co64 = atom(b"co64", |b| {
            u32s(b, &[0, self.chunks.len() as u32]);
            self.chunks.iter().for_each(|c| b.extend(c.0.to_be_bytes()));
        });
        [stsc, stsz, co64]
    }
}

pub struct Writer<W: Write + Seek> {
    out: W,
    w: u32,
    h: u32,
    fps: u32,
    sps: Vec<u8>,
    pps: Vec<u8>,
    video: Track,
    /// Numéros des images de référence.
    keys: Vec<u32>,
    sound: Option<Aac>,
    audio: Track,
    data_at: u64,
    pos: u64,
}

/// Unités de temps par image : 1000 garde des durées exactes à toutes les cadences.
const TICKS: u32 = 1000;

fn io(e: std::io::Error) -> String {
    format!("Écriture impossible : {e}")
}

fn u32s(b: &mut Vec<u8>, v: &[u32]) {
    v.iter().for_each(|v| b.extend(v.to_be_bytes()));
}

fn matrix(b: &mut Vec<u8>) {
    u32s(b, &[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000]);
}

fn join(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    atom(name, |b| parts.iter().for_each(|p| b.extend(*p)))
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut out: W, w: u32, h: u32, fps: u32, sound: Option<Aac>) -> Result<Self, String> {
        let mut head = atom(b"ftyp", |b| {
            b.extend(b"isom");
            b.extend(512u32.to_be_bytes());
            b.extend(b"isomiso2avc1mp41");
        });
        // Bloc de données à taille sur 64 bits, complétée à la fin.
        head.extend(1u32.to_be_bytes());
        head.extend(b"mdat");
        head.extend(0u64.to_be_bytes());
        out.write_all(&head).map_err(io)?;
        let at = head.len() as u64;
        Ok(Writer {
            out,
            w,
            h,
            fps,
            sps: vec![],
            pps: vec![],
            video: Track::default(),
            keys: vec![],
            sound,
            audio: Track::default(),
            data_at: at,
            pos: at,
        })
    }

    /// Ajoute une image, reçue au format « Annex B » (blocs séparés par 00 00 01).
    pub fn frame(&mut self, bits: &[u8]) -> Result<(), String> {
        // Le son avance par demi-secondes, juste devant l'image : la lecture reste fluide.
        let t = self.video.sizes.len() as f64 / self.fps as f64;
        if self.audio.sizes.len() as f64 * PACKET as f64 / RATE as f64 <= t {
            self.sound_until(t + 0.5)?;
        }
        let mut size = 0;
        let mut key = false;
        for nal in nals(bits) {
            match nal[0] & 0x1f {
                7 => self.sps = nal.to_vec(),
                8 => self.pps = nal.to_vec(),
                kind => {
                    key |= kind == 5;
                    self.out.write_all(&(nal.len() as u32).to_be_bytes()).map_err(io)?;
                    self.out.write_all(nal).map_err(io)?;
                    size += 4 + nal.len() as u32;
                }
            }
        }
        if size == 0 {
            return Err("L'encodeur n'a produit aucune image.".into());
        }
        self.video.add(self.pos, size);
        if key {
            self.keys.push(self.video.sizes.len() as u32);
        }
        self.pos += size as u64;
        Ok(())
    }

    fn sound_until(&mut self, t: f64) -> Result<(), String> {
        let Some(s) = &self.sound else { return Ok(()) };
        let n = (t * RATE as f64 / PACKET as f64).ceil() as usize;
        for p in s.packets.iter().take(n).skip(self.audio.sizes.len()) {
            self.out.write_all(p).map_err(io)?;
            self.audio.add(self.pos, p.len() as u32);
            self.pos += p.len() as u64;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        if self.sps.len() < 4 || self.pps.is_empty() {
            return Err("En-tête vidéo manquant.".into());
        }
        self.sound_until(f64::MAX)?;
        let moov = self.moov();
        self.out.write_all(&moov).map_err(io)?;
        self.out.seek(SeekFrom::Start(self.data_at - 8)).map_err(io)?;
        let size = self.pos - self.data_at + 16;
        self.out.write_all(&size.to_be_bytes()).map_err(io)?;
        self.out.flush().map_err(io)
    }

    fn moov(&self) -> Vec<u8> {
        // Durées en échantillons de son : exactes à toutes les cadences d'image proposées.
        let n = self.video.sizes.len() as u64;
        let len = (n * RATE as u64 / self.fps as u64) as u32;
        let mvhd = atom(b"mvhd", |b| {
            u32s(b, &[0, 0, 0, RATE, len, 0x10000]);
            b.extend(0x0100u16.to_be_bytes());
            b.extend([0; 10]);
            matrix(b);
            b.extend([0; 24]);
            u32s(b, &[if self.sound.is_some() { 3 } else { 2 }]);
        });
        let video = self.video_track(len);
        match &self.sound {
            Some(s) => join(b"moov", &[&mvhd, &video, &self.sound_track(s, len)]),
            None => join(b"moov", &[&mvhd, &video]),
        }
    }

    fn video_track(&self, len: u32) -> Vec<u8> {
        let n = self.video.sizes.len() as u32;
        let tkhd = atom(b"tkhd", |b| {
            u32s(b, &[3, 0, 0, 1, 0, len, 0, 0, 0, 0]);
            matrix(b);
            u32s(b, &[self.w << 16, self.h << 16]);
        });
        let vmhd = atom(b"vmhd", |b| {
            u32s(b, &[1]);
            b.extend([0; 8]);
        });
        let avcc = atom(b"avcC", |b| {
            b.extend([1, self.sps[1], self.sps[2], self.sps[3], 0xFF, 0xE1]);
            b.extend((self.sps.len() as u16).to_be_bytes());
            b.extend(&self.sps);
            b.push(1);
            b.extend((self.pps.len() as u16).to_be_bytes());
            b.extend(&self.pps);
            if matches!(self.sps[1], 100 | 110 | 122 | 144) {
                // Profil High : 4:2:0 sur 8 bits.
                b.extend([0xFD, 0xF8, 0xF8, 0]);
            }
        });
        let colr = atom(b"colr", |b| {
            b.extend(b"nclx");
            b.extend([0, 1, 0, 1, 0, 1, 0]);
        });
        let avc1 = atom(b"avc1", |b| {
            b.extend([0, 0, 0, 0, 0, 0, 0, 1]);
            b.extend([0; 16]);
            b.extend((self.w as u16).to_be_bytes());
            b.extend((self.h as u16).to_be_bytes());
            u32s(b, &[0x0048_0000, 0x0048_0000, 0]);
            b.extend([0, 1]);
            b.extend([0; 32]);
            b.extend([0, 0x18, 0xFF, 0xFF]);
            b.extend(&avcc);
            b.extend(&colr);
        });
        let stts = atom(b"stts", |b| u32s(b, &[0, 1, n, TICKS]));
        let stss = atom(b"stss", |b| {
            u32s(b, &[0, self.keys.len() as u32]);
            u32s(b, &self.keys);
        });
        let mdia = media((self.fps * TICKS, n * TICKS), b"vide", &vmhd, &avc1, &[&stts, &stss], &self.video);
        join(b"trak", &[&tkhd, &mdia])
    }

    fn sound_track(&self, s: &Aac, len: u32) -> Vec<u8> {
        let n = self.audio.sizes.len() as u32;
        let tkhd = atom(b"tkhd", |b| {
            u32s(b, &[3, 0, 0, 2, 0, len, 0, 0, 0, 0x0100_0000]);
            matrix(b);
            u32s(b, &[0, 0]);
        });
        // On saute le silence ajouté par l'encodeur : le son tombe pile sur l'image.
        let elst = atom(b"elst", |b| u32s(b, &[0, 1, s.samples as u32, s.delay, 0x10000]));
        let edts = join(b"edts", &[&elst]);
        let smhd = atom(b"smhd", |b| u32s(b, &[0, 0]));
        let esds = atom(b"esds", |b| {
            let k = s.config.len() as u8;
            u32s(b, &[0]);
            b.extend([3, 23 + k, 0, 2, 0]);
            // Son AAC (0x40), flux audio (0x15), mémoire tampon, débits maximal et moyen.
            b.extend([4, 15 + k, 0x40, 0x15, 0, 0x18, 0]);
            u32s(b, &[s.bitrate, s.bitrate]);
            b.extend([5, k]);
            b.extend(&s.config);
            b.extend([6, 1, 2]);
        });
        let mp4a = atom(b"mp4a", |b| {
            b.extend([0, 0, 0, 0, 0, 0, 0, 1]);
            b.extend([0; 8]);
            b.extend([0, 2, 0, 16, 0, 0, 0, 0]);
            u32s(b, &[RATE << 16]);
            b.extend(&esds);
        });
        let stts = atom(b"stts", |b| u32s(b, &[0, 1, n, PACKET as u32]));
        let mdia = media((RATE, n * PACKET as u32), b"soun", &smhd, &mp4a, &[&stts], &self.audio);
        join(b"trak", &[&tkhd, &edts, &mdia])
    }
}

/// Partie commune aux deux pistes. `time` : unités par seconde et durée.
fn media(
    time: (u32, u32),
    kind: &[u8; 4],
    head: &[u8],
    entry: &[u8],
    tables: &[&[u8]],
    track: &Track,
) -> Vec<u8> {
    let mdhd = atom(b"mdhd", |b| {
        u32s(b, &[0, 0, 0, time.0, time.1]);
        b.extend([0x55, 0xC4, 0, 0]);
    });
    let hdlr = atom(b"hdlr", |b| {
        u32s(b, &[0, 0]);
        b.extend(kind);
        b.extend([0; 12]);
        b.extend(b"Motion Design\0");
    });
    let url = atom(b"url ", |b| u32s(b, &[1]));
    let dref = atom(b"dref", |b| {
        u32s(b, &[0, 1]);
        b.extend(&url);
    });
    let dinf = join(b"dinf", &[&dref]);
    let stsd = atom(b"stsd", |b| {
        u32s(b, &[0, 1]);
        b.extend(entry);
    });
    let place = track.tables();
    let stbl = atom(b"stbl", |b| {
        b.extend(&stsd);
        tables.iter().for_each(|t| b.extend(*t));
        place.iter().for_each(|t| b.extend(t));
    });
    let minf = join(b"minf", &[head, &dinf, &stbl]);
    join(b"mdia", &[&mdhd, &hdlr, &minf])
}

fn atom(name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut b = vec![0; 4];
    b.extend(name);
    fill(&mut b);
    let n = b.len() as u32;
    b[..4].copy_from_slice(&n.to_be_bytes());
    b
}

/// Sépare les blocs d'un flux « Annex B ».
fn nals(b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).copied().unwrap_or(b.len());
        // Un séparateur long (00 00 00 01) laisse un zéro en trop.
        while end > s + 3 && b[end - 1] == 0 {
            end -= 1;
        }
        if end > s + 3 {
            out.push(&b[s + 3..end]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_annex_b_with_short_and_long_separators() {
        let b = [0, 0, 0, 1, 0x67, 9, 0, 0, 1, 0x68, 8, 0, 0, 0, 1, 0x65, 1, 0, 2];
        assert_eq!(nals(&b), [&[0x67, 9][..], &[0x68, 8], &[0x65, 1, 0, 2]]);
        assert!(nals(&[1, 2, 3]).is_empty());
    }

    #[test]
    fn neighbours_share_a_chunk_until_the_other_track_cuts_in() {
        let mut t = Track::default();
        t.add(100, 10);
        t.add(110, 5);
        t.add(200, 7);
        assert_eq!(t.chunks, [(100, 2), (200, 1)]);
        assert_eq!(t.sizes, [10, 5, 7]);
    }
}
