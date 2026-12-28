//! Projection : transforme le plan d'un calque (éventuellement incliné en 3D) vers l'image.

use tiny_skia::{Path, PathBuilder, PathSegment, Transform};

/// Transformation affine 3D, en colonnes : x, y, z puis translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3 {
    pub x: [f32; 3],
    pub y: [f32; 3],
    pub z: [f32; 3],
    pub t: [f32; 3],
}

impl M3 {
    pub const ID: M3 =
        M3 { x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0], t: [0.0; 3] };

    pub fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let v = self.apply_dir(p);
        [v[0] + self.t[0], v[1] + self.t[1], v[2] + self.t[2]]
    }

    fn apply_dir(&self, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| self.x[i] * p[0] + self.y[i] * p[1] + self.z[i] * p[2])
    }

    /// `self` appliqué après `o`.
    pub fn after(&self, o: &M3) -> M3 {
        M3 {
            x: self.apply_dir(o.x),
            y: self.apply_dir(o.y),
            z: self.apply_dir(o.z),
            t: self.apply(o.t),
        }
    }

    pub fn translate(x: f32, y: f32, z: f32) -> M3 {
        M3 { t: [x, y, z], ..M3::ID }
    }

    pub fn scale(x: f32, y: f32) -> M3 {
        M3 { x: [x, 0.0, 0.0], y: [0.0, y, 0.0], ..M3::ID }
    }

    /// Bascule (x), pivot (y) puis rotation dans le plan (z), en degrés.
    pub fn rotate(rx: f32, ry: f32, rz: f32) -> M3 {
        let mut m = M3::ID;
        if rx != 0.0 {
            let (s, c) = rx.to_radians().sin_cos();
            m = M3 { y: [0.0, c, s], z: [0.0, -s, c], ..M3::ID }.after(&m);
        }
        if ry != 0.0 {
            let (s, c) = ry.to_radians().sin_cos();
            m = M3 { x: [c, 0.0, -s], z: [s, 0.0, c], ..M3::ID }.after(&m);
        }
        if rz != 0.0 {
            let (s, c) = rz.to_radians().sin_cos();
            m = M3 { x: [c, s, 0.0], y: [-s, c, 0.0], ..M3::ID }.after(&m);
        }
        m
    }
}

/// Homographie : plan du calque vers pixels de l'image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proj(pub [f32; 9]);

/// Distance minimale à la caméra : évite les divisions par zéro d'un plan qui la traverse.
const NEAR: f32 = 0.05;

impl Proj {
    /// `m` place le calque autour de son ancre, `focal` règle la force de la perspective,
    /// puis on multiplie par `k` et on décale de (`px`, `py`) en pixels de sortie.
    pub fn new(m: &M3, depth: f32, focal: f32, k: f32, px: f32, py: f32) -> Proj {
        let o = m.apply([0.0, 0.0, depth]);
        let f = 1.0 / focal;
        let row = |a: [f32; 3], p: f32, i: usize| -> f32 { k * a[i] + p * a[2] * f };
        Proj([
            row(m.x, px, 0),
            row(m.y, px, 0),
            k * o[0] + px * (1.0 + o[2] * f),
            row(m.x, py, 1),
            row(m.y, py, 1),
            k * o[1] + py * (1.0 + o[2] * f),
            m.x[2] * f,
            m.y[2] * f,
            1.0 + o[2] * f,
        ])
    }

    pub fn map(&self, x: f32, y: f32) -> (f32, f32) {
        let h = &self.0;
        let w = (h[6] * x + h[7] * y + h[8]).max(NEAR);
        ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w)
    }

    /// Transformation affine équivalente, s'il n'y a pas de perspective.
    pub fn affine(&self) -> Option<Transform> {
        let h = &self.0;
        // Négligeable sur l'étendue d'un calque, même très grand.
        if h[6].abs() > 1e-7 || h[7].abs() > 1e-7 {
            return None;
        }
        let w = h[8].max(NEAR);
        Some(Transform::from_row(h[0] / w, h[3] / w, h[1] / w, h[4] / w, h[2] / w, h[5] / w))
    }

    /// Meilleure approximation affine autour d'un point (utile pour les dégradés).
    pub fn affine_near(&self, x: f32, y: f32) -> Transform {
        if let Some(t) = self.affine() {
            return t;
        }
        let h = &self.0;
        let w = (h[6] * x + h[7] * y + h[8]).max(NEAR);
        let (u, v) = self.map(x, y);
        let a = (h[0] - u * h[6]) / w;
        let b = (h[1] - u * h[7]) / w;
        let c = (h[3] - v * h[6]) / w;
        let d = (h[4] - v * h[7]) / w;
        Transform::from_row(a, c, b, d, u - a * x - b * y, v - c * x - d * y)
    }

    /// Échelle moyenne autour d'un point, en pixels de sortie par unité.
    pub fn scale_near(&self, x: f32, y: f32) -> f32 {
        let t = self.affine_near(x, y);
        (t.sx * t.sy - t.kx * t.ky).abs().sqrt()
    }

    /// La même vue, sur une image `k` fois plus grande.
    pub fn scaled(&self, k: f32) -> Proj {
        let h = self.0;
        Proj([h[0] * k, h[1] * k, h[2] * k, h[3] * k, h[4] * k, h[5] * k, h[6], h[7], h[8]])
    }

    pub fn shifted(&self, dx: f32, dy: f32) -> Proj {
        let h = self.0;
        Proj([
            h[0] + dx * h[6],
            h[1] + dx * h[7],
            h[2] + dx * h[8],
            h[3] + dy * h[6],
            h[4] + dy * h[7],
            h[5] + dy * h[8],
            h[6],
            h[7],
            h[8],
        ])
    }

    pub fn inverse(&self) -> Option<Proj> {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let k = 1.0 / det;
        let m = [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ];
        Some(Proj(m.map(|v| v * k)))
    }

    /// Ce point est-il devant la caméra ?
    pub fn faces(&self, x: f32, y: f32) -> bool {
        self.0[6] * x + self.0[7] * y + self.0[8] > NEAR
    }

    /// Un inverse : point du plan sous un pixel. Rien si le regard ne rencontre le plan que dans son dos.
    pub fn ahead(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let w = self.0[6] * x + self.0[7] * y + self.0[8];
        (w > 1e-6 && w <= 1.0 / NEAR).then(|| Proj::unmap(self, x, y))
    }

    /// Ce polygone vu par la caméra. Ce qui est derrière elle est coupé.
    pub fn poly(&self, pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
        if pts.iter().all(|p| self.faces(p.0, p.1)) {
            return pts.iter().map(|p| self.map(p.0, p.1)).collect();
        }
        let far = |p: (f32, f32)| self.0[6] * p.0 + self.0[7] * p.1 + self.0[8] - NEAR;
        let mut out = Vec::with_capacity(pts.len() + 2);
        for (i, &b) in pts.iter().enumerate() {
            let a = pts[(i + pts.len() - 1) % pts.len()];
            let (u, v) = (far(a), far(b));
            if (u > 0.0) != (v > 0.0) {
                let k = u / (u - v);
                out.push(self.map(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
            }
            if v > 0.0 {
                out.push(self.map(b.0, b.1));
            }
        }
        out
    }

    /// Point du calque qui se trouve sous un pixel (sans la borne de sécurité de `map`).
    pub fn unmap(inv: &Proj, x: f32, y: f32) -> (f32, f32) {
        let h = &inv.0;
        let w = h[6] * x + h[7] * y + h[8];
        let w = if w.abs() < 1e-9 { 1e-9 } else { w };
        ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w)
    }

    pub fn path(&self, p: &Path) -> Option<Path> {
        if let Some(t) = self.affine() {
            return p.clone().transform(t);
        }
        let mut b = PathBuilder::with_capacity(p.len(), p.points().len());
        if !p.points().iter().all(|q| self.faces(q.x, q.y)) {
            for line in flat(p) {
                for (i, q) in self.poly(&line).into_iter().enumerate() {
                    if i == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
                }
                b.close();
            }
            return b.finish();
        }
        for s in p.segments() {
            match s {
                PathSegment::MoveTo(a) => {
                    let a = self.map(a.x, a.y);
                    b.move_to(a.0, a.1);
                }
                PathSegment::LineTo(a) => {
                    let a = self.map(a.x, a.y);
                    b.line_to(a.0, a.1);
                }
                PathSegment::QuadTo(a, c) => {
                    let (a, c) = (self.map(a.x, a.y), self.map(c.x, c.y));
                    b.quad_to(a.0, a.1, c.0, c.1);
                }
                PathSegment::CubicTo(a, c, d) => {
                    let (a, c, d) = (self.map(a.x, a.y), self.map(c.x, c.y), self.map(d.x, d.y));
                    b.cubic_to(a.0, a.1, c.0, c.1, d.0, d.1);
                }
                PathSegment::Close => b.close(),
            }
        }
        b.finish()
    }
}

/// Rectangle en coordonnées flottantes : x0, y0, x1, y1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Box2 {
    pub const EMPTY: Box2 = Box2 { x0: f32::MAX, y0: f32::MAX, x1: f32::MIN, y1: f32::MIN };

    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Box2 {
        Box2 { x0, y0, x1, y1 }
    }
    pub fn centered(w: f32, h: f32) -> Box2 {
        Box2::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0)
    }
    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    pub fn center(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn add(&mut self, x: f32, y: f32) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    pub fn union(&self, o: &Box2) -> Box2 {
        Box2::new(self.x0.min(o.x0), self.y0.min(o.y0), self.x1.max(o.x1), self.y1.max(o.y1))
    }
    pub fn grow(&self, d: f32) -> Box2 {
        Box2::new(self.x0 - d, self.y0 - d, self.x1 + d, self.y1 + d)
    }
    pub fn moved(&self, dx: f32, dy: f32) -> Box2 {
        Box2::new(self.x0 + dx, self.y0 + dy, self.x1 + dx, self.y1 + dy)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
    pub fn corners(&self) -> [(f32, f32); 4] {
        [(self.x0, self.y0), (self.x1, self.y0), (self.x1, self.y1), (self.x0, self.y1)]
    }
    pub fn mapped(&self, p: &Proj) -> Box2 {
        let mut b = Box2::EMPTY;
        for q in p.poly(&self.corners()) {
            b.add(q.0, q.1);
        }
        b
    }
    pub fn of_path(p: &Path) -> Box2 {
        let r = p.bounds();
        Box2::new(r.left(), r.top(), r.right(), r.bottom())
    }
}

pub fn polygon(pts: &[(f32, f32)]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(p.0, p.1);
        } else {
            b.line_to(p.0, p.1);
        }
    }
    b.close();
    b.finish()
}

/// Chaque contour d'un chemin, aplati en points. Un contour fermé finit où il commence.
fn flat(path: &Path) -> Vec<Vec<(f32, f32)>> {
    const N: usize = 12;
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    for s in path.segments() {
        if let PathSegment::MoveTo(p) = s {
            out.push(vec![(p.x, p.y)]);
            continue;
        }
        let Some(line) = out.last_mut() else { continue };
        let Some(&a) = line.last() else { continue };
        let steps = (1..=N).map(|i| i as f32 / N as f32);
        match s {
            PathSegment::MoveTo(_) => {}
            PathSegment::LineTo(p) => line.push((p.x, p.y)),
            PathSegment::QuadTo(c, p) => line.extend(steps.map(|t| {
                let u = 1.0 - t;
                (u * u * a.0 + 2.0 * u * t * c.x + t * t * p.x, u * u * a.1 + 2.0 * u * t * c.y + t * t * p.y)
            })),
            PathSegment::CubicTo(c, d, p) => line.extend(steps.map(|t| {
                let u = 1.0 - t;
                let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                (k0 * a.0 + k1 * c.x + k2 * d.x + k3 * p.x, k0 * a.1 + k1 * c.y + k2 * d.y + k3 * p.y)
            })),
            PathSegment::Close => line.push(line[0]),
        }
    }
    out
}

fn measure(line: &[(f32, f32)]) -> f32 {
    line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// Longueur de tous les contours mis bout à bout.
pub fn length(path: &Path) -> f32 {
    flat(path).iter().map(|l| measure(l)).sum()
}

/// Garde la portion initiale `part` (0..1) de chaque contour, pour l'effet de tracé.
pub fn trim(path: &Path, part: f32) -> Option<Path> {
    let mut out = PathBuilder::new();
    for line in flat(path) {
        let mut left = measure(&line) * part.clamp(0.0, 1.0);
        if left <= 0.0 {
            continue;
        }
        out.move_to(line[0].0, line[0].1);
        for w in line.windows(2) {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let l = dx.hypot(dy);
            if l >= left {
                let k = left / l.max(1e-6);
                out.line_to(w[0].0 + dx * k, w[0].1 + dy * k);
                break;
            }
            out.line_to(w[1].0, w[1].1);
            left -= l;
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{a:?} != {b:?}");
    }

    #[test]
    fn flat_layers_are_affine() {
        let m = M3::rotate(0.0, 0.0, 90.0);
        let p = Proj::new(&m, 0.0, 2000.0, 2.0, 100.0, 50.0);
        assert!(p.affine().is_some());
        close(p.map(10.0, 0.0), (100.0, 70.0));
    }

    #[test]
    fn tilted_layer_keeps_its_anchor_and_shrinks_with_distance() {
        let m = M3::rotate(0.0, 50.0, 0.0);
        let p = Proj::new(&m, 0.0, 1000.0, 1.0, 300.0, 200.0);
        assert!(p.affine().is_none());
        close(p.map(0.0, 0.0), (300.0, 200.0));
        let left = p.map(-100.0, 0.0).0 - 300.0;
        let right = p.map(100.0, 0.0).0 - 300.0;
        assert!((left.abs() - right.abs()).abs() > 1.0, "la perspective doit se voir");
    }

    #[test]
    fn inverse_finds_the_point_under_a_pixel() {
        let m = M3::rotate(30.0, -40.0, 15.0).after(&M3::scale(1.5, 0.7));
        let p = Proj::new(&m, 0.0, 1500.0, 2.0, 640.0, 360.0);
        let inv = p.inverse().unwrap();
        for pt in [(0.0, 0.0), (120.0, -80.0), (-200.0, 60.0)] {
            let q = p.map(pt.0, pt.1);
            close(Proj::unmap(&inv, q.0, q.1), pt);
        }
    }

    #[test]
    fn trimming_a_line_keeps_the_first_part() {
        let mut b = PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.line_to(100.0, 0.0);
        let p = trim(&b.finish().unwrap(), 0.25).unwrap();
        assert!((p.bounds().right() - 25.0).abs() < 0.01);
        assert!(trim(&p, 0.0).is_none());
    }
}
