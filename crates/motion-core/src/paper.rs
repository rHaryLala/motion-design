//! Papier : cadres de photos, bords déchirés et scotch.

use crate::geom::{Box2, polygon};
use crate::model::Color;
use serde::{Deserialize, Serialize};
use tiny_skia::{Path, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MountStyle {
    Full,
    Border,
    Polaroid,
    Torn,
}

impl MountStyle {
    pub const ALL: [(MountStyle, &'static str); 4] = [
        (MountStyle::Full, "Plein"),
        (MountStyle::Border, "Bord blanc"),
        (MountStyle::Polaroid, "Polaroid"),
        (MountStyle::Torn, "Papier déchiré"),
    ];
}

/// Cadre d'une photo ou d'une vidéo : il a la taille du calque, et l'image le remplit sans se déformer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mount {
    pub style: MountStyle,
    /// Couleur du papier.
    pub color: Color,
    /// Épaisseur du bord, en part du petit côté.
    pub border: f32,
    /// Un morceau de scotch en haut.
    pub tape: bool,
    /// Partie montrée : -1 = bord gauche ou haut, 0 = milieu, 1 = bord droit ou bas.
    pub x: f32,
    pub y: f32,
    /// 1 = l'image remplit juste le cadre.
    pub zoom: f32,
}

pub const TAPE: Color = Color { r: 0xEA, g: 0xDD, b: 0xB4, a: 190 };

fn sane(v: f32, lo: f32, hi: f32, or: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { or }
}

impl Mount {
    pub fn new(style: MountStyle) -> Mount {
        let tape = matches!(style, MountStyle::Polaroid | MountStyle::Torn);
        Mount { style, color: Color::hex(0xFBF8F1), border: 0.06, tape, x: 0.0, y: 0.0, zoom: 1.0 }
    }

    /// Épaisseur du bord en pixels.
    fn rim(&self, area: Box2) -> f32 {
        area.w().min(area.h()) * sane(self.border, 0.0, 0.3, 0.06)
    }

    /// Taille de la feuille qui montre en entier une image de `w` × `h`.
    pub fn around(&self, w: f32, h: f32) -> (f32, f32) {
        let (mut sw, mut sh) = (w, h);
        for _ in 0..40 {
            let inside = self.window(Box2::centered(sw, sh));
            (sw, sh) = (w + sw - inside.w(), h + sh - inside.h());
        }
        (sw, sh)
    }

    /// Place de l'image dans le cadre.
    pub fn window(&self, area: Box2) -> Box2 {
        let b = self.rim(area);
        let [l, t, r, d] = match self.style {
            MountStyle::Full => [0.0; 4],
            MountStyle::Border => [b; 4],
            MountStyle::Polaroid => [b, b, b, b * 3.4],
            // La déchirure de l'image passe à l'intérieur de cette place.
            MountStyle::Torn => [b * 0.6; 4],
        };
        Box2::new(area.x0 + l, area.y0 + t, area.x1 - r, area.y1 - d)
    }

    /// Partie montrée d'une image de `w` × `h` : gauche, haut, droite, bas, entre 0 et 1.
    pub fn part(&self, window: Box2, w: f32, h: f32) -> [f32; 4] {
        let k = (window.w() / w).max(window.h() / h) * sane(self.zoom, 1.0, 20.0, 1.0);
        let (pw, ph) = ((window.w() / (w * k)).min(1.0), (window.h() / (h * k)).min(1.0));
        let x = (1.0 - pw) * (sane(self.x, -1.0, 1.0, 0.0) + 1.0) / 2.0;
        let y = (1.0 - ph) * (sane(self.y, -1.0, 1.0, 0.0) + 1.0) / 2.0;
        [x, y, x + pw, y + ph]
    }

    /// Feuille derrière l'image.
    pub fn sheet(&self, area: Box2) -> Option<Path> {
        match self.style {
            MountStyle::Full => None,
            MountStyle::Border | MountStyle::Polaroid => polygon(&area.corners()),
            MountStyle::Torn => torn(area, self.rim(area) * 0.55, 1),
        }
    }

    /// Bord irrégulier de l'image elle-même.
    pub fn edge(&self, area: Box2) -> Option<Path> {
        let b = self.rim(area);
        (self.style == MountStyle::Torn && b > 0.5).then(|| torn(area.grow(-b * 0.75), b * 0.6, 2)).flatten()
    }

    pub fn strip(&self, area: Box2) -> Option<Path> {
        let w = area.w().min(area.h()) * 0.34;
        let at = Transform::from_rotate(-4.0).post_translate(area.center().0, area.y0 + w * 0.03);
        self.tape.then(|| tape(w, w * 0.27)).flatten()?.transform(at)
    }
}

/// Hasard lissé entre 0 et 1, le long d'un bord.
fn noise(seed: u32, x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let at = |k: i32| crate::scene::rnd(seed, k as u32, 77);
    let (a, b) = (at(i as i32), at(i as i32 + 1));
    a + (b - a) * f * f * (3.0 - 2.0 * f)
}

/// Rectangle aux bords déchirés, qui rentrent d'au plus `depth`.
pub fn torn(area: Box2, depth: f32, seed: u32) -> Option<Path> {
    let depth = depth.min(area.w().min(area.h()) * 0.3);
    if depth <= 0.2 {
        return polygon(&area.corners());
    }
    let c = area.corners();
    let mut pts = Vec::new();
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
        let (dx, dy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let seed = seed.wrapping_mul(31).wrapping_add(i as u32);
        let n = ((len / (depth * 0.3)) as usize).clamp(8, 1200);
        for k in 0..n {
            let s = depth * 0.5 + (len - depth) * k as f32 / (n - 1) as f32;
            // De grandes vagues, des dents, puis les fibres.
            let q = s / depth;
            let v = 0.45 * noise(seed, q / 9.0) + 0.35 * noise(seed + 100, q / 2.2) + 0.2 * noise(seed + 200, q / 0.55);
            let v = v * depth;
            // Le côté intérieur est à droite quand on tourne dans ce sens.
            pts.push((a.0 + dx * s - dy * v, a.1 + dy * s + dx * v));
        }
    }
    polygon(&pts)
}

/// Morceau de scotch, coupé en dents de scie aux deux bouts.
pub fn tape(w: f32, h: f32) -> Option<Path> {
    let (x, y) = (w / 2.0, h / 2.0);
    let n = 5;
    let tooth = (h / n as f32 * 0.6).min(w * 0.1);
    let side = |s: f32| (0..=2 * n).map(move |i| {
        let v = -y + h * i as f32 / (2 * n) as f32;
        (s * (x - if i % 2 == 0 { tooth } else { 0.0 }), s * v)
    });
    polygon(&side(1.0).chain(side(-1.0)).collect::<Vec<_>>())
}

/// Trait de surligneur qui couvre `area`, tracé jusqu'à la part `part` : bords un peu tremblés, bout penché.
pub fn mark(area: Box2, part: f32, seed: u32) -> Option<Path> {
    let (h, w) = (area.h(), area.w() * part.clamp(0.0, 1.0));
    if w < 0.5 || h < 0.5 {
        return None;
    }
    // Le tremblement dépend de l'endroit, pas de l'avancée : le trait déjà posé ne bouge plus.
    let n = ((w / (h * 0.25)) as usize).clamp(2, 400);
    let wave = |seed: u32, x: f32| (noise(seed, x / (h * 1.7)) - 0.5) * h * 0.09;
    let lean = h * 0.12;
    let row = |k: usize, seed: u32, shift: f32, y: f32| {
        let x = w * k as f32 / n as f32;
        (area.x0 + (x + shift).clamp(0.0, area.w()), y + wave(seed, x))
    };
    let top = (0..=n).map(|k| row(k, seed, lean, area.y0 + h * 0.05));
    let bottom = (0..=n).rev().map(|k| row(k, seed + 50, 0.0, area.y1 - h * 0.05));
    polygon(&top.chain(bottom).collect::<Vec<_>>())
}
