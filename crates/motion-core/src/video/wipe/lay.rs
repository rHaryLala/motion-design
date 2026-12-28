//! Ce qu'on a trouvé pour un passage, et comment le poser sur une image : la lumière rendue là où passait une ombre,
//! les morceaux rapportés là où était un objet.

use crate::Within;
use super::super::index::Bytes;
use super::fill::Patch;
use super::shade::{FLOOR, Shade};
use super::store::Store;
use super::zone::{Place, Track};
use crate::cut::Mask;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::io::{Read, Write};
use std::path::Path;
use tiny_skia::Pixmap;

/// Taches qu'un même effet peut effacer.
pub const MOST: usize = 200;

pub enum Cure {
    /// À protéger.
    Keep,
    /// Une ombre : de combien elle assombrit, vers telles et telles images.
    /// Et ce qu'il y a d'elle sur chaque image.
    Light(Vec<(usize, Shade)>, Vec<f32>),
    /// Un objet : ses morceaux sont dans le fichier.
    Fill,
}

/// Une tache d'un bout à l'autre du passage.
pub struct Spot {
    pub cure: Cure,
    /// Ce qu'elle couvre, dans ses propres repères.
    pub cover: Shade,
    pub places: Vec<Option<Place>>,
}

pub struct Done {
    /// Rang de la première image du passage.
    pub first: usize,
    pub len: usize,
    /// Taille des petites images, et points de l'original pour un des leurs.
    pub w: usize,
    pub h: usize,
    pub unit: f32,
    pub spots: Vec<Spot>,
    pub store: Store,
}

/// Le numéro d'un morceau dans le fichier.
fn name(spot: usize, i: usize) -> u32 {
    (spot as u32) << 24 | i as u32
}

impl Spot {
    pub fn new(t: &Track, cure: Cure, places: Vec<Option<Place>>) -> Spot {
        Spot { cure, cover: Shade::cover(t), places }
    }

    /// Assombrissement à cet endroit de l'ombre, sur l'image `i` : entre deux passages étudiés, entre les deux.
    fn look(maps: &[(usize, Shade)], i: usize, u: f32, v: f32) -> [f32; 3] {
        let n = maps.partition_point(|m| m.0 <= i);
        match (n.checked_sub(1).map(|n| &maps[n]), maps.get(n)) {
            (Some(a), Some(b)) => {
                let k = (i - a.0) as f32 / (b.0 - a.0) as f32;
                let (p, q) = (a.1.look(u, v), b.1.look(u, v));
                std::array::from_fn(|c| p[c] + (q[c] - p[c]) * k)
            }
            (Some(m), None) | (None, Some(m)) => m.1.look(u, v),
            _ => [0.0; 3],
        }
    }

    /// Rectangle, en points des petites images, où elle change quelque chose.
    fn area(&self, p: &Place) -> [f32; 4] {
        self.cover.corners().map(|(u, v)| p.outside(u, v)).iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
    }
}

impl Done {
    /// `path` : où garder les morceaux.
    pub fn new(path: Option<&Path>, first: usize, len: usize, (w, h, unit): (usize, usize, f32), spots: Vec<Spot>) -> Done {
        let store = Store::new(path, &fold(first, len, (w, h, unit), &spots));
        Done { first, len, w, h, unit, spots, store }
    }

    pub fn open(path: &Path) -> Option<Done> {
        let (store, head) = Store::open(path)?;
        unfold(&head, store)
    }

    pub fn holds(&self, n: usize) -> bool {
        n >= self.first && n < self.first + self.len
    }

    fn fills(&self) -> impl Iterator<Item = usize> + '_ {
        self.spots.iter().enumerate().filter(|(_, s)| matches!(s.cure, Cure::Fill)).map(|(k, _)| k)
    }

    /// Garde un morceau, ou le fait qu'il n'y a rien à poser sur cette image.
    pub fn put(&self, spot: usize, i: usize, p: Option<&Patch>) {
        self.store.put(name(spot, i), p.and_then(press).unwrap_or_default());
    }

    /// Vrai si l'image de rang `n` n'attend plus rien.
    pub fn ready(&self, n: usize) -> bool {
        self.holds(n) && self.fills().all(|k| self.store.has(name(k, n - self.first)))
    }

    /// Efface ce qu'il faut sur l'image de rang `n`, à n'importe quelle taille.
    pub fn lay(&self, pm: &mut Pixmap, n: usize) {
        if !self.holds(n) {
            return;
        }
        let i = n - self.first;
        // Points de l'original pour un point de cette image : toujours réduite de moitié en moitié.
        let k = (self.w as f32 * self.unit / pm.width() as f32).log2().round().exp2();
        self.light(pm, i, k / self.unit);
        for s in self.fills() {
            if let Some(p) = self.store.get(name(s, i)).and_then(|b| spring(&b)) {
                stick(pm, &p, k);
            }
        }
    }

    /// Rend la lumière. `k` : points des petites images pour un point de celle-ci.
    fn light(&self, pm: &mut Pixmap, i: usize, k: f32) {
        let on = |s: &&Spot| matches!(s.cure, Cure::Light(..));
        let all: Vec<(&[(usize, Shade)], f32, Place)> = self.spots.iter().filter(on).filter_map(|s| match (&s.cure, s.places[i]) {
            (Cure::Light(m, force), Some(p)) if force[i] > 0.0 => Some((m.as_slice(), force[i], p)),
            _ => None,
        }).collect();
        if all.is_empty() {
            return;
        }
        let safe: Vec<(&Shade, Place)> = self.spots.iter().filter(|s| matches!(s.cure, Cure::Keep)).filter_map(|s| Some((&s.cover, s.places[i]?))).collect();
        let areas = self.spots.iter().filter(on).filter_map(|s| Some(s.area(&s.places[i]?)));
        let b = areas.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let cell = |v: f32, most: usize| (v / k).within(0.0, most as f32) as usize;
        let (x0, y0, x1, y1) = (cell(b[0], w), cell(b[1], h), cell(b[2] + k, w), cell(b[3] + k, h));
        for y in y0..y1 {
            let row = &mut pm.data_mut()[y * w * 4..][x0 * 4..x1 * 4];
            for (x, c) in (x0..).zip(row.chunks_exact_mut(4)) {
                let (px, py) = ((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
                // Peinte deux fois, une ombre ne s'efface qu'une.
                let mut l = [0.0f32; 3];
                for (maps, force, p) in &all {
                    let (u, v) = p.inside(px, py);
                    let d = Spot::look(maps, i, u, v).map(|v| v * force);
                    (0..3).for_each(|c| if d[c].abs() > l[c].abs() { l[c] = d[c] });
                }
                if l == [0.0; 3] {
                    continue;
                }
                let hide = safe.iter().map(|(s, p)| { let (u, v) = p.inside(px, py); s.look(u, v)[0] }).fold(0.0, f32::max);
                for n in 0..3 {
                    let v = (c[n] as f32 + FLOOR) * (-l[n] * (1.0 - hide)).exp() - FLOOR;
                    c[n] = ((v + 0.5) as u8).min(c[3]);
                }
            }
        }
    }

    /// Ce que couvrent les taches sur l'image de rang `n` : effacé, puis protégé, de 0 à 255.
    pub fn veil(&self, n: usize) -> Option<[Mask; 2]> {
        let i = self.holds(n).then(|| n - self.first)?;
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let mut out = [(); 2].map(|_| Mask { w, h, data: vec![0; w * h] });
        for s in &self.spots {
            let Some(p) = &s.places[i] else { continue };
            let b = s.area(p);
            let cell = |v: f32, most: usize| (v / 2.0).within(0.0, most as f32) as usize;
            let m = &mut out[matches!(s.cure, Cure::Keep) as usize];
            for y in cell(b[1], h)..cell(b[3] + 2.0, h) {
                for x in cell(b[0], w)..cell(b[2] + 2.0, w) {
                    let (u, v) = p.inside(x as f32 * 2.0 + 1.0, y as f32 * 2.0 + 1.0);
                    let d = &mut m.data[y * w + x];
                    *d = (*d).max((s.cover.look(u, v)[0] * 255.0) as u8);
                }
            }
        }
        Some(out)
    }
}

/// Pose un morceau sur une image. `k` : points de l'original pour un des siens.
fn stick(pm: &mut Pixmap, p: &Patch, k: f32) {
    // Une image bien plus petite que le morceau : on le réduit d'abord, sinon il scintillerait.
    let by = (k / p.unit).round().max(1.0) as usize;
    let small;
    let (rgb, pw, ph, unit) = if by > 1 {
        small = shrink(p, by);
        (&small.0, small.1, small.2, p.unit * by as f32)
    } else {
        (&p.rgb, p.w, p.h, p.unit)
    };
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (bw, bh) = (p.w as f32 * p.unit, p.h as f32 * p.unit);
    let from = |v: i32| (v as f32 / k).floor() as i32;
    let (x0, y0) = (from(p.x).max(0), from(p.y).max(0));
    let (x1, y1) = ((((p.x as f32 + bw) / k).ceil() as i32).min(w), (((p.y as f32 + bh) / k).ceil() as i32).min(h));
    let near = |v: f32, n: usize| {
        let v = v.within(0.0, n as f32 - 1.0);
        (v as usize, (v as usize + 1).min(n - 1), v.fract())
    };
    for y in y0..y1 {
        let oy = (y as f32 + 0.5) * k - p.y as f32;
        let (ja, jb, jv) = near(oy / bh * p.alpha.h as f32 - 0.5, p.alpha.h);
        let (ra, rb, rv) = near(oy / unit - 0.5, ph);
        for x in x0..x1 {
            let ox = (x as f32 + 0.5) * k - p.x as f32;
            if ox < 0.0 || oy < 0.0 || ox > bw || oy > bh {
                continue;
            }
            let (ia, ib, iv) = near(ox / bw * p.alpha.w as f32 - 0.5, p.alpha.w);
            let q = |i: usize, j: usize| p.alpha.data[j * p.alpha.w + i] as f32;
            let a = ((q(ia, ja) * (1.0 - iv) + q(ib, ja) * iv) * (1.0 - jv) + (q(ia, jb) * (1.0 - iv) + q(ib, jb) * iv) * jv) / 255.0;
            if a < 0.002 {
                continue;
            }
            let (ca, cb, cv) = near(ox / unit - 0.5, pw);
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                let q = |i: usize, j: usize| rgb[(j * pw + i) * 3 + c] as f32;
                let v = (q(ca, ra) * (1.0 - cv) + q(cb, ra) * cv) * (1.0 - rv) + (q(ca, rb) * (1.0 - cv) + q(cb, rb) * cv) * rv;
                let d = &mut pm.data_mut()[o + c];
                *d = (*d as f32 * (1.0 - a) + v * a + 0.5) as u8;
            }
        }
    }
}

fn shrink(p: &Patch, by: usize) -> (Vec<u8>, usize, usize) {
    let (w, h) = (p.w.div_ceil(by), p.h.div_ceil(by));
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for j in y * by..(y * by + by).min(p.h) {
                for i in x * by..(x * by + by).min(p.w) {
                    (0..3).for_each(|c| sum[c] += p.rgb[(j * p.w + i) * 3 + c] as u32);
                    n += 1;
                }
            }
            out.extend(sum.map(|s| (s / n) as u8));
        }
    }
    (out, w, h)
}

/// Un morceau, serré pour le garder.
fn press(p: &Patch) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut add = |v: u32| out.extend(v.to_be_bytes());
    [p.x as u32, p.y as u32, p.unit.to_bits(), p.w as u32, p.h as u32, p.alpha.w as u32, p.alpha.h as u32].into_iter().for_each(&mut add);
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    z.write_all(&p.alpha.data).ok()?;
    let z = z.finish().ok()?;
    add(z.len() as u32);
    out.extend(z);
    let mut e = Encoder::new(&mut out, 93);
    e.set_sampling_factor(SamplingFactor::F_1_1);
    e.encode(&p.rgb, u16::try_from(p.w).ok()?, u16::try_from(p.h).ok()?, ColorType::Rgb).ok()?;
    Some(out)
}

/// L'inverse. Rien si l'image n'a rien à recevoir.
fn spring(b: &[u8]) -> Option<Patch> {
    let mut r = Bytes(b);
    let (x, y, unit) = (r.u32()? as i32, r.u32()? as i32, f32::from_bits(r.u32()?));
    let (w, h, aw, ah, len) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    let mut data = Vec::new();
    ZlibDecoder::new(r.take(len)?).take(1 << 24).read_to_end(&mut data).ok()?;
    let img = image::load_from_memory_with_format(r.0, image::ImageFormat::Jpeg).ok()?.into_rgb8();
    let fits = (img.width() as usize, img.height() as usize) == (w, h) && data.len() == aw * ah && aw * ah > 0 && unit >= 0.1;
    fits.then(|| Patch { x, y, unit, w, h, rgb: img.into_raw(), alpha: Mask { w: aw, h: ah, data } })
}

/// Tout ce qu'il faut savoir du passage, hors morceaux.
fn fold(first: usize, len: usize, (w, h, unit): (usize, usize, f32), spots: &[Spot]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |v: u32| out.extend(v.to_be_bytes());
    [first as u32, len as u32, w as u32, h as u32, unit.to_bits(), spots.len() as u32].into_iter().for_each(&mut add);
    for s in spots {
        let (maps, forces): (&[(usize, Shade)], &[f32]) = if let Cure::Light(m, f) = &s.cure { (m, f) } else { (&[], &[]) };
        let kind = match s.cure {
            Cure::Keep => 0,
            Cure::Light(..) => 1,
            Cure::Fill => 2,
        };
        add(kind);
        s.cover.fold(&mut add);
        for p in &s.places {
            // Une taille nulle : la tache n'est pas là.
            let p = p.unwrap_or(Place { x: 0.0, y: 0.0, k: 0.0, turn: 0.0 });
            [p.x, p.y, p.k, p.turn].into_iter().for_each(|v| add(v.to_bits()));
        }
        add(maps.len() as u32);
        for (at, m) in maps {
            add(*at as u32);
            m.fold(&mut add);
        }
        forces.iter().for_each(|f| add(f.to_bits()));
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    _ = z.write_all(&out);
    z.finish().unwrap_or_default()
}

fn unfold(b: &[u8], store: Store) -> Option<Done> {
    let mut all = Vec::new();
    ZlibDecoder::new(b).take(1 << 30).read_to_end(&mut all).ok()?;
    let mut r = Bytes(&all);
    let (first, len, w, h) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    let unit = f32::from_bits(r.u32()?);
    let mut spots = Vec::new();
    for _ in 0..r.u32()? {
        let kind = r.u32()?;
        let cover = Shade::unfold(&mut r)?;
        let mut places = Vec::new();
        for _ in 0..len {
            let mut f = || r.u32().map(f32::from_bits);
            let p = Place { x: f()?, y: f()?, k: f()?, turn: f()? };
            places.push((p.k > 0.0).then_some(p));
        }
        let mut maps = Vec::new();
        for _ in 0..r.u32()? {
            maps.push((r.u32()? as usize, Shade::unfold(&mut r)?));
        }
        let forces: Option<Vec<f32>> = (0..if kind == 1 { len } else { 0 }).map(|_| r.u32().map(f32::from_bits)).collect();
        let cure = [Cure::Keep, Cure::Light(maps, forces?), Cure::Fill].into_iter().nth(kind as usize)?;
        spots.push(Spot { cure, cover, places });
    }
    (w > 0 && h > 0 && unit >= 1.0).then_some(Done { first, len, w, h, unit, spots, store })
}
