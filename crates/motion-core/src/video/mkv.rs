//! Conteneur Matroska (MKV, WebM). Les éléments utiles ont tous un numéro unique :
//! on parcourt le fichier à plat, en entrant dans ceux qui en contiennent d'autres.

use super::index::{Bytes, Codec, Sample, Tint, Track, refused};
use std::fs::File;
use std::io::{BufReader, Read, Seek};

const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CLUSTER: u32 = 0x1F43_B675;
const TIMESTAMP: u32 = 0xE7;
const GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const SIMPLE: u32 = 0xA3;
const REFERENCE: u32 = 0xFB;

/// Entier de longueur variable. `mark` : garde le bit qui donne la longueur (numéros d'éléments).
fn vint(first: u8, mark: bool) -> Option<(usize, u64)> {
    let n = first.leading_zeros() as usize + 1;
    (n <= 8).then(|| (n, if mark { first as u64 } else { first as u64 & ((1u64 << (8 - n)) - 1) }))
}

fn number(r: &mut Bytes, mark: bool) -> Option<u64> {
    let (n, v) = vint(r.u8()?, mark)?;
    let v = (1..n).try_fold(v, |v, _| Some(v << 8 | r.u8()? as u64))?;
    // Que des 1 : longueur inconnue, comme dans un enregistrement en direct.
    Some(if !mark && v == (1u64 << (7 * n)) - 1 { u64::MAX } else { v })
}

/// Numéro et longueur de l'élément suivant.
fn header(r: &mut impl Read) -> Option<(u32, u64)> {
    let mut one = |mark: bool| {
        let mut b = [0u8; 8];
        r.read_exact(&mut b[..1]).ok()?;
        let n = vint(b[0], mark)?.0;
        r.read_exact(&mut b[1..n]).ok()?;
        number(&mut Bytes(&b[..n]), mark)
    };
    Some((one(true)? as u32, one(false)?))
}

/// Éléments d'un tableau déjà lu.
fn items<'a>(b: &'a [u8]) -> impl Iterator<Item = (u32, &'a [u8])> {
    let mut r = Bytes(b);
    std::iter::from_fn(move || {
        let (id, n) = (number(&mut r, true)? as u32, number(&mut r, false)?);
        let n = (n as usize).min(r.0.len());
        Some((id, r.take(n)?))
    })
}

fn child<'a>(b: &'a [u8], id: u32) -> Option<&'a [u8]> {
    items(b).find(|(i, _)| *i == id).map(|(_, b)| b)
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |v, b| v << 8 | *b as u64)
}

fn float(b: &[u8]) -> f64 {
    match b.len() {
        4 => f32::from_be_bytes(b.try_into().unwrap()) as f64,
        8 => f64::from_be_bytes(b.try_into().unwrap()),
        _ => 0.0,
    }
}

/// Piste vidéo choisie, et son numéro dans le fichier.
struct Found {
    id: u64,
    track: Track,
}

pub fn read(f: &mut File, len: u64) -> Result<Track, String> {
    // Petite réserve : entre deux images, on saute les données sans les lire.
    let mut r = BufReader::with_capacity(4096, f);
    let (mut at, mut tick, mut cluster) = (0u64, 1e-3, 0i64);
    let mut found: Option<Found> = None;
    // Dans un groupe, l'indication « dépend d'une autre image » vient avant ou après l'image.
    let (mut refers, mut mine) = (false, None::<usize>);
    while at < len {
        let here = r.stream_position().map_err(|e| e.to_string())?;
        r.seek_relative(at as i64 - here as i64).map_err(|e| e.to_string())?;
        let Some((id, size)) = header(&mut r) else { break };
        let body = r.stream_position().map_err(|e| e.to_string())?;
        let small = |r: &mut BufReader<&mut File>, max: u64| -> Option<Vec<u8>> {
            let mut b = Vec::new();
            (size <= max).then_some(())?;
            r.by_ref().take(size).read_to_end(&mut b).ok()?;
            Some(b)
        };
        at = if [SEGMENT, CLUSTER, GROUP].contains(&id) { body } else { body.saturating_add(size) };
        match id {
            INFO => {
                if let Some(v) = small(&mut r, 1 << 20).and_then(|b| child(&b, 0x2A_D7B1).map(uint)) {
                    tick = v as f64 * 1e-9;
                }
            }
            TRACKS => found = Some(tracks(&small(&mut r, 64 << 20).ok_or("le fichier est abîmé")?)?),
            GROUP => (refers, mine) = (false, None),
            TIMESTAMP => cluster = uint(&small(&mut r, 8).unwrap_or_default()) as i64,
            REFERENCE => {
                refers = true;
                if let (Some(i), Some(f)) = (mine, &mut found) {
                    f.track.samples[i].key = false;
                }
            }
            SIMPLE | BLOCK => {
                let Some(Found { id: ours, track }) = &mut found else { continue };
                let mut h = [0u8; 12];
                let n = size.min(12) as usize;
                if r.read_exact(&mut h[..n]).is_err() {
                    break;
                }
                let mut b = Bytes(&h[..n]);
                let (Some(whose), Some(time), Some(flags)) = (number(&mut b, false), b.u16(), b.u8()) else { continue };
                if whose != *ours {
                    continue;
                }
                let head = (n - b.0.len()) as u64;
                let key = if id == SIMPLE { flags & 0x80 != 0 } else { !refers };
                let pts = (cluster + time as i16 as i64) as f64 * tick;
                mine = Some(track.samples.len());
                track.samples.push(Sample { at: body + head, size: (size - head).min(u32::MAX as u64) as u32, pts, key });
            }
            _ => {}
        }
    }
    found.map(|f| f.track).ok_or_else(|| "il ne contient pas de vidéo".into())
}

fn tracks(b: &[u8]) -> Result<Found, String> {
    let all = || items(b).filter(|(id, _)| *id == 0xAE).map(|(_, b)| b);
    let kind = |b| child(b, 0x83).map_or(0, uint);
    let mut why = "il ne contient pas de vidéo".to_string();
    for t in all().filter(|b| kind(b) == 1) {
        let name = String::from_utf8_lossy(child(t, 0x86).unwrap_or_default()).trim_end_matches('\0').to_string();
        let codec = match name.as_str() {
            "V_MPEG4/ISO/AVC" => Codec::H264,
            "V_MPEGH/ISO/HEVC" => Codec::H265,
            n => {
                why = refused(match n {
                    "V_VP9" => "VP9",
                    "V_VP8" => "VP8",
                    "V_AV1" => "AV1",
                    "V_PRORES" => "ProRes",
                    "V_MJPEG" => "Motion JPEG",
                    n if n.starts_with("V_MPEG") => "MPEG",
                    _ => "un format rare",
                });
                continue;
            }
        };
        let mut prefix = Vec::new();
        if let Some(e) = child(t, 0x6D80).and_then(|b| child(b, 0x6240)) {
            let c = child(e, 0x5034).unwrap_or_default();
            // Seul procédé courant pour une vidéo : le même début d'image, rangé une fois pour toutes.
            if child(e, 0x5033).map_or(0, uint) != 0 || child(c, 0x4254).map_or(0, uint) != 3 {
                return Err("ses images sont protégées ou compressées d'une façon inconnue".into());
            }
            prefix = child(c, 0x4255).unwrap_or_default().to_vec();
        }
        let video = child(t, 0xE0).unwrap_or_default();
        let get = |id| child(video, id).map(uint).filter(|v| *v > 0).map(|v| v as f64);
        let pixel = match (get(0xB0), get(0xBA), get(0x54B0), get(0x54BA)) {
            (Some(w), Some(h), Some(dw), Some(dh)) => dw * h / (dh * w),
            _ => 1.0,
        };
        let roll = child(video, 0x7670).and_then(|p| child(p, 0x7675)).map_or(0.0, float);
        let tint = child(video, 0x55B0).map(|c| {
            let code = |id| child(c, id).map(|b| uint(b) as u8);
            let known = |id| code(id).unwrap_or(2);
            Tint { matrix: known(0x55B1), transfer: known(0x55BA), primaries: known(0x55BB), full: code(0x55B9) == Some(2) }
        });
        return Ok(Found {
            id: child(t, 0xD7).map_or(1, uint),
            track: Track {
                codec,
                config: child(t, 0x63A2).ok_or("le fichier est abîmé")?.to_vec(),
                prefix,
                samples: Vec::new(),
                pixel,
                // L'angle est compté dans le sens inverse des aiguilles d'une montre.
                turn: (-roll / 90.0).round().rem_euclid(4.0) as u8,
                tint,
                len: None,
                sound: all().any(|b| kind(b) == 2),
                hidden: Vec::new(),
                sound_shift: 0.0,
            },
        });
    }
    Err(why)
}
