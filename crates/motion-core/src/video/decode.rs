//! Décodage des images, dans l'ordre où elles s'affichent, à partir de n'importe laquelle.

use super::index::{Codec, Index, Tint};
use rust_h264::threading::ThreadedDecoder;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

pub enum Data {
    B8([Vec<u8>; 3]),
    B16([Vec<u16>; 3]),
}

/// Image décodée : une couche de clarté et deux de couleur.
pub struct Planes {
    pub w: usize,
    pub h: usize,
    /// Réduction des couches de couleur, en puissances de deux : (1, 1) pour du 4:2:0.
    pub sub: (u32, u32),
    pub bits: u32,
    pub data: Data,
}

impl Planes {
    /// Vrai si les couches ont bien la taille annoncée : le dessin s'y fie.
    fn sound(&self) -> bool {
        let (cw, ch) = (self.w.div_ceil(1 << self.sub.0), self.h.div_ceil(1 << self.sub.1));
        let want = [self.w * self.h, cw * ch, cw * ch];
        let have = match &self.data {
            Data::B8(p) => p.each_ref().map(|p| p.len()),
            Data::B16(p) => p.each_ref().map(|p| p.len()),
        };
        self.w > 0 && self.h > 0 && have == want
    }
}

enum Dec {
    H264(Box<ThreadedDecoder>),
    H265(Box<rust_h265::Decoder>),
}

/// Image sortie du décodeur, avec son numéro d'ordre dans sa suite.
type Out = (i32, Planes);

impl Dec {
    fn new(index: &Index, threads: usize) -> Dec {
        match index.track.codec {
            Codec::H264 => Dec::H264(Box::new(ThreadedDecoder::with_max_depth(threads, index.depth.max(1)))),
            Codec::H265 => {
                Dec::H265(Box::new(rust_h265::Decoder::new().with_display_order().with_threads(threads)))
            }
        }
    }

    /// Donne une image au décodeur. Renvoie vrai si elle ouvre une nouvelle suite.
    fn feed(&mut self, b: &[u8], nal_len: usize, out: &mut VecDeque<Out>, error: &mut Option<String>) -> bool {
        let mut fresh = false;
        match self {
            Dec::H264(d) => {
                for n in rust_h264::nal::parse_avcc(b, nal_len) {
                    fresh |= n.nal_unit_type == rust_h264::nal::NalUnitType::SliceIdr;
                    match d.decode_nal(&n) {
                        Ok(v) => out.extend(v.into_iter().map(from_h264)),
                        Err(e) => note(error, e.to_string()),
                    }
                }
            }
            Dec::H265(d) => {
                for n in rust_h265::parse_hvcc(b, nal_len as u8) {
                    fresh |= n.nal_unit_type.is_idr();
                    if let Err(e) = d.decode_nal(&n) {
                        note(error, e.to_string());
                    }
                    out.extend(std::iter::from_fn(|| d.next_output()).map(from_h265));
                }
            }
        }
        fresh
    }

    fn flush(&mut self, out: &mut VecDeque<Out>) {
        match self {
            Dec::H264(d) => out.extend(d.flush().into_iter().map(from_h264)),
            Dec::H265(d) => out.extend(std::iter::from_fn(|| d.flush()).map(from_h265)),
        }
    }
}

fn note(error: &mut Option<String>, e: String) {
    error.get_or_insert(e);
}

fn from_h264(f: rust_h264::decoder::Frame) -> Out {
    let wide = |b: Vec<u8>| b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let sub = if f.chroma_format == rust_h264::decoder::ChromaFormat::Yuv422 { (1, 0) } else { (1, 1) };
    let data = if f.bit_depth > 8 { Data::B16([f.y, f.u, f.v].map(wide)) } else { Data::B8([f.y, f.u, f.v]) };
    (f.pic_order_cnt, Planes { w: f.width as usize, h: f.height as usize, sub, bits: f.bit_depth as u32, data })
}

fn from_h265(f: rust_h265::Frame) -> Out {
    use rust_h265::PixelData::*;
    let (w, h, bits) = (f.width as usize, f.height as usize, f.bit_depth as u32);
    let sub = match f.chroma_format_idc {
        3 => (0, 0),
        2 => (1, 0),
        _ => (1, 1),
    };
    let gray = f.chroma_format_idc == 0;
    let n = w.div_ceil(2) * h.div_ceil(2);
    let data = match (f.y, f.u, f.v) {
        (U8(y), ..) if gray => Data::B8([y, vec![128; n], vec![128; n]]),
        (U16(y), ..) if gray => Data::B16([y, vec![1 << (bits - 1); n], vec![1 << (bits - 1); n]]),
        (U8(y), U8(u), U8(v)) => Data::B8([y, u, v]),
        (y, u, v) => {
            let wide = |p| match p {
                U8(v) => v.into_iter().map(u16::from).collect(),
                U16(v) => v,
            };
            Data::B16([wide(y), wide(u), wide(v)])
        }
    };
    (f.pic_order_cnt, Planes { w, h, sub, bits, data })
}

/// Réglages du décodeur rangés dans le conteneur : les voilà sous forme d'image, comme les autres,
/// et la taille des longueurs qui précèdent chaque morceau d'image.
fn setup(index: &Index) -> Option<(Vec<u8>, usize)> {
    let c = &index.track.config;
    let mut r = super::index::Bytes(c);
    let mut out = Vec::new();
    let mut nal = |r: &mut super::index::Bytes| {
        let n = r.u16()? as usize;
        let b = r.take(n)?;
        out.extend((n as u32).to_be_bytes());
        out.extend(b);
        Some(())
    };
    let len = match index.track.codec {
        Codec::H264 => {
            let len = r.take(5)?[4] & 3;
            for _ in 0..r.u8()? & 31 {
                nal(&mut r)?;
            }
            for _ in 0..r.u8()? {
                nal(&mut r)?;
            }
            len
        }
        Codec::H265 => {
            let len = r.take(22)?[21] & 3;
            for _ in 0..r.u8()? {
                r.u8()?;
                for _ in 0..r.u16()? {
                    nal(&mut r)?;
                }
            }
            len
        }
    };
    Some((out, len as usize + 1))
}

/// Couleurs annoncées par le flux lui-même, quand le conteneur n'en dit rien.
pub fn own_tint(index: &Index) -> Option<Tint> {
    if index.track.codec != Codec::H264 {
        return None;
    }
    let (b, _) = setup(index)?;
    let nals = rust_h264::nal::parse_avcc(&b, 4);
    let s = nals.iter().find_map(|n| rust_h264::nal::parse_sps_info(n).ok())?;
    Some(Tint { primaries: s.primaries, transfer: s.transfer, matrix: s.matrix, full: s.full_range })
}

/// Lecteur posé quelque part dans le fichier, qui avance image par image.
pub struct Reader {
    file: File,
    index: Arc<Index>,
    threads: usize,
    dec: Dec,
    nal_len: usize,
    /// Prochaine image à donner au décodeur, en rang de décodage.
    fed: usize,
    /// Rang d'affichage de la prochaine image attendue en sortie.
    next: usize,
    /// Image complète d'où l'on est parti.
    from: usize,
    /// Images déjà données qui ouvrent une nouvelle suite.
    starts: VecDeque<usize>,
    last: i32,
    out: VecDeque<Out>,
    ended: bool,
    error: Option<String>,
    /// Nombre de fois qu'il a fallu repartir d'une image complète.
    pub jumps: usize,
}

impl Reader {
    pub fn new(path: &Path, index: Arc<Index>, threads: usize) -> Result<Reader, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let dec = Dec::new(&index, threads);
        let mut r = Reader {
            file,
            index,
            threads,
            dec,
            nal_len: 4,
            fed: 0,
            next: 0,
            from: 0,
            starts: VecDeque::new(),
            last: i32::MIN,
            out: VecDeque::new(),
            ended: false,
            error: None,
            jumps: 0,
        };
        r.jump(0)?;
        Ok(r)
    }

    fn jump(&mut self, key: usize) -> Result<(), String> {
        let (config, nal_len) = setup(&self.index).ok_or("le fichier est abîmé")?;
        self.dec = Dec::new(&self.index, self.threads);
        self.out.clear();
        self.starts.clear();
        self.dec.feed(&config, 4, &mut self.out, &mut self.error);
        (self.fed, self.from, self.nal_len, self.last, self.ended) = (key, key, nal_len, i32::MIN, false);
        self.next = self.index.rank[key] as usize;
        self.jumps += 1;
        Ok(())
    }

    /// Images à décoder avant d'obtenir celle de rang `n` sans sauter. Rien si elle est déjà passée.
    pub fn ahead(&self, n: usize) -> Option<usize> {
        (n >= self.next).then(|| (self.index.order[n] as usize).saturating_sub(self.fed))
    }

    /// Avance jusqu'à l'image de rang `n`, ou s'y rend depuis l'image complète la plus proche.
    /// `slack` : images qu'on accepte de décoder en trop plutôt que de sauter.
    pub fn seek(&mut self, n: usize, slack: usize) -> Result<(), String> {
        let key = self.index.key(n);
        if n < self.next || key > self.fed + slack {
            self.jump(key)?;
        }
        Ok(())
    }

    /// Image suivante et son rang d'affichage. Rien à la fin du fichier.
    pub fn next(&mut self) -> Result<Option<(usize, Planes)>, String> {
        loop {
            while let Some((order, p)) = self.out.pop_front() {
                if order <= self.last
                    && let Some(s) = self.starts.pop_front()
                {
                    // Nouvelle suite : si des images abîmées manquaient dans la précédente, on se recale.
                    self.next = self.next.max(self.index.rank[s] as usize);
                }
                self.last = order;
                let n = self.next;
                self.next += 1;
                if n < self.index.len() && p.sound() {
                    return Ok(Some((n, p)));
                }
            }
            if self.ended {
                return Ok(None);
            }
            let Some(s) = self.index.track.samples.get(self.fed).copied() else {
                self.dec.flush(&mut self.out);
                self.ended = true;
                continue;
            };
            let i = self.fed;
            self.fed += 1;
            // Images affichées avant celle d'où l'on part : elles dépendent d'images qu'on n'a pas.
            if i > self.from && self.index.rank[i] < self.index.rank[self.from] {
                continue;
            }
            let t = &self.index.track;
            let mut b = t.prefix.clone();
            self.file.seek(SeekFrom::Start(s.at)).map_err(|e| e.to_string())?;
            let got = self.file.by_ref().take(s.size as u64).read_to_end(&mut b).map_err(|e| e.to_string())?;
            if got < s.size as usize {
                return Err("le fichier a changé ou n'est plus accessible".into());
            }
            if self.dec.feed(&b, self.nal_len, &mut self.out, &mut self.error) && i != self.from {
                self.starts.push_back(i);
            }
        }
    }

    /// Première erreur rencontrée par le décodeur.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
