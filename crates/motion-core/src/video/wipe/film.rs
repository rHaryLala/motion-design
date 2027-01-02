//! Les images d'un passage, en petit et compressées : on y revient autant de fois qu'il faut sans relire la vidéo.
//! Celles d'un long passage attendent sur le disque, pour que sa longueur ne compte pas.

use crate::Within;
use super::super::decode::{Planes, Reader};
use super::super::index::{Index, Tint};
use super::super::light::squeeze;
use super::super::spot::Gray;
use super::super::{SLACK, threads};
use super::store::Store;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, OnceLock};

/// Au-delà, les images vont sur le disque.
const LONG: usize = 1500;

/// Plus grand côté d'une petite image, et sa qualité. L'ombre d'un drone n'y fait déjà plus qu'une vingtaine de
/// points : on ne le réduit que si un passage prendrait vraiment trop de place, et l'on commence par comprimer
/// davantage. `aside` : sur le disque, où il y en a plus.
fn grain(n: usize, aside: bool) -> (usize, u8) {
    let (fine, plain) = if aside { (20_000, 45_000) } else { (LONG, 5600) };
    if n <= fine { (960, 92) } else if n <= plain { (960, 82) } else { (640, if aside { 82 } else { 92 }) }
}

/// Cases d'une image en tout petit.
const TINY: (usize, usize) = (24, 14);

pub struct Film {
    /// Rang, dans la vidéo, de la première image.
    pub first: usize,
    pub w: usize,
    pub h: usize,
    /// Points de l'original, redressé, pour un point d'ici.
    pub unit: f32,
    shots: Store,
    /// Celle à montrer pour chaque rang : une image illisible prend l'aspect de sa voisine.
    seen: Vec<u32>,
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
        let (x, y) = (x.within(0.0, self.w as f32 - 1.001), y.within(0.0, self.h as f32 - 1.001));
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
    /// Lit les images `ranks` de la vidéo. Celles d'un long passage vont dans `dir`. `step` est appelé à chaque image,
    /// et répond faux pour abandonner.
    pub fn shoot(path: &Path, index: &Arc<Index>, tint: Tint, ranks: Range<usize>, dir: Option<&Path>, step: impl FnMut() -> bool) -> Result<Film, String> {
        let aside = dir.filter(|_| ranks.len() > LONG).and_then(Store::aside);
        Film::fill(path, index, tint, ranks, aside, step)
    }

    fn fill(path: &Path, index: &Arc<Index>, tint: Tint, ranks: Range<usize>, aside: Option<Store>, mut step: impl FnMut() -> bool) -> Result<Film, String> {
        let far = aside.is_some();
        let (side, quality) = grain(ranks.len(), far);
        let shots = aside.unwrap_or_else(|| Store::new(None, b""));
        let full = AtomicBool::new(false);
        let mut size = None;
        let mut reader = Reader::new(path, index.clone(), threads())?;
        reader.seek(ranks.start, SLACK)?;
        std::thread::scope(|sc| -> Result<(), String> {
            let lanes: Vec<_> = (0..threads())
                .map(|_| {
                    let (tx, jobs) = sync_channel::<(usize, Planes)>(1);
                    let (shots, full) = (&shots, &full);
                    sc.spawn(move || {
                        for (i, p) in jobs {
                            if let Some(b) = squeeze(&p, tint, index.track.turn, side, quality)
                                && !shots.put(i as u32, b)
                                && far
                            {
                                full.store(true, Relaxed);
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
                if full.load(Relaxed) {
                    return Err("il n'y a plus assez de place sur le disque pour un passage aussi long.".into());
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
        let first = (0..ranks.len() as u32).find(|n| shots.has(*n)).ok_or("aucune image ne se laisse décoder")?;
        let mut last = first;
        let seen: Vec<u32> = (0..ranks.len() as u32).map(|n| { if shots.has(n) { last = n } last }).collect();
        let tiny = seen.iter().map(|_| OnceLock::new()).collect();
        let mut film = Film { first: ranks.start, w: 0, h: 0, unit: (1 << shrink) as f32, shots, seen, tiny };
        let one = film.still(0).ok_or("aucune image ne se laisse relire")?;
        (film.w, film.h) = (one.w, one.h);
        Ok(film)
    }

    /// Place prise en mémoire, en octets.
    pub fn weight(&self) -> usize {
        self.shots.weight()
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn still(&self, i: usize) -> Option<Still> {
        let img = image::load_from_memory_with_format(&self.shots.get(self.seen[i])?, image::ImageFormat::Jpeg).ok()?.into_rgb8();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_passage_waits_on_the_disk_and_looks_the_same() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos/ombre.mp4");
        let index = Arc::new(super::super::super::index::read(&mut std::fs::File::open(&path).unwrap(), super::super::super::index::Part::All).unwrap());
        let dir = std::env::temp_dir().join(format!("motion-film-{}", std::process::id()));
        let film = |aside: Option<Store>| Film::fill(&path, &index, Tint::default(), 4..25, aside, || true).unwrap();
        let (a, b) = (film(None), film(Store::aside(&dir)));
        assert!(a.weight() > 1000 && b.weight() == 0 && (a.len(), b.len()) == (21, 21));
        for i in [0, 7, 20] {
            assert_eq!(a.still(i).unwrap().v, b.still(i).unwrap().v);
            assert_eq!(a.tiny(i), b.tiny(i));
        }
        std::fs::remove_dir_all(&dir).unwrap();
        // Une heure tient sur le disque, sans jamais descendre sous ce qu'il faut pour suivre une petite ombre.
        assert_eq!([1500, 12_000, 40_000, 108_000].map(|n| grain(n, true)), [(960, 92), (960, 92), (960, 82), (640, 82)]);
        assert_eq!([1500, 5000, 12_000].map(|n| grain(n, false)), [(960, 92), (960, 82), (640, 92)]);
    }
}
