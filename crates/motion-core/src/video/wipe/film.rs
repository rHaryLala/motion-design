//! Les images d'un passage, en petit et compressées, gardées en mémoire : on y revient autant de fois qu'il faut
//! sans relire la vidéo.

use super::super::decode::{Planes, Reader};
use super::super::index::{Index, Tint};
use super::super::light::squeeze;
use super::super::spot::Gray;
use super::super::{SLACK, lock, threads};
use std::ops::Range;
use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock};

/// Plus grand côté d'une petite image. L'ombre d'un drone n'y fait déjà plus qu'une vingtaine de points : on ne le
/// réduit que si un passage prendrait vraiment trop de mémoire, et l'on commence par comprimer davantage.
const SIDE: usize = 960;
const SMALL: usize = 640;
const LONG: usize = 1500;
const HUGE: usize = 5600;
/// Cases d'une image en tout petit.
const TINY: (usize, usize) = (24, 14);

pub struct Film {
    /// Rang, dans la vidéo, de la première image.
    pub first: usize,
    pub w: usize,
    pub h: usize,
    /// Points de l'original, redressé, pour un point d'ici.
    pub unit: f32,
    shots: Vec<Arc<[u8]>>,
    /// Chacune en tout petit, dès qu'on l'a ouverte une fois.
    tiny: Vec<OnceLock<Vec<f32>>>,
}

/// Une petite image en couleur : rouge, vert, bleu, de gauche à droite puis de haut en bas.
pub struct Still {
    pub w: usize,
    pub h: usize,
    pub v: Vec<u8>,
}

impl Still {
    /// Couleur entre quatre points. Hors de l'image, celle du bord.
    pub fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = (x.clamp(0.0, self.w as f32 - 1.001), y.clamp(0.0, self.h as f32 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f32, y - j as f32);
        let p = |i: usize, j: usize, c: usize| self.v[(j * self.w + i) * 3 + c] as f32;
        std::array::from_fn(|c| {
            let (a, b) = (p(i, j, c) + (p(i + 1, j, c) - p(i, j, c)) * u, p(i, j + 1, c) + (p(i + 1, j + 1, c) - p(i, j + 1, c)) * u);
            a + (b - a) * v
        })
    }

    pub fn gray(&self) -> Gray {
        let v = self.v.chunks_exact(3).map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29 + 128) >> 8) as u8);
        Gray::new(self.w, self.h, v.collect())
    }
}

impl Film {
    /// Lit les images `ranks` de la vidéo. `step` est appelé à chaque image, et répond faux pour abandonner.
    pub fn shoot(path: &Path, index: &Arc<Index>, tint: Tint, ranks: Range<usize>, mut step: impl FnMut() -> bool) -> Result<Film, String> {
        let n = ranks.len();
        let (side, quality) = if n <= LONG { (SIDE, 92) } else if n <= HUGE { (SIDE, 82) } else { (SMALL, 92) };
        let done: Mutex<Vec<Option<Arc<[u8]>>>> = Mutex::new(vec![None; n]);
        let mut size = None;
        let mut reader = Reader::new(path, index.clone(), threads())?;
        reader.seek(ranks.start, SLACK)?;
        std::thread::scope(|sc| -> Result<(), String> {
            let lanes: Vec<_> = (0..threads())
                .map(|_| {
                    let (tx, jobs) = sync_channel::<(usize, Planes)>(1);
                    let done = &done;
                    sc.spawn(move || {
                        for (i, p) in jobs {
                            if let Some(b) = squeeze(&p, tint, index.track.turn, side, quality) {
                                lock(done)[i] = Some(b.into());
                            }
                        }
                    });
                    tx
                })
                .collect();
            let mut lane = 0;
            while let Some((r, p)) = reader.next()? {
                if r >= ranks.end {
                    break;
                }
                if r < ranks.start {
                    continue;
                }
                if !step() {
                    return Err("abandon".into());
                }
                size.get_or_insert((p.w, p.h));
                if lanes[lane].send((r - ranks.start, p)).is_err() {
                    break;
                }
                lane = (lane + 1) % lanes.len();
            }
            Ok(())
        })?;
        let (pw, ph) = size.ok_or("aucune image ne se laisse décoder")?;
        let shrink = (0..8).find(|s| pw.max(ph) >> s <= side).unwrap_or(0);
        let mut shots = done.into_inner().unwrap_or_else(|e| e.into_inner());
        // Une image illisible prend l'aspect de sa voisine.
        let first = shots.iter().flatten().next().cloned().ok_or("aucune image ne se laisse décoder")?;
        shots.iter_mut().fold(first, |last, s| s.get_or_insert(last).clone());
        let shots: Vec<Arc<[u8]>> = shots.into_iter().flatten().collect();
        let tiny = shots.iter().map(|_| OnceLock::new()).collect();
        let mut film = Film { first: ranks.start, w: 0, h: 0, unit: (1 << shrink) as f32, shots, tiny };
        let one = film.still(0).ok_or("aucune image ne se laisse relire")?;
        (film.w, film.h) = (one.w, one.h);
        Ok(film)
    }

    /// Place prise en mémoire, en octets.
    pub fn weight(&self) -> usize {
        self.shots.iter().map(|s| s.len()).sum()
    }

    pub fn len(&self) -> usize {
        self.shots.len()
    }

    pub fn still(&self, i: usize) -> Option<Still> {
        let img = image::load_from_memory_with_format(&self.shots[i], image::ImageFormat::Jpeg).ok()?.into_rgb8();
        Some(Still { w: img.width() as usize, h: img.height() as usize, v: img.into_raw() })
    }

    pub fn gray(&self, i: usize) -> Result<Gray, String> {
        let g = self.still(i).map(|s| s.gray()).ok_or("une image est illisible")?;
        self.tiny[i].get_or_init(|| {
            let (w, h) = (g.size().0 / TINY.0 as f32, g.size().1 / TINY.1 as f32);
            let (l, k) = g.level(w);
            (0..TINY.0 * TINY.1).map(|n| l.at(((n % TINY.0) as f32 + 0.5) * w / k, ((n / TINY.0) as f32 + 0.5) * h / k)).collect()
        });
        Ok(g)
    }

    /// L'image en tout petit, pour reconnaître un changement de plan ou un fondu.
    pub fn tiny(&self, i: usize) -> &[f32] {
        if self.tiny[i].get().is_none() {
            let _ = self.gray(i);
        }
        self.tiny[i].get().map_or(&[], |v| v)
    }

    /// Lumière autour d'un point de l'image, à une case près.
    pub fn light(&self, i: usize, x: f32, y: f32) -> f32 {
        let cell = |v: f32, all: usize, n: usize| ((v / all as f32 * n as f32).max(0.0) as usize).min(n - 1);
        self.tiny(i).get(cell(y, self.h, TINY.1) * TINY.0 + cell(x, self.w, TINY.0)).copied().unwrap_or(0.0)
    }
}
