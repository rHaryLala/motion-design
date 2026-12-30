//! Des couches de clarté et de couleur d'une vidéo aux pixels RVB de l'écran.

use super::decode::{Data, Planes};
use super::index::Tint;
use std::sync::OnceLock;
use tiny_skia::Pixmap;

/// Image prête à dessiner : redressée de `turn` quarts de tour, réduite de moitié `shrink` fois.
pub fn to_rgba(p: &Planes, tint: Tint, turn: u8, shrink: u32) -> Option<Pixmap> {
    to_rgba_from(p, p.bits, tint, turn, shrink)
}

/// Même travail pour une image dont les valeurs viennent d'un fichier à `bits` bits.
pub fn to_rgba_from(p: &Planes, bits: u32, tint: Tint, turn: u8, shrink: u32) -> Option<Pixmap> {
    let conv = Conv::new(tint, p, bits);
    match &p.data {
        Data::B8(d) => paint(p, d, conv, turn, shrink),
        Data::B16(d) => paint(p, d, conv, turn, shrink),
    }
}

/// Les mêmes couleurs, dites sans détour. Rien d'indiqué : la haute définition est en BT.709, le reste en BT.601.
pub fn told(t: Tint, p: &Planes) -> Tint {
    let known = [1, 5, 6, 9, 10].contains(&t.matrix);
    Tint { matrix: if known { t.matrix } else if p.w.max(p.h) >= 1280 || p.w.min(p.h) >= 720 { 1 } else { 6 }, ..t }
}

/// Comment relire ce que donne `from_rgba`.
pub const SCREEN: Tint = Tint { primaries: 2, transfer: 2, matrix: 1, full: true };

/// Une image de l'écran remise en clarté et couleurs, sur 12 bits.
pub fn from_rgba(img: &Pixmap) -> Planes {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let (mut y, mut u, mut v) = (Vec::with_capacity(w * h), vec![0f32; cw * ch], vec![0f32; cw * ch]);
    let mut n = vec![0f32; cw * ch];
    const ONE: f32 = 4095.0 / 255.0;
    for (i, c) in img.data().as_chunks::<4>().0.iter().enumerate() {
        let [r, g, b] = [c[0] as f32, c[1] as f32, c[2] as f32];
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        y.push((l * ONE + 0.5) as u16);
        let k = i / w / 2 * cw + i % w / 2;
        (u[k] += (b - l) / 1.8556, v[k] += (r - l) / 1.5748, n[k] += 1.0).0
    }
    let end = |c: Vec<f32>| c.iter().zip(&n).map(|(c, n)| (c / n * ONE + 2048.5) as u16).collect();
    Planes { w, h, sub: (1, 1), bits: 12, data: Data::B16([y, end(u), end(v)]) }
}

/// Une couche de l'image, lue ligne par ligne à la taille voulue : moyenne par carrés pour réduire,
/// mélange des voisins si elle est moins fine que l'image.
struct Plane<'a, T> {
    src: &'a [T],
    w: usize,
    h: usize,
    /// Réductions de moitié restant à faire (négatif : à agrandir du double).
    down: (i32, i32),
    bits: u32,
}

impl<T: Copy + Into<u32>> Plane<'_, T> {
    fn line(&self, y: usize) -> &[T] {
        &self.src[y.min(self.h - 1) * self.w..][..self.w]
    }

    /// Remplit `out` de valeurs sur 12 bits, quelle que soit la finesse du fichier.
    fn row(&self, y: usize, out: &mut [i16], sum: &mut Vec<u32>) {
        let (dx, dy) = (self.down.0.max(0) as u32, self.down.1.max(0) as u32);
        // Lignes à additionner. Agrandie, une ligne de couleur tombe entre deux lignes d'image.
        sum.clear();
        let mut extra = dy;
        if self.down.1 < 0 {
            let near = self.line(y / 2);
            let far = self.line(if y % 2 == 0 { (y / 2).saturating_sub(1) } else { y / 2 + 1 });
            sum.extend(near.iter().zip(far).map(|(a, b)| (*a).into() * 3 + (*b).into()));
            extra = 2;
        } else {
            sum.extend(self.line(y << dy).iter().map(|v| (*v).into()));
            for k in 1..1usize << dy {
                sum.iter_mut().zip(self.line((y << dy) + k)).for_each(|(s, v)| *s += (*v).into());
            }
        }
        // Puis les colonnes.
        let (up, down) = ((12u32.saturating_sub(self.bits)), extra + dx);
        let fit = |v: u32| ((v << up) >> down) as i16;
        if self.down.0 < 0 {
            // Une couleur sur deux tombe juste sur un pixel, l'autre entre deux.
            sum.push(*sum.last().unwrap());
            for (o, c) in out.chunks_mut(2).zip(sum.windows(2)) {
                o[0] = fit(c[0]);
                if let Some(o) = o.get_mut(1) {
                    *o = fit((c[0] + c[1]) >> 1);
                }
            }
        } else if dx == 0 {
            out.iter_mut().zip(sum.iter()).for_each(|(o, v)| *o = fit(*v));
        } else if dx == 1 {
            sum.resize(out.len() * 2, *sum.last().unwrap());
            out.iter_mut().zip(sum.chunks_exact(2)).for_each(|(o, v)| *o = fit(v[0] + v[1]));
        } else {
            sum.resize(out.len() << dx, *sum.last().unwrap());
            out.iter_mut().zip(sum.chunks_exact(1 << dx)).for_each(|(o, v)| *o = fit(v.iter().sum()));
        }
    }
}

/// Lignes redressées d'un coup, pour ne pas sauter dans toute l'image à chaque pixel.
const BAND: usize = 16;

fn paint<T: Copy + Into<u32>>(p: &Planes, d: &[Vec<T>; 3], conv: Conv, turn: u8, shrink: u32) -> Option<Pixmap> {
    let (w, h) = ((p.w >> shrink).max(1), (p.h >> shrink).max(1));
    let (cw, ch) = (p.w.div_ceil(1 << p.sub.0), p.h.div_ceil(1 << p.sub.1));
    let down = shrink as i32;
    let y = Plane { src: &d[0], w: p.w, h: p.h, down: (down, down), bits: p.bits };
    let fine = (down - p.sub.0 as i32, down - p.sub.1 as i32);
    let chroma = |i: usize| Plane { src: &d[i], w: cw, h: ch, down: fine, bits: p.bits };
    let (u, v) = (chroma(1), chroma(2));
    let (ow, oh) = if turn % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = Pixmap::new(ow as u32, oh as u32)?;
    let data: &mut [[u8; 4]] = out.data_mut().as_chunks_mut().0;
    let (mut ry, mut ru, mut rv, mut sum) = (vec![0; w], vec![0; w], vec![0; w], Vec::new());
    let mut band = vec![[0u8; 4]; w * BAND];
    for from in (0..h).step_by(BAND) {
        let n = BAND.min(h - from);
        for (j, line) in band.chunks_exact_mut(w).enumerate().take(n) {
            y.row(from + j, &mut ry, &mut sum);
            u.row(from + j, &mut ru, &mut sum);
            v.row(from + j, &mut rv, &mut sum);
            conv.line(&ry, &ru, &rv, line);
        }
        match turn {
            1 => {
                for (x, o) in data.chunks_exact_mut(ow).enumerate() {
                    let o = &mut o[ow - from - n..ow - from];
                    o.iter_mut().rev().enumerate().for_each(|(j, o)| *o = band[j * w + x]);
                }
            }
            3 => {
                for (x, o) in data.chunks_exact_mut(ow).rev().enumerate() {
                    o[from..from + n].iter_mut().enumerate().for_each(|(j, o)| *o = band[j * w + x]);
                }
            }
            2 => {
                let to = &mut data[(h - from - n) * w..(h - from) * w];
                to.iter_mut().rev().zip(&band).for_each(|(o, c)| *o = *c);
            }
            _ => data[from * w..(from + n) * w].copy_from_slice(&band[..n * w]),
        }
    }
    Some(out)
}

/// Passage de la clarté et des couleurs au rouge, vert, bleu, en virgule fixe sur 16 bits :
/// le compilateur traite ainsi huit pixels à la fois.
struct Conv {
    black: i16,
    /// Gains : clarté, rouge de V, vert de U, vert de V, bleu de U. 8192 = 1.
    k: [i16; 5],
    hdr: Option<&'static Hdr>,
}

impl Conv {
    fn new(t: Tint, p: &Planes, bits: u32) -> Conv {
        let (kr, kb) = match told(t, p).matrix {
            1 => (0.2126, 0.0722),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let kg = 1.0 - kr - kb;
        let hdr = match t.transfer {
            16 => Some(HDR[0].get_or_init(|| Hdr::new(pq, false))),
            18 => Some(HDR[1].get_or_init(|| Hdr::new(hlg, true))),
            _ => None,
        };
        // Étendue de la clarté et des couleurs dans le fichier, sur 4096 ; en sortie, 4080 = 255.
        let one = 4096.0 / (1u32 << bits) as f64;
        let (black, sy, sc) = if t.full { (0.0, 4096.0 - one, 4096.0 - one) } else { (256.0, 3504.0, 3584.0) };
        let g = |v: f64| (v * 4080.0 * 8192.0).round() as i16;
        let k = [
            g(1.0 / sy),
            g(2.0 * (1.0 - kr) / sc),
            g(2.0 * (1.0 - kb) * kb / kg / sc),
            g(2.0 * (1.0 - kr) * kr / kg / sc),
            g(2.0 * (1.0 - kb) / sc),
        ];
        Conv { black: black as i16, k, hdr }
    }

    fn line(&self, y: &[i16], u: &[i16], v: &[i16], out: &mut [[u8; 4]]) {
        let k = self.k;
        let mul = |a: i16, k: i16| ((a as i32 * k as i32) >> 16) as i16;
        let rgb = |y: i16, u: i16, v: i16| {
            let y = mul((y - self.black) << 3, k[0]);
            let (u, v) = ((u - 2048) << 3, (v - 2048) << 3);
            [y + mul(v, k[1]), y - mul(u, k[2]) - mul(v, k[3]), y + mul(u, k[4])]
        };
        let n = out.len();
        let each = out.iter_mut().zip(&y[..n]).zip(u[..n].iter().zip(&v[..n]));
        match self.hdr {
            None => {
                for ((o, y), (u, v)) in each {
                    let [r, g, b] = rgb(*y, *u, *v).map(|c| ((c + 8) >> 4).clamp(0, 255) as u8);
                    *o = [r, g, b, 255];
                }
            }
            Some(h) => {
                for ((o, y), (u, v)) in each {
                    let [r, g, b] = h.sdr(rgb(*y, *u, *v));
                    *o = [r, g, b, 255];
                }
            }
        }
    }
}

static HDR: [OnceLock<Hdr>; 2] = [OnceLock::new(), OnceLock::new()];

/// Ramène une image HDR (BT.2020) aux couleurs d'un écran normal. 1 = blanc de référence.
struct Hdr {
    light: Vec<f32>,
    code: Vec<u8>,
    hlg: bool,
}

/// Courbe des téléphones : lumière de la scène, entre 0 et 1.
fn hlg(e: f64) -> f64 {
    let (a, b, c) = (0.17883277, 0.28466892, 0.55991073);
    if e <= 0.5 { e * e / 3.0 } else { (((e - c) / a).exp() + b) / 12.0 }
}

/// Courbe PQ : lumière de l'écran, blanc de référence à 203 cd/m².
fn pq(e: f64) -> f64 {
    let p = e.powf(1.0 / 78.84375);
    let v = ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125);
    v * 10_000.0 / 203.0
}

impl Hdr {
    fn new(curve: fn(f64) -> f64, hlg: bool) -> Hdr {
        let light = (0..4096).map(|i| curve((i as f64 / 4080.0).min(1.0)) as f32).collect();
        let code = (0..4096)
            .map(|i| {
                let v = i as f64 / 4095.0;
                let c = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (c * 255.0).round() as u8
            })
            .collect();
        Hdr { light, code, hlg }
    }

    fn sdr(&self, c: [i16; 3]) -> [u8; 3] {
        let [mut r, mut g, mut b] = c.map(|c| self.light[c.clamp(0, 4095) as usize]);
        if self.hlg {
            // Un écran HDR de 1000 cd/m² renforce un peu les contrastes.
            let y = 0.2627 * r + 0.678 * g + 0.0593 * b;
            let k = y.max(1e-6).powf(0.2) * 1000.0 / 203.0;
            (r, g, b) = (r * k, g * k, b * k);
        }
        let l = [
            1.6605 * r - 0.5876 * g - 0.0728 * b,
            -0.1246 * r + 1.1329 * g - 0.0083 * b,
            -0.0182 * r - 0.1006 * g + 1.1187 * b,
        ]
        .map(|v| v.max(0.0));
        // Les hautes lumières sont tassées sous le blanc au lieu d'être coupées, sans changer de teinte.
        let m = l[0].max(l[1]).max(l[2]);
        let knee = 0.7;
        let k = if m <= knee { 1.0 } else { (knee + (1.0 - knee) * (1.0 - (-(m - knee) / (1.0 - knee)).exp())) / m };
        l.map(|v| self.code[((v * k * 4095.0 + 0.5) as usize).min(4095)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: usize, h: usize, bits: u32, c: [u16; 3]) -> Planes {
        let n = w.div_ceil(2) * h.div_ceil(2);
        let data = if bits == 8 {
            Data::B8([vec![c[0] as u8; w * h], vec![c[1] as u8; n], vec![c[2] as u8; n]])
        } else {
            Data::B16([vec![c[0]; w * h], vec![c[1]; n], vec![c[2]; n]])
        };
        Planes { w, h, sub: (1, 1), bits, data }
    }

    fn color(p: &Planes, t: Tint, shrink: u32) -> [u8; 3] {
        let pm = to_rgba(p, t, 0, shrink).unwrap();
        let c = pm.pixels()[pm.pixels().len() / 2];
        assert!(pm.pixels().iter().all(|p| *p == c && p.alpha() == 255));
        [c.red(), c.green(), c.blue()]
    }

    fn near(a: [u8; 3], b: [u8; 3], tol: i32) {
        assert!(a.iter().zip(b).all(|(a, b)| (*a as i32 - b as i32).abs() <= tol), "{a:?} au lieu de {b:?}");
    }

    #[test]
    fn reference_colors_in_every_standard() {
        let t = |matrix, full| Tint { matrix, full, ..Tint::default() };
        for shrink in 0..3 {
            // Rouge pur, d'après les normes.
            near(color(&flat(34, 18, 8, [63, 102, 240]), t(1, false), shrink), [255, 0, 0], 2);
            near(color(&flat(34, 18, 8, [81, 90, 240]), t(6, false), shrink), [254, 0, 0], 2);
            near(color(&flat(34, 18, 10, [250, 409, 960]), t(1, false), shrink), [255, 0, 0], 2);
            near(color(&flat(34, 18, 8, [54, 99, 255]), t(1, true), shrink), [255, 0, 0], 3);
            near(color(&flat(33, 17, 8, [235, 128, 128]), t(2, false), shrink), [255; 3], 0);
            near(color(&flat(33, 17, 8, [16, 128, 128]), t(2, false), shrink), [0; 3], 0);
        }
        // Sans indication, une petite image est en BT.601 et une grande en BT.709.
        near(color(&flat(1280, 720, 8, [63, 102, 240]), Tint::default(), 0), [255, 0, 0], 2);
        near(color(&flat(640, 480, 8, [81, 90, 240]), Tint::default(), 0), [254, 0, 0], 2);
    }

    #[test]
    fn hdr_white_stays_white_and_highlights_keep_detail() {
        for (transfer, white, sun) in [(18, 0.75, 1.0), (16, 0.58, 0.75)] {
            let t = Tint { primaries: 9, transfer, matrix: 9, full: false };
            let gray = |e: f64| color(&flat(16, 16, 10, [(64.0 + 876.0 * e) as u16, 512, 512]), t, 0);
            let (w, s) = (gray(white), gray(sun));
            assert!(w[0] > 235 && w[0] < 252 && s[0] > w[0] + 2, "{transfer} : {w:?} {s:?}");
            assert_eq!(gray(0.0), [0; 3]);
            // Un gris reste gris.
            let g = gray(0.4);
            assert!(g[0].abs_diff(g[1]) < 3 && g[1].abs_diff(g[2]) < 3 && g[0] > 60 && g[0] < 160, "{g:?}");
        }
    }

    #[test]
    fn each_quarter_turn_moves_the_corner() {
        let mut p = flat(8, 4, 8, [16, 128, 128]);
        let Data::B8(d) = &mut p.data else { unreachable!() };
        d[0][0] = 235;
        let lit = |turn| {
            let pm = to_rgba(&p, Tint::default(), turn, 0).unwrap();
            let i = pm.pixels().iter().position(|p| p.red() > 200).unwrap() as u32;
            (pm.width(), pm.height(), i % pm.width(), i / pm.width())
        };
        assert_eq!([0, 1, 2, 3].map(lit), [(8, 4, 0, 0), (4, 8, 3, 0), (8, 4, 7, 3), (4, 8, 0, 7)]);
    }
}
