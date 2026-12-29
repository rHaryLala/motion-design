//! Les mesures d'une image : forme d'onde, parade, vecteurscope, histogramme. Et de quoi rapprocher deux images.

use super::color::luma;
use super::{Recipe, Step};
use crate::Within;
use crate::model::{Vec2, vec2};
use tiny_skia::Pixmap;

pub const ACROSS: usize = 256;
pub const TALL: usize = 128;
pub const ROUND: usize = 128;

/// Combien de pixels tombent sur chaque case, de 0 à 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scopes {
    /// `ACROSS` colonnes de `TALL` cases, le noir en premier : lumière, rouge, vert, bleu.
    pub wave: [Vec<f32>; 4],
    /// Carré de `ROUND` cases : du bleu en largeur, du rouge en hauteur, vers le haut.
    pub vector: Vec<f32>,
    /// 256 niveaux : lumière, rouge, vert, bleu.
    pub levels: [Vec<f32>; 4],
    /// Part de l'image toute noire, et toute blanche.
    pub crushed: f32,
    pub burnt: f32,
}

/// Couleurs visibles d'une image, environ `most` d'entre elles, avec leur place en largeur de 0 à 1.
fn seen(pm: &Pixmap, most: usize) -> impl Iterator<Item = (f32, [f32; 3])> + '_ {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let step = ((w * h) as f32 / most as f32).sqrt().ceil().max(1.0) as usize;
    (0..h).step_by(step).flat_map(move |y| (0..w).step_by(step).map(move |x| (x, y))).filter_map(move |(x, y)| {
        let p = &pm.data()[(y * w + x) * 4..][..4];
        let a = p[3] as f32;
        (a > 127.0).then(|| (x as f32 / w as f32, [p[0], p[1], p[2]].map(|v| (v as f32 / a).min(1.0))))
    })
}

/// Bleu et rouge d'une couleur, sa lumière ôtée, de -0.5 à 0.5.
pub fn chroma(c: [f32; 3]) -> (f32, f32) {
    let l = luma(c);
    ((c[2] - l) / 1.8556, (c[0] - l) / 1.5748)
}

/// Mesure une image.
pub fn scopes(pm: &Pixmap) -> Scopes {
    let mut s = Scopes { wave: std::array::from_fn(|_| vec![0.0; ACROSS * TALL]), vector: vec![0.0; ROUND * ROUND], levels: std::array::from_fn(|_| vec![0.0; 256]), ..Scopes::default() };
    let mut n = 0.0f32;
    for (x, c) in seen(pm, 160_000) {
        let l = luma(c);
        n += 1.0;
        let col = ((x * ACROSS as f32) as usize).min(ACROSS - 1);
        for (i, v) in [l, c[0], c[1], c[2]].into_iter().enumerate() {
            s.wave[i][col * TALL + (v * (TALL - 1) as f32 + 0.5) as usize] += 1.0;
            s.levels[i][(v * 255.0 + 0.5) as usize] += 1.0;
        }
        let (b, r) = chroma(c);
        let at = |v: f32| (((v + 0.5) * ROUND as f32) as usize).min(ROUND - 1);
        s.vector[at(r) * ROUND + at(b)] += 1.0;
        // Un codec n'atteint jamais tout à fait le noir ni le blanc.
        s.crushed += (l < 3.0 / 255.0) as u32 as f32;
        s.burnt += (c[0].min(c[1]).min(c[2]) > 251.0 / 255.0) as u32 as f32;
    }
    if n == 0.0 {
        return s;
    }
    (s.crushed, s.burnt) = (s.crushed / n, s.burnt / n);
    // Une trace fine doit se voir à côté d'un aplat.
    let ease = |v: &mut Vec<f32>, full: f32| v.iter_mut().for_each(|v| *v = (*v / full).min(1.0).sqrt());
    s.wave.iter_mut().for_each(|w| ease(w, n / ACROSS as f32 * 0.12));
    ease(&mut s.vector, n * 0.004);
    let top = s.levels.iter().flat_map(|l| &l[1..255]).fold(0.0f32, |a, v| a.max(*v)).max(1.0);
    s.levels.iter_mut().for_each(|l| ease(l, top));
    s
}

/// Ce qui résume les couleurs d'une image : ses niveaux, du sombre au clair, et sa saturation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mood {
    levels: [[f32; 5]; 3],
    sat: f32,
}

const PARTS: [f32; 5] = [0.02, 0.25, 0.5, 0.75, 0.98];

pub fn mood(pm: &Pixmap) -> Option<Mood> {
    let all: Vec<[f32; 3]> = seen(pm, 40_000).map(|p| p.1).collect();
    if all.len() < 16 {
        return None;
    }
    let mut levels = [[0.0; 5]; 3];
    for (n, out) in levels.iter_mut().enumerate() {
        let mut one: Vec<f32> = all.iter().map(|c| c[n]).collect();
        one.sort_by(f32::total_cmp);
        *out = PARTS.map(|p| one[(p * (one.len() - 1) as f32) as usize]);
    }
    let sat = all.iter().map(|c| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])).sum::<f32>() / all.len() as f32;
    Some(Mood { levels, sat })
}

/// La correction qui donne à une image les couleurs d'une autre.
pub fn matched(from: &Mood, to: &Mood) -> Step {
    let line = |n: usize| -> Vec<Vec2> {
        let (a, b) = (&from.levels[n], &to.levels[n]);
        let mut out = vec![vec2(0.0, 0.0)];
        for i in 0..5 {
            // Un peu en retrait : deux images différentes n'ont pas à devenir identiques.
            let p = vec2(a[i], a[i] + (b[i] - a[i]) * 0.9);
            let last = out[out.len() - 1];
            if p.x - last.x > 0.05 && p.x < 0.96 {
                // Ni trait plat, ni marche : l'image garderait des taches.
                let slope = ((p.y - last.y) / (p.x - last.x)).within(0.25, 3.0);
                out.push(vec2(p.x, (last.y + slope * (p.x - last.x)).within(0.0, 1.0)));
            }
        }
        let last = out[out.len() - 1];
        out.push(vec2(1.0, (last.y + (1.0 - last.x) * 3.0).min(1.0)));
        out
    };
    let mut recipe = Recipe::default();
    (recipe.curves.red, recipe.curves.green, recipe.curves.blue) = (line(0), line(1), line(2));
    // Ce que les courbes laissent encore d'écart de saturation.
    let mean = |m: &Mood| (0..5).map(|i| m.levels.iter().fold(0.0f32, |a, l| a.max(l[i])) - m.levels.iter().fold(1.0f32, |a, l| a.min(l[i]))).sum::<f32>() / 5.0;
    let (a, b) = ((from.sat - mean(from)).max(0.02), (to.sat - mean(to)).max(0.02));
    recipe.tone.sat = ((b / a - 1.0) * 0.5).within(-0.4, 0.4);
    Step { recipe, ..Step::new("Assortir") }
}

#[cfg(test)]
mod tests {
    use super::super::color::cooked;
    use super::*;
    use std::collections::BTreeMap;

    /// Une image de synthèse, passée par `f`.
    fn view(f: impl Fn([f32; 3]) -> [f32; 3]) -> Pixmap {
        let mut pm = Pixmap::new(200, 120).unwrap();
        for (i, p) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % 200) as f32 / 199.0, (i / 200) as f32 / 119.0);
            let c = f([0.1 + 0.8 * x, 0.15 + 0.6 * x * y + 0.1, 0.2 + 0.5 * y]);
            p.copy_from_slice(&[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255]);
        }
        pm
    }

    #[test]
    fn scopes_say_where_the_light_is() {
        let mut pm = Pixmap::new(100, 50).unwrap();
        for (i, p) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(if i % 100 < 50 { &[0, 0, 0, 255] } else { &[255, 0, 0, 255] });
        }
        let s = scopes(&pm);
        assert!(s.wave[0][10 * TALL] > 0.5 && s.wave[1][199 * TALL + TALL - 1] > 0.5 && s.wave[1][199 * TALL] == 0.0);
        assert!((s.crushed - 0.5).abs() < 0.02 && s.burnt == 0.0);
        let (b, r) = chroma([1.0, 0.0, 0.0]);
        let at = |v: f32| ((v + 0.5) * ROUND as f32) as usize;
        assert!(s.vector[at(r).min(ROUND - 1) * ROUND + at(b)] > 0.5 && s.vector[ROUND / 2 * ROUND + ROUND / 2] > 0.5);
        // Rien à voir : rien ne casse.
        assert_eq!(scopes(&Pixmap::new(3, 3).unwrap()).burnt, 0.0);
        assert!(mood(&Pixmap::new(30, 30).unwrap()).is_none());
    }

    #[test]
    fn a_shot_takes_the_colours_of_another() {
        let (warm, cold) = (view(|c| [c[0] * 0.95 + 0.05, c[1] * 0.85, c[2] * 0.6]), view(|c| [c[0] * 0.6, c[1] * 0.8, c[2] * 0.95 + 0.05]));
        let (a, b) = (mood(&cold).unwrap(), mood(&warm).unwrap());
        let s = matched(&a, &b);
        let mean = |pm: &Pixmap, r: &[Recipe]| {
            let all: Vec<[f32; 3]> = seen(pm, 4000).map(|p| cooked(r, &BTreeMap::new(), p.1)).collect();
            [0, 1, 2].map(|n| all.iter().map(|c| c[n]).sum::<f32>() / all.len() as f32)
        };
        let gap = |a: [f32; 3], b: [f32; 3]| (0..3).map(|n| (a[n] - b[n]).abs()).sum::<f32>();
        let (before, after) = (gap(mean(&cold, &[]), mean(&warm, &[])), gap(mean(&cold, &[s.recipe.clone()]), mean(&warm, &[])));
        assert!(after < before * 0.3, "{before} {after}");
        // Assortie à elle-même, une image ne bouge presque pas.
        let same = matched(&b, &b);
        assert!(gap(mean(&warm, &[same.recipe]), mean(&warm, &[])) < 0.02);
    }
}
