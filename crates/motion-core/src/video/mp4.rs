//! Conteneur MP4 et MOV, d'un seul tenant ou en fragments.

use super::index::{Bytes, Codec, Sample, Tint, Track, refused};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const BROKEN: &str = "le fichier est abîmé";
/// Une table d'images plus grosse que cela n'existe pas dans un fichier normal.
const MAX_TABLE: u64 = 512 << 20;

/// Boîtes contenues dans une autre.
struct Boxes<'a>(Bytes<'a>);

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let mut size = self.0.u32()? as u64;
        let name: [u8; 4] = self.0.take(4)?.try_into().ok()?;
        let mut head = 8;
        if size == 1 {
            size = self.0.u64()?;
            head = 16;
        }
        let rest = self.0.0.len();
        let n = if size == 0 { rest } else { (size.checked_sub(head)? as usize).min(rest) };
        Some((name, self.0.take(n)?))
    }
}

fn boxes(b: &[u8]) -> Boxes<'_> {
    Boxes(Bytes(b))
}

fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, name| boxes(b).find(|(n, _)| n == *name).map(|(_, b)| b))
}

/// Contenu d'une boîte à version : version, options, puis le reste.
fn full(b: &[u8]) -> Option<(u8, u32, Bytes<'_>)> {
    let mut r = Bytes(b);
    let v = r.u32()?;
    Some(((v >> 24) as u8, v & 0xFF_FFFF, r))
}

/// Échelle de temps de `mvhd` ou `mdhd`.
fn scale(b: &[u8]) -> Option<f64> {
    let (v, _, mut r) = full(b)?;
    r.take(if v == 1 { 16 } else { 8 })?;
    Some(r.u32()? as f64).filter(|s| *s > 0.0)
}

struct Raw<'a> {
    id: u32,
    kind: [u8; 4],
    scale: f64,
    stbl: &'a [u8],
    turn: u8,
    /// Attente avant la première image, instant de départ dans la piste, durée montrée : en secondes.
    edit: (f64, f64, Option<f64>),
    len: Option<f64>,
}

fn track<'a>(b: &'a [u8], movie: f64) -> Option<Raw<'a>> {
    let (v, _, mut r) = full(find(b, &[b"tkhd"])?)?;
    r.take(if v == 1 { 16 } else { 8 })?;
    let id = r.u32()?;
    r.take(if v == 1 { 12 } else { 8 } + 16)?;
    let m: Vec<i32> = (0..5).map_while(|_| r.u32().map(|v| v as i32)).collect();
    let turn = match m[..] {
        [a, b, _, c, d] if a.abs() < b.abs() || d.abs() < c.abs() => if b > 0 { 1 } else { 3 },
        [a, ..] if a < 0 => 2,
        _ => 0,
    };
    let media = find(b, &[b"mdia"])?;
    let scale = scale(find(media, &[b"mdhd"])?)?;
    let (_, _, mut r) = full(find(media, &[b"hdlr"])?)?;
    r.take(4)?;
    let kind = r.take(4)?.try_into().ok()?;
    let edit = find(b, &[b"edts", b"elst"]).and_then(|b| edits(b, movie, scale)).unwrap_or((0.0, 0.0, None));
    Some(Raw { id, kind, scale, stbl: find(media, &[b"minf", b"stbl"])?, turn, edit, len: edit.2 })
}

fn edits(b: &[u8], movie: f64, media: f64) -> Option<(f64, f64, Option<f64>)> {
    let (v, _, mut r) = full(b)?;
    let n = r.u32()?;
    let mut wait = 0.0;
    for _ in 0..n {
        let (len, from) = if v == 1 { (r.u64()?, r.u64()? as i64) } else { (r.u32()? as u64, r.u32()? as i32 as i64) };
        r.u32()?;
        let len = len as f64 / movie;
        if from < 0 {
            wait += len;
        } else {
            return Some((wait, from as f64 / media, Some(len).filter(|l| *l > 0.0)));
        }
    }
    None
}

pub fn read(f: &mut File, len: u64) -> Result<Track, String> {
    let (mut moov, mut moofs, mut at) = (None, Vec::new(), 0u64);
    while at + 8 <= len {
        let mut h = [0u8; 16];
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let got = f.read(&mut h).map_err(|e| e.to_string())?;
        if got < 8 {
            break;
        }
        let mut r = Bytes(&h[..got]);
        let (size, name) = (r.u32().unwrap() as u64, r.u32().unwrap().to_be_bytes());
        let (size, head) = match size {
            0 => (len - at, 8),
            1 => (r.u64().ok_or(BROKEN)?, 16),
            n => (n, 8),
        };
        if size < head {
            break;
        }
        if &name == b"moov" || &name == b"moof" {
            if size > MAX_TABLE {
                return Err(BROKEN.into());
            }
            let mut b = Vec::new();
            f.seek(SeekFrom::Start(at + head)).map_err(|e| e.to_string())?;
            f.by_ref().take(size - head).read_to_end(&mut b).map_err(|e| e.to_string())?;
            if &name == b"moov" { moov = Some((at + head, b)) } else { moofs.push((at, at + head, b)) }
        }
        at = at.saturating_add(size);
    }
    let (moov_at, moov) = moov.ok_or("l'enregistrement n'a pas été terminé : il lui manque sa table des images")?;
    let movie = find(&moov, &[b"mvhd"]).and_then(scale).ok_or(BROKEN)?;
    let tracks: Vec<Raw> = boxes(&moov).filter(|(n, _)| n == b"trak").filter_map(|(_, b)| track(b, movie)).collect();

    // Place dans le fichier du nom de chaque boîte qui concerne une autre piste que le son.
    let other = |id: Option<u32>| !tracks.iter().any(|t| &t.kind == b"soun" && Some(t.id) == id);
    let head = |b: &[u8], path: &[&[u8; 4]]| {
        let (v, _, mut r) = full(find(b, path)?)?;
        if path == [b"tkhd"] {
            r.take(if v == 1 { 16 } else { 8 })?;
        }
        r.u32()
    };
    let mut hidden = Vec::new();
    let mut hide = |at: u64, whole: &[u8], name: &[u8; 4], id: &[&[u8; 4]]| {
        for (_, b) in boxes(whole).filter(|(n, b)| n == name && other(head(b, id))) {
            // Une boîte de plus de 4 Go a une en-tête plus longue ; il n'y en a pas parmi celles-ci.
            hidden.push(at + (b.as_ptr() as usize - whole.as_ptr() as usize) as u64 - 4);
        }
    };
    hide(moov_at, &moov, b"trak", &[b"tkhd"]);
    if let Some(b) = find(&moov, &[b"mvex"]) {
        hide(moov_at + (b.as_ptr() as usize - moov.as_ptr() as usize) as u64, b, b"trex", &[]);
    }
    moofs.iter().for_each(|(_, at, b)| hide(*at, b, b"traf", &[b"tfhd"]));

    let mut why = "il ne contient pas de vidéo".to_string();
    let sound = tracks.iter().find(|t| &t.kind == b"soun");
    for t in tracks.iter().filter(|t| &t.kind == b"vide") {
        let Some((name, entry)) = find(t.stbl, &[b"stsd"]).and_then(|b| boxes(b.get(8..)?).next()) else { continue };
        let codec = match &name {
            b"avc1" | b"avc3" => Codec::H264,
            b"hvc1" | b"hev1" => Codec::H265,
            // Vignette rangée comme une piste vidéo.
            b"jpeg" | b"png " => continue,
            n => {
                why = refused(match n {
                    b"vp09" => "VP9",
                    b"vp08" => "VP8",
                    b"av01" => "AV1",
                    b"mp4v" => "MPEG-4",
                    b"s263" | b"h263" => "H.263",
                    b"dvh1" | b"dvhe" => "Dolby Vision",
                    b"mjpa" | b"mjpb" => "Motion JPEG",
                    b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => "ProRes",
                    _ => "un format rare",
                });
                continue;
            }
        };
        // Description fixe d'une image, avant les boîtes de réglages.
        let inner = entry.get(78..).ok_or(BROKEN)?;
        let config = find(inner, &[if codec == Codec::H264 { b"avcC" } else { b"hvcC" }]).ok_or(BROKEN)?;
        let pixel = find(inner, &[b"pasp"]).and_then(|b| {
            let mut r = Bytes(b);
            Some((r.u32()?, r.u32()?)).filter(|(h, v)| *h > 0 && *v > 0).map(|(h, v)| h as f64 / v as f64)
        });
        let mut samples = table(t).ok_or(BROKEN)?;
        samples.extend(moofs.iter().scan(None, |clock, (at, _, b)| Some(fragment(t, &moov, *at, b, clock))).flatten());
        if samples.is_empty() {
            continue;
        }
        return Ok(Track {
            codec,
            config: config.to_vec(),
            prefix: Vec::new(),
            samples,
            pixel: pixel.unwrap_or(1.0),
            turn: t.turn,
            tint: find(inner, &[b"colr"]).and_then(tint),
            len: t.len.map(|l| l + t.edit.0),
            sound: sound.is_some(),
            hidden,
            sound_shift: sound.map_or(0.0, |s| s.edit.0 - s.edit.1),
        });
    }
    Err(why)
}

fn tint(b: &[u8]) -> Option<Tint> {
    let mut r = Bytes(b);
    let kind = r.take(4)?;
    if kind != b"nclx" && kind != b"nclc" {
        return None;
    }
    let mut code = || r.u16().map(|v| v as u8);
    let (primaries, transfer, matrix) = (code()?, code()?, code()?);
    Some(Tint { primaries, transfer, matrix, full: r.u8().is_some_and(|v| v & 0x80 != 0) })
}

/// Images décrites par les tables de `stbl`.
fn table(t: &Raw) -> Option<Vec<Sample>> {
    let list = |name| find(t.stbl, &[name]).and_then(full);
    let (_, _, mut r) = list(b"stsz")?;
    let (same, n) = (r.u32()?, r.u32()? as usize);
    let sizes: Vec<u32> = if same > 0 { vec![same; n.min(1 << 24)] } else { (0..n).map_while(|_| r.u32()).collect() };
    if sizes.is_empty() {
        return Some(Vec::new());
    }
    let chunks: Vec<u64> = match (list(b"stco"), list(b"co64")) {
        (Some((_, _, mut r)), _) => (0..r.u32()?).map_while(|_| r.u32().map(u64::from)).collect(),
        (_, Some((_, _, mut r))) => (0..r.u32()?).map_while(|_| r.u64()).collect(),
        _ => return None,
    };
    let (_, _, mut r) = list(b"stsc")?;
    let groups: Vec<(u32, u32)> = (0..r.u32()?).map_while(|_| Some((r.u32()?, r.u32()?, r.u32()?))).map(|g| (g.0, g.1)).collect();
    let mut spots = Vec::with_capacity(sizes.len());
    let mut g = 0;
    for (c, at) in chunks.iter().enumerate() {
        while groups.get(g + 1).is_some_and(|n| n.0 as usize <= c + 1) {
            g += 1;
        }
        let mut at = *at;
        for _ in 0..groups.get(g)?.1 {
            let Some(size) = sizes.get(spots.len()) else { break };
            spots.push((at, *size));
            at += *size as u64;
        }
    }
    let mut out = Vec::with_capacity(spots.len());
    let (_, _, mut stts) = list(b"stts")?;
    let mut ctts = list(b"ctts").map(|c| c.2);
    let (mut runs, mut shifts) = (stts.u32()?, ctts.as_mut().and_then(|c| c.u32()).unwrap_or(0));
    let (mut run, mut shift) = ((0u32, 0u32), (0u32, 0i32));
    let mut clock = 0u64;
    for (at, size) in spots {
        while run.0 == 0 && runs > 0 {
            run = (stts.u32()?, stts.u32()?);
            runs -= 1;
        }
        while shift.0 == 0 && shifts > 0 {
            let c = ctts.as_mut()?;
            shift = (c.u32()?, c.u32()? as i32);
            shifts -= 1;
        }
        let late = if shift.0 > 0 { shift.1 as i64 } else { 0 };
        out.push(Sample { at, size, pts: moment(t, clock as i64 + late), key: true });
        clock += run.1 as u64;
        (run.0, shift.0) = (run.0.saturating_sub(1), shift.0.saturating_sub(1));
    }
    if let Some((_, _, mut r)) = list(b"stss") {
        out.iter_mut().for_each(|s| s.key = false);
        for _ in 0..r.u32()? {
            let Some(i) = r.u32() else { break };
            if let Some(s) = out.get_mut((i as usize).wrapping_sub(1)) {
                s.key = true;
            }
        }
    }
    Some(out)
}

/// Passe du temps de la piste à celui du film, en secondes.
fn moment(t: &Raw, v: i64) -> f64 {
    v as f64 / t.scale - t.edit.1 + t.edit.0
}

/// Images d'un fragment. `clock` : suite de l'horloge si le fragment ne donne pas la sienne.
fn fragment(t: &Raw, moov: &[u8], at: u64, moof: &[u8], clock: &mut Option<u64>) -> Vec<Sample> {
    let mut out = Vec::new();
    for (_, traf) in boxes(moof).filter(|(n, _)| n == b"traf") {
        _ = run(t, moov, at, traf, clock, &mut out);
    }
    out
}

fn run(t: &Raw, moov: &[u8], at: u64, traf: &[u8], clock: &mut Option<u64>, out: &mut Vec<Sample>) -> Option<()> {
    let (_, flags, mut r) = full(find(traf, &[b"tfhd"])?)?;
    if r.u32()? != t.id {
        return None;
    }
    let extends = boxes(find(moov, &[b"mvex"])?).filter(|(n, _)| n == b"trex").find_map(|(_, b)| {
        let mut r = full(b)?.2;
        (r.u32()? == t.id).then_some(())?;
        r.u32()?;
        Some((r.u32()?, r.u32()?, r.u32()?))
    });
    let (mut dur, mut size, mut kind) = extends.unwrap_or_default();
    let base = if flags & 1 != 0 { r.u64()? } else { at };
    if flags & 2 != 0 {
        r.u32()?;
    }
    for (bit, v) in [(8, &mut dur), (16, &mut size), (32, &mut kind)] {
        if flags & bit != 0 {
            *v = r.u32()?;
        }
    }
    let mut now = find(traf, &[b"tfdt"])
        .and_then(|b| {
            let (v, _, mut r) = full(b)?;
            if v == 1 { r.u64() } else { r.u32().map(u64::from) }
        })
        .or(*clock)
        .unwrap_or(0);
    let mut pos = base;
    for (_, b) in boxes(traf).filter(|(n, _)| n == b"trun") {
        let (_, flags, mut r) = full(b)?;
        let n = r.u32()?;
        if flags & 1 != 0 {
            pos = base.checked_add_signed(r.u32()? as i32 as i64)?;
        }
        let first = if flags & 4 != 0 { Some(r.u32()?) } else { None };
        for i in 0..n {
            let mut or = |bit: u32, v: u32| if flags & bit != 0 { r.u32() } else { Some(v) };
            let (dur, size) = (or(0x100, dur)?, or(0x200, size)?);
            let kind = or(0x400, first.filter(|_| i == 0).unwrap_or(kind))?;
            let late = or(0x800, 0)? as i32;
            let pts = moment(t, now as i64 + late as i64);
            out.push(Sample { at: pos, size, pts, key: kind & 0x1_0000 == 0 });
            pos += size as u64;
            now += dur as u64;
        }
    }
    *clock = Some(now);
    Some(())
}
