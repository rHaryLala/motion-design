//! Encodage vidéo par la puce spécialisée de la carte graphique, à travers Windows ou macOS.
//!
//! Chaque pilote a ses caprices : avant de lui confier un export, on lui fait encoder quelques images de la même
//! taille, puis on les relit avec notre propre lecteur. Le moindre écart, et le processeur s'en charge.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

use super::{Level, Yuv, mp4};
use crate::video::decode::{Data, Reader};
use crate::video::index;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(target_os = "macos")]
use mac::Chip;
#[cfg(windows)]
use windows::Chip;

/// Rien d'équivalent sur les autres systèmes.
#[cfg(not(any(windows, target_os = "macos")))]
enum Chip {}

#[cfg(not(any(windows, target_os = "macos")))]
impl Chip {
    fn new(_: Shape, _: &Path) -> Result<Chip, String> {
        Err("Pas d'encodeur matériel sur ce système.".into())
    }
    fn push(&mut self, _: &Yuv, _: Out) -> Result<(), String> {
        match *self {}
    }
    fn finish(self, _: Out) -> Result<(), String> {
        match self {}
    }
}

/// Reçoit chaque image encodée, dans l'ordre, au format « Annex B ».
type Out<'a> = &'a mut dyn FnMut(&[u8]) -> Result<(), String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    /// Débit visé, en bits par seconde.
    pub bps: u32,
}

impl Shape {
    pub fn new(w: u32, h: u32, fps: u32, level: Level) -> Shape {
        // Ces puces ont besoin d'un peu plus de place pour la même finesse.
        let bps = w as f64 * h as f64 * fps as f64 * level.bpp() * 1.5;
        Shape { w, h, fps, bps: bps.clamp(2e6, 150e6) as u32 }
    }
}

pub(super) struct Hard {
    chip: Chip,
    sent: u32,
    got: u32,
}

impl Hard {
    /// `near` : le fichier en cours d'écriture, à côté duquel un fichier de travail peut être posé.
    fn new(s: Shape, near: &Path) -> Result<Hard, String> {
        Ok(Hard { chip: Chip::new(s, near)?, sent: 0, got: 0 })
    }

    /// L'encodeur de cet ordinateur, s'il a réussi son essai à cette taille.
    pub fn tried(s: Shape, near: &Path) -> Option<Hard> {
        static KNOWN: Mutex<Vec<(Shape, bool)>> = Mutex::new(Vec::new());
        let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.0 == s).map(|k| k.1);
        let good = known.unwrap_or_else(|| {
            let good = crate::gpu::watched(|| std::panic::catch_unwind(|| probe(s, near))).is_ok_and(|r| r.is_ok());
            KNOWN.lock().unwrap_or_else(|e| e.into_inner()).push((s, good));
            good
        });
        if good { Hard::new(s, near).ok() } else { None }
    }

    pub fn push(&mut self, f: &Yuv, out: Out) -> Result<(), String> {
        self.sent += 1;
        let got = &mut self.got;
        self.chip.push(f, &mut |b| {
            *got += 1;
            out(b)
        })
    }

    pub fn finish(self, out: Out) -> Result<(), String> {
        let mut got = self.got;
        self.chip.finish(&mut |b| {
            got += 1;
            out(b)
        })?;
        if got == self.sent { Ok(()) } else { Err(format!("{got} images encodées sur {}", self.sent)) }
    }
}

/// Clarté et couleurs entrelacées, comme ces puces les attendent.
#[cfg(any(windows, target_os = "macos", test))]
fn weave(f: &Yuv, out: &mut [u8]) {
    for ((o, u), v) in out.chunks_exact_mut(2).zip(&f.u).zip(&f.v) {
        o.copy_from_slice(&[*u, *v]);
    }
}

const TRY: u32 = 14;

/// Une image d'essai : des aplats qui glissent, et un carré qui dit son numéro.
fn pattern(w: usize, h: usize, i: u32) -> Yuv {
    let mut f = Yuv { y: vec![0; w * h], u: vec![0; w / 2 * (h / 2)], v: vec![0; w / 2 * (h / 2)] };
    let step = i as usize * 6;
    for (y, row) in f.y.chunks_exact_mut(w).enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            *v = (40 + ((x + step) * 4 / w + y * 3 / h) % 5 * 36) as u8;
        }
        if y < h / 4 {
            row[..w / 4].fill(30 + i as u8 * 13);
        }
    }
    for (k, (u, v)) in f.u.iter_mut().zip(&mut f.v).enumerate() {
        let x = k % (w / 2);
        (*u, *v) = if x < w / 6 { (90, 160) } else if x < w / 3 { (150, 80) } else { (120, 200) };
    }
    f
}

fn probe(s: Shape, near: &Path) -> Result<(), String> {
    let path = near.with_extension("essai.part");
    let _tidy = Tidy(path.clone());
    let e = |e: std::io::Error| e.to_string();
    let (w, h) = (s.w as usize, s.h as usize);
    let mut out = mp4::Writer::new(File::create(&path).map_err(e)?, s.w, s.h, s.fps, None)?;
    let mut hard = Hard::new(s, near)?;
    for i in 0..TRY {
        hard.push(&pattern(w, h, i), &mut |b| out.frame(b))?;
    }
    hard.finish(&mut |b| out.frame(b))?;
    out.finish()?;
    let index = Arc::new(index::read(&mut File::open(&path).map_err(e)?, index::Part::Whole)?);
    if index.len() != TRY as usize {
        return Err(format!("{} images relues", index.len()));
    }
    let mut r = Reader::new(&path, index, 2)?;
    for i in 0..TRY {
        let Some((n, p)) = r.next()? else { return Err(format!("image {i} illisible")) };
        let want = pattern(w, h, i);
        let Data::B8(got) = &p.data else { return Err("format inattendu".into()) };
        if n != i as usize || (p.w, p.h) != (w, h) {
            return Err(format!("image {n} de {} x {}", p.w, p.h));
        }
        for (a, b) in got.iter().zip([&want.y, &want.u, &want.v]) {
            let far = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / b.len() as f64;
            if a.len() != b.len() || far > 5.0 {
                return Err(format!("image {i} : écart {far:.1}"));
            }
        }
    }
    Ok(())
}

/// Efface un fichier de travail quoi qu'il arrive.
pub(super) struct Tidy(pub PathBuf);

impl Drop for Tidy {
    fn drop(&mut self) {
        // Windows tient parfois un fichier un instant après sa fermeture : on insiste, sans faire attendre.
        let busy = |p: &Path| fs::remove_file(p).is_err() && p.exists();
        if busy(&self.0) {
            let p = std::mem::take(&mut self.0);
            std::thread::spawn(move || {
                for _ in 0..60 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if !busy(&p) {
                        break;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_woven_in_pairs() {
        let f = Yuv { y: vec![0; 8], u: vec![1, 2], v: vec![3, 4] };
        let mut out = [0; 4];
        weave(&f, &mut out);
        assert_eq!(out, [1, 3, 2, 4]);
    }

    /// Sans puce sur l'ordinateur des essais, c'est l'encodeur du système qui passe par le même chemin.
    #[test]
    fn the_system_encoder_gives_back_what_it_was_given() {
        let near = std::env::temp_dir().join(format!("hetsika-puce-{}.mp4", std::process::id()));
        for (w, h) in [(640, 360), (1920, 1080), (1080, 1920)] {
            let r = probe(Shape::new(w, h, 30, Level::High), &near);
            println!("{w} x {h} : {r:?}");
            match r {
                Ok(()) => {}
                // Un système sans encodeur du tout est permis ; un encodeur qui se trompe ne l'est pas.
                Err(e) => assert!(e.contains("Pas d'encodeur"), "{e}"),
            }
        }
    }
}
