//! Les réseaux qui reconnaissent le sujet d'une image. Ils sont livrés dans le logiciel et calculent sur le
//! processeur ; `tools/modeles.py` les prépare et décrit leur format.

use flate2::read::ZlibDecoder;
use image::imageops::{FilterType, resize};
use image::{ImageBuffer, Rgba};
use rten::{Model, ModelOptions, RunOptions, ThreadPool};
use rten_tensor::{NdTensor, prelude::*};
use std::borrow::Cow;
use std::io::Read;
use std::sync::Arc;
use tiny_skia::Pixmap;

const MAGIC: &[u8] = b"MDRESEAU";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Net {
    /// Le sujet d'une photo, quel qu'il soit. Précis et lent.
    Photo,
    /// Des personnes, assez vite pour une vidéo.
    Person,
}

/// Part du sujet en chaque point, 0 à 255. Ses proportions ne sont pas forcément celles de l'image.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

pub struct Brain {
    net: Net,
    model: Model,
}

#[cfg(not(target_os = "macos"))]
fn file(net: Net) -> Result<Cow<'static, [u8]>, String> {
    Ok(Cow::Borrowed(match net {
        Net::Photo => include_bytes!("../../models/photo.bin"),
        Net::Person => include_bytes!("../../models/personne.bin"),
    }))
}

/// Sur un Mac, ces fichiers sont à côté du programme, voir `motion_voice::resource`.
#[cfg(target_os = "macos")]
fn file(net: Net) -> Result<Cow<'static, [u8]>, String> {
    let name = if net == Net::Photo { "photo.bin" } else { "personne.bin" };
    let read = motion_voice::resource(name, concat!(env!("CARGO_MANIFEST_DIR"), "/models"));
    read.map(Cow::Owned).map_err(|_| "Outil de détourage introuvable : réinstalle l'application".to_string())
}

impl Brain {
    pub fn load(net: Net) -> Result<Brain, String> {
        let (graph, weights) = unpack(&file(net)?)?;
        let mut o = ModelOptions::with_all_ops();
        let model = o.external_data("poids.data", weights).load(graph);
        Ok(Brain { net, model: model.map_err(|e| format!("Outil de détourage illisible : {e}"))? })
    }

    /// Taille à laquelle le réseau regarde une image.
    fn size(&self, w: u32, h: u32) -> (u32, u32) {
        match self.net {
            Net::Photo => (1024, 1024),
            // Une même surface quel que soit le format, donc une même durée de calcul.
            Net::Person => {
                let k = (w as f32 / h as f32).clamp(0.3, 3.3);
                let side = |v: f32| ((v / 32.0).round() as u32 * 32).max(256);
                let s = (560.0 * 560.0f32).sqrt();
                (side(s * k.sqrt()), side(s / k.sqrt()))
            }
        }
    }

    /// Cherche le sujet. `pool` : les cœurs à employer, sinon tous.
    pub fn mask(&self, img: &Pixmap, pool: Option<&Arc<ThreadPool>>) -> Result<Mask, String> {
        let (w, h) = self.size(img.width(), img.height());
        let src = ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(img.width(), img.height(), img.data()).ok_or("image vide")?;
        let small = resize(&src, w, h, FilterType::Triangle);
        let (mean, dev) = match self.net {
            Net::Photo => ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]),
            Net::Person => ([0.5; 3], [0.5; 3]),
        };
        let (w, h) = (w as usize, h as usize);
        let x = NdTensor::<f32, 4>::from_fn([1, 3, h, w], |[_, c, y, x]| {
            let p = small.get_pixel(x as u32, y as u32).0;
            // Une partie transparente est vue sur du gris.
            let v = p[c] as f32 + (255 - p[3]) as f32 * 0.5;
            (v / 255.0 - mean[c]) / dev[c]
        });
        let o = RunOptions::default().with_thread_pool(pool.cloned());
        let fail = |e: &dyn std::fmt::Display| format!("Le détourage a échoué : {e}");
        let y = self.model.run_one(x.view().into(), Some(o)).map_err(|e| fail(&e))?;
        let y: NdTensor<f32, 4> = y.try_into().map_err(|e| fail(&e))?;
        if y.shape() != [1, 1, h, w] {
            return Err(fail(&"taille inattendue"));
        }
        let part = |v: f32| match self.net {
            Net::Photo => 1.0 / (1.0 + (-v).exp()),
            Net::Person => v,
        };
        let data = y.iter().map(|v| (part(*v).clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
        Ok(Mask { w, h, data })
    }
}

/// Rend le graphe et ses poids en virgule flottante, chacun à la place que le graphe annonce.
fn unpack(file: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let bad = || "Outil de détourage abîmé".to_string();
    let mut b = Vec::new();
    let body = file.strip_prefix(MAGIC).ok_or_else(bad)?;
    ZlibDecoder::new(body).read_to_end(&mut b).map_err(|_| bad())?;
    let mut rest = &b[..];
    let mut take = |n: usize| -> Result<&[u8], String> {
        let (a, r) = rest.split_at_checked(n).ok_or_else(bad)?;
        rest = r;
        Ok(a)
    };
    let int = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let n = int(take(4)?);
    let graph = take(n)?.to_vec();
    let (count, total) = (int(take(4)?), int(take(4)?));
    if total > 1 << 30 {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(total);
    for _ in 0..count {
        let head = take(10)?;
        let (kind, n, outs, last) = (head[0], int(&head[1..]), int(&head[5..]), head[9] == 1);
        if kind == 0 {
            out.extend_from_slice(take(n)?);
        } else {
            let scale: Vec<f32> =
                take(outs * 4)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            let q = take(n)?;
            // Poids d'une même sortie : à la suite, ou un sur `outs`.
            let run = if last { 1 } else { n / outs.max(1) }.max(1);
            for (i, row) in q.chunks(run).enumerate() {
                let s = scale[i % outs];
                out.extend(row.iter().flat_map(|v| (*v as i8 as f32 * s).to_le_bytes()));
            }
        }
        out.resize(out.len().next_multiple_of(16), 0);
    }
    if out.len() != total { Err(bad()) } else { Ok((graph, out)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::tests::{object, on_scenery, overlap};

    #[test]
    fn an_object_is_found_on_a_busy_background() {
        let brain = Brain::load(Net::Photo).unwrap();
        let cup = object("trophee");
        let (img, truth) = on_scenery(&cup, 900, 700);
        let m = brain.mask(&img, None).unwrap();
        assert_eq!((m.w, m.h), (1024, 1024));
        let k = overlap(&m, &truth);
        assert!(k > 0.93, "{k}");
        // Le même calcul donne la même découpe.
        assert_eq!(brain.mask(&img, None).unwrap(), m);
    }

    #[test]
    fn the_video_net_keeps_the_shape_of_the_picture() {
        let brain = Brain::load(Net::Person).unwrap();
        let img = Pixmap::new(1080, 1920).unwrap();
        let pool = Arc::new(ThreadPool::with_num_threads(1));
        let m = brain.mask(&img, Some(&pool)).unwrap();
        assert_eq!((m.w, m.h), (416, 736));
        assert_eq!(m.data.len(), 416 * 736);
        // Une bande très étroite passe aussi.
        assert!(brain.mask(&Pixmap::new(3000, 20).unwrap(), Some(&pool)).is_ok());
    }

    #[test]
    fn a_damaged_file_is_refused() {
        assert!(unpack(b"autre chose").is_err());
        let whole = file(Net::Person).unwrap();
        assert!(unpack(&whole[..whole.len() / 2]).is_err());
    }
}
