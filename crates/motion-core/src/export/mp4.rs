//! Écriture d'un fichier MP4 contenant une seule piste H.264 à cadence fixe.

use std::io::{Seek, SeekFrom, Write};

pub struct Writer<W: Write + Seek> {
    out: W,
    w: u32,
    h: u32,
    fps: u32,
    sps: Vec<u8>,
    pps: Vec<u8>,
    /// Taille de chaque image et position des images de référence.
    sizes: Vec<u32>,
    keys: Vec<u32>,
    data_at: u64,
    pos: u64,
}

/// Unités de temps par image : 1000 garde des durées exactes à toutes les cadences.
const TICKS: u32 = 1000;

fn io(e: std::io::Error) -> String {
    format!("Écriture impossible : {e}")
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut out: W, w: u32, h: u32, fps: u32) -> Result<Self, String> {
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
            sizes: vec![],
            keys: vec![],
            data_at: at,
            pos: at,
        })
    }

    /// Ajoute une image, reçue au format « Annex B » (blocs séparés par 00 00 01).
    pub fn frame(&mut self, bits: &[u8]) -> Result<(), String> {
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
        self.sizes.push(size);
        if key {
            self.keys.push(self.sizes.len() as u32);
        }
        self.pos += size as u64;
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        if self.sps.len() < 4 || self.pps.is_empty() {
            return Err("En-tête vidéo manquant.".into());
        }
        let moov = self.moov();
        self.out.write_all(&moov).map_err(io)?;
        self.out.seek(SeekFrom::Start(self.data_at - 8)).map_err(io)?;
        let size = self.pos - self.data_at + 16;
        self.out.write_all(&size.to_be_bytes()).map_err(io)?;
        self.out.flush().map_err(io)
    }

    fn moov(&self) -> Vec<u8> {
        let n = self.sizes.len() as u32;
        let scale = self.fps * TICKS;
        let ms = (n as u64 * 1000 / self.fps as u64) as u32;
        let matrix = |b: &mut Vec<u8>| {
            for v in [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000] {
                b.extend(v.to_be_bytes());
            }
        };
        let u32s = |b: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|v| b.extend(v.to_be_bytes()));
        let mvhd = atom(b"mvhd", |b| {
            u32s(b, &[0, 0, 0, 1000, ms, 0x10000]);
            b.extend(0x0100u16.to_be_bytes());
            b.extend([0; 10]);
            matrix(b);
            b.extend([0; 24]);
            u32s(b, &[2]);
        });
        let tkhd = atom(b"tkhd", |b| {
            u32s(b, &[3, 0, 0, 1, 0, ms, 0, 0, 0, 0]);
            matrix(b);
            u32s(b, &[self.w << 16, self.h << 16]);
        });
        let mdhd = atom(b"mdhd", |b| {
            u32s(b, &[0, 0, 0, scale, n * TICKS]);
            b.extend([0x55, 0xC4, 0, 0]);
        });
        let hdlr = atom(b"hdlr", |b| {
            u32s(b, &[0, 0]);
            b.extend(b"vide");
            b.extend([0; 12]);
            b.extend(b"Motion Design\0");
        });
        let vmhd = atom(b"vmhd", |b| {
            u32s(b, &[1]);
            b.extend([0; 8]);
        });
        let url = atom(b"url ", |b| u32s(b, &[1]));
        let dref = atom(b"dref", |b| {
            u32s(b, &[0, 1]);
            b.extend(&url);
        });
        let dinf = atom(b"dinf", |b| b.extend(&dref));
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
        let stsd = atom(b"stsd", |b| {
            u32s(b, &[0, 1]);
            b.extend(&avc1);
        });
        let stts = atom(b"stts", |b| u32s(b, &[0, 1, n, TICKS]));
        let stss = atom(b"stss", |b| {
            u32s(b, &[0, self.keys.len() as u32]);
            u32s(b, &self.keys);
        });
        // Toutes les images se suivent : un seul bloc.
        let stsc = atom(b"stsc", |b| u32s(b, &[0, 1, 1, n, 1]));
        let stsz = atom(b"stsz", |b| {
            u32s(b, &[0, 0, n]);
            u32s(b, &self.sizes);
        });
        let co64 = atom(b"co64", |b| {
            u32s(b, &[0, 1]);
            b.extend(self.data_at.to_be_bytes());
        });
        let stbl = atom(b"stbl", |b| {
            for a in [&stsd, &stts, &stss, &stsc, &stsz, &co64] {
                b.extend(a);
            }
        });
        let minf = atom(b"minf", |b| {
            for a in [&vmhd, &dinf, &stbl] {
                b.extend(a);
            }
        });
        let mdia = atom(b"mdia", |b| {
            for a in [&mdhd, &hdlr, &minf] {
                b.extend(a);
            }
        });
        let trak = atom(b"trak", |b| {
            b.extend(&tkhd);
            b.extend(&mdia);
        });
        atom(b"moov", |b| {
            b.extend(&mvhd);
            b.extend(&trak);
        })
    }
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
}
