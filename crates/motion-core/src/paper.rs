//! Papier : cadres de photos, bords déchirés, scotch et coup de pinceau.

use crate::Within;
use crate::geom::{Box2, polygon};
use crate::model::Color;
use crate::scene::rnd;
use serde::{Deserialize, Serialize};
use tiny_skia::{Path, PathBuilder, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MountStyle {
    Full,
    Border,
    Polaroid,
    Torn,
    Brush,
}

impl MountStyle {
    pub const ALL: [(MountStyle, &'static str); 5] = [
        (MountStyle::Full, "Plein"),
        (MountStyle::Border, "Bord blanc"),
        (MountStyle::Polaroid, "Polaroid"),
        (MountStyle::Torn, "Papier déchiré"),
        (MountStyle::Brush, "Coup de pinceau"),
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
    if v.is_finite() { v.within(lo, hi) } else { or }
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
            MountStyle::Full | MountStyle::Brush => [0.0; 4],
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
            MountStyle::Full | MountStyle::Brush => None,
            MountStyle::Border | MountStyle::Polaroid => polygon(&area.corners()),
            MountStyle::Torn => torn(area, self.rim(area) * 0.55, 1),
        }
    }

    /// Bord irrégulier de l'image elle-même. `part` : ce que le pinceau a déjà peint.
    pub fn edge(&self, area: Box2, part: f32) -> Option<Path> {
        if self.style == MountStyle::Brush {
            return brush(area, part, 5);
        }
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
pub(crate) fn noise(seed: u32, x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let at = |k: i32| rnd(seed, k as u32, 77);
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

/// Ce qu'un gros pinceau sec laisse voir de `area`, en quatre passages. Les poils s'arrêtent où ils veulent.
pub fn brush(area: Box2, part: f32, seed: u32) -> Option<Path> {
    const PASSES: usize = 4;
    const HAIRS: u32 = 190;
    // Dessiné une fois pour toutes dans un carré de côté 2, puis étiré : le geste suit la forme de la photo.
    let (half, long) = (0.63f32, 0.86f32);
    let (s, c) = (-0.56f32).sin_cos();
    let (cx, cy) = area.center();
    let at = |u: f32, v: f32| {
        let q = (u * c - v * s, u * s + v * c);
        (cx + q.0.clamp(-1.0, 1.0) * area.w() / 2.0, cy + q.1.clamp(-1.0, 1.0) * area.h() / 2.0)
    };
    let mut b = PathBuilder::new();
    let mut hair = |u0: f32, u1: f32, v: f32, t: f32| {
        if u1 - u0 < 1e-3 {
            return;
        }
        let p = [at(u0, v - t), at(u1, v - t), at(u1, v + t), at(u0, v + t)];
        b.move_to(p[0].0, p[0].1);
        p[1..].iter().for_each(|p| b.line_to(p.0, p.1));
        b.close();
    };
    let done = |v: f32| {
        // Un passage après l'autre, chacun dans l'autre sens.
        let row = ((v / half + 1.0) / 2.0 * PASSES as f32).within(0.0, PASSES as f32 - 0.01);
        let pass = row as usize;
        let p = (part * (PASSES as f32 + 0.6) - pass as f32) / 1.6;
        (crate::Ease::Smooth.apply(p.clamp(0.0, 1.0)), pass % 2 == 1)
    };
    for i in 0..HAIRS {
        let r = |j| rnd(seed, i, j);
        let v = ((i as f32 + r(0)) / HAIRS as f32 * 2.0 - 1.0) * half;
        let e = (v / half).abs();
        let reach = long * (1.0 - 0.3 * e.powf(1.7));
        // Des mèches entières débordent ou s'arrêtent court ; chaque poil y ajoute un peu.
        let end = |k: u32| (noise(seed + k, v * 17.0) - 0.42) * 0.36 * (0.55 + e) + (r(3 + k) - 0.5) * 0.12;
        let (u0, u1) = (-reach - end(1), reach + end(2));
        let (p, back) = done(v);
        let p = ((p * 1.16 - r(7) * 0.16).clamp(0.0, 1.0)) * (u1 - u0);
        let thick = half / HAIRS as f32 * (1.5 + 2.0 * r(8) * (1.0 - e));
        if back { hair(u1 - p, u1, v, thick) } else { hair(u0, u0 + p, v, thick) }
        // Les dernières gouttes, plus loin que le poil.
        if p >= u1 - u0 && r(9) > 0.45 {
            let (gap, len) = (0.015 + 0.07 * r(10), 0.01 + 0.07 * r(11));
            let t = thick * (0.3 + 0.5 * r(12));
            if r(13) > 0.4 { hair(u1 + gap, u1 + gap + len, v, t) } else { hair(u0 - gap - len, u0 - gap, v, t) }
        }
    }
    b.finish()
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
        (area.x0 + (x + shift).within(0.0, area.w()), y + wave(seed, x))
    };
    let top = (0..=n).map(|k| row(k, seed, lean, area.y0 + h * 0.05));
    let bottom = (0..=n).rev().map(|k| row(k, seed + 50, 0.0, area.y1 - h * 0.05));
    polygon(&top.chain(bottom).collect::<Vec<_>>())
}
