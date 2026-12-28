//! Une image plate vue comme un objet en relief : ses bords et ses couleurs deviennent des pentes, qu'une lumière
//! éclaire. Les surfaces plates gardent leur couleur.

use crate::Within;
use crate::anim::Anim;
use crate::geom::M3;
use crate::model::Color;
use crate::outline::{blur, main_colours};
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

/// La lumière qui passe sur le relief d'une image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relief {
    /// Hauteur des bords, 1 = normale.
    pub height: f32,
    pub light: Color,
    /// D'où vient la lumière, en degrés : 0 = d'en haut, 90 = de la droite.
    pub angle: Anim<f32>,
    /// Pénombre : 0 = tout est éclairé, 1 = seul le côté de la lumière se voit.
    #[serde(default)]
    pub dim: f32,
    /// Éclat des arêtes.
    pub gloss: f32,
}

impl Default for Relief {
    fn default() -> Relief {
        Relief { height: 1.0, light: Color::WHITE, angle: (-40.0).into(), dim: 0.0, gloss: 0.8 }
    }
}

/// Relief à un instant donné, prêt à éclairer : tout est compté dans le plan de l'image.
#[derive(Clone, Debug)]
pub struct Lit {
    height: f32,
    light: [f32; 3],
    /// Vers la lumière, puis à mi-chemin entre elle et l'œil.
    to: [f32; 3],
    half: [f32; 3],
    /// Éclairage d'une surface plate, et le reflet qu'elle prendrait en se tournant vers la lumière.
    flat: f32,
    sheen: f32,
    /// Centre de la tache de lumière, compté depuis le centre de l'image, en côtés de l'image.
    spot: (f32, f32),
    dim: f32,
    gloss: f32,
}

/// Élévation de la lumière au-dessus de l'image.
const RISE: f32 = 0.88;

fn unit(v: [f32; 3]) -> [f32; 3] {
    let n = v.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    v.map(|v| v / n)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Relief {
    /// `plane` : orientation de l'image. Quand elle pivote, la lumière, elle, ne bouge pas.
    pub fn at(&self, t: f64, plane: &M3) -> Lit {
        let (s, c) = self.angle.at(t).to_radians().sin_cos();
        let (x, y, z) = (unit(plane.x), unit(plane.y), unit(plane.z));
        // L'œil et la lumière sont du côté des z négatifs.
        let local = |v: [f32; 3]| [dot(v, x), dot(v, y), -dot(v, z)];
        let to = unit(local([s, -c, -RISE]));
        let eye = local([0.0, 0.0, -1.0]);
        let half = unit([to[0] + eye[0], to[1] + eye[1], to[2] + eye[2]]);
        let l = self.light;
        Lit {
            height: self.height,
            light: [l.r, l.g, l.b].map(|v| v as f32 / 255.0),
            to,
            half,
            // Tournée vers la lumière, une surface plate garde sa couleur au lieu de blanchir.
            flat: (RISE / (1.0f32 + RISE * RISE).sqrt()).max(to[2]),
            sheen: half[2].max(0.0).powi(42) * 0.9,
            spot: (s * 0.43, -c * 0.43),
            dim: self.dim.clamp(0.0, 1.0),
            gloss: self.gloss.clamp(0.0, 2.0),
        }
    }
}

impl Lit {
    /// Éclaire une couleur prémultipliée (0..255). `slope` : pente à cet endroit ; `at` : place dans l'image, depuis
    /// son centre, en côtés.
    pub fn shine(&self, px: &mut [f32; 4], slope: [f32; 2], at: (f32, f32)) {
        let n = unit([-slope[0] * self.height, -slope[1] * self.height, 1.0]);
        let part = dot(n, self.to).max(0.0) / self.flat;
        let edge = (dot(n, self.half).max(0.0).powi(42) - self.sheen).max(0.0) * 0.85 * self.gloss;
        // Reflets d'un métal poli : ils ne se voient que sur les couleurs moyennes et colorées, dorures en tête.
        let a = px[3].max(1.0);
        let col = [px[0] / a, px[1] / a, px[2] / a];
        let (hi, lo) = (col[0].max(col[1]).max(col[2]), col[0].min(col[1]).min(col[2]));
        let luma = 0.299 * col[0] + 0.587 * col[1] + 0.114 * col[2];
        let metal = ((hi - lo) * 4.0).min(1.0) * ((luma - 0.12) * 4.0).clamp(0.0, 1.0) * ((0.85 - luma) * 4.0).clamp(0.0, 1.0);
        let sky = if metal > 0.0 { (0.5 + 0.5 * (n[1] * 5.0 + at.1 * 6.7 + self.to[0] * 3.0).sin()) * metal * 0.24 * self.gloss } else { 0.0 };
        // Dans la pénombre, la lumière baisse en s'éloignant de sa source.
        let glow = if self.dim > 0.0 {
            let far = (at.0 - self.spot.0).hypot(at.1 - self.spot.1);
            let near = (1.12 - far / 0.9).clamp(0.04, 1.0).powf(1.5);
            1.0 + (near - 1.0) * self.dim
        } else {
            1.0
        };
        for i in 0..3 {
            let v = col[i] * (0.36 + 0.64 * part * self.light[i]) + (edge + sky) * self.light[i];
            px[i] = (v * glow).clamp(0.0, 1.0) * px[3];
        }
    }
}

/// Pentes d'une image, point par point : combien elle monte vers la droite, puis vers le bas.
#[derive(Debug)]
pub struct Slopes {
    w: usize,
    h: usize,
    data: Vec<[i16; 2]>,
}

const FINE: f32 = 1024.0;

impl Slopes {
    pub fn of(image: &Pixmap) -> Slopes {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let (mains, flat) = main_colours(image);
        let total = image.pixels().iter().filter(|p| p.alpha() > 127).count().max(1) as f32;
        let whole = |c: &tiny_skia::PremultipliedColorU8| {
            let c = c.demultiply();
            [c.red() as f32, c.green() as f32, c.blue() as f32]
        };
        let far = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
        // Une couleur rare est un ornement : elle ressort plus qu'un grand fond.
        let mut area = vec![0.0f32; mains.len()];
        for p in image.pixels().iter().filter(|p| p.alpha() > 127) {
            let c = whole(p);
            let k = (0..mains.len()).min_by(|a, b| far(&mains[*a], &c).total_cmp(&far(&mains[*b], &c))).unwrap_or(0);
            area[k] += 1.0 / total;
        }
        let tall: Vec<f32> = area.iter().map(|a| (1.0 - a).powi(3) * 0.45).collect();
        let mut near: Vec<f32> = image.pixels().iter().map(|p| {
            let a = p.alpha() as f32 / 255.0;
            if a < 0.02 {
                return 0.0;
            }
            let c = whole(p);
            let up = if flat {
                let (mut sum, mut all) = (0.0, 1e-6);
                for (m, t) in mains.iter().zip(&tall) {
                    let k = (-far(m, &c) / 1500.0).exp();
                    (sum, all) = (sum + k * t, all + k);
                }
                sum / all
            } else {
                (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) / 255.0 * 0.22
            };
            a * (0.55 + up)
        }).collect();
        let side = w.max(h) as f32 / 1000.0;
        let mut wide = near.clone();
        std::thread::scope(|s| {
            s.spawn(|| blur(&mut near, w, h, 1.6 * side));
            blur(&mut wide, w, h, 6.4 * side);
        });
        // Une arête fine, posée sur un arrondi plus large.
        let z: Vec<f32> = near.iter().zip(&wide).map(|(a, b)| a * 9.0 + b * 16.0).collect();
        let at = |x: usize, y: usize| z[y.min(h - 1) * w + x.min(w - 1)];
        let part = |v: f32| (v * side / 2.0 * FINE).clamp(-32000.0, 32000.0) as i16;
        let data = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            [part(at(x + 1, y) - at(x.saturating_sub(1), y)), part(at(x, y + 1) - at(x, y.saturating_sub(1)))]
        });
        Slopes { w, h, data: data.collect() }
    }

    /// Pente entre quatre points, comme la couleur de l'image au même endroit.
    pub fn at(&self, x: i32, y: i32, ax: f32, ay: f32) -> [f32; 2] {
        let of = |x: i32, y: i32| self.data[y.within(0, self.h as i32 - 1) as usize * self.w + x.within(0, self.w as i32 - 1) as usize];
        let (a, b, c, d) = (of(x, y), of(x + 1, y), of(x, y + 1), of(x + 1, y + 1));
        std::array::from_fn(|n| {
            let v = |p: [i16; 2]| p[n] as f32;
            let (top, low) = (v(a) + (v(b) - v(a)) * ax, v(c) + (v(d) - v(c)) * ax);
            (top + (low - top) * ay) / FINE
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_face_turned_to_the_light_keeps_its_colour() {
        for turn in [-38.0f32, -15.0, 0.0, 15.0, 38.0] {
            for angle in [-130.0f32, -90.0, 0.0, 90.0, 120.0] {
                let (s, c) = turn.to_radians().sin_cos();
                let plane = M3 { x: [c, 0.0, s], y: [0.0, 1.0, 0.0], z: [-s, 0.0, c], ..M3::ID };
                let lit = Relief { angle: angle.into(), gloss: 1.0, ..Relief::default() }.at(0.0, &plane);
                for v in [0.0f32, 90.0] {
                    let mut px = [v, v, v, 255.0];
                    lit.shine(&mut px, [0.0, 0.0], (0.0, 0.0));
                    assert!(px[0] < v + 26.0, "{v} devient {} (incliné de {turn}, lumière à {angle})", px[0]);
                }
            }
        }
    }
}
