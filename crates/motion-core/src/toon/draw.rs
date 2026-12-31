//! Le dessin du personnage, dans une pose donnée.

use super::pose::{ARM, Face, HIP, LEG, Pose, SHOULDER};
use super::{Dab, Eyes, Hair, Held, Looks, Outfit, ToonProps};
use crate::model::Color;
use tiny_skia::{LineCap, LineJoin, Path, PathBuilder, Stroke, Transform};

type Pt = [f32; 2];

/// Le sol, dans le plan du calque.
pub const GROUND: f32 = 410.0;
const INK: Color = Color { r: 0x17, g: 0x13, b: 0x1C, a: 255 };
/// Épaisseur du contour.
const LINE: f32 = 8.0;
const RX: f32 = 150.0;
const RY: f32 = 156.0;

struct Pen {
    out: Vec<Dab>,
    m: Transform,
}

impl Pen {
    fn put(&mut self, path: Option<Path>, color: Color) {
        if let Some(path) = path.and_then(|p| p.transform(self.m)) {
            self.out.push(Dab { path, color });
        }
    }

    fn line(&mut self, path: &Option<Path>, width: f32, color: Color) {
        let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        self.put(path.as_ref().and_then(|p| p.stroke(&s, 4.0)), color);
    }

    /// Forme pleine, cernée de noir.
    fn shape(&mut self, path: Option<Path>, color: Color) {
        self.line(&path, LINE * 2.0, INK);
        self.put(path, color);
    }

    fn with(&mut self, m: Transform, f: impl FnOnce(&mut Pen)) {
        let old = self.m;
        self.m = old.pre_concat(m);
        f(self);
        self.m = old;
    }
}

fn poly(pts: &[Pt]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { b.move_to(p[0], p[1]) } else { b.line_to(p[0], p[1]) }
    }
    b.close();
    b.finish()
}

/// Courbe fermée et douce qui passe par ces points.
fn blob(pts: &[Pt]) -> Option<Path> {
    let n = pts.len();
    let mut b = PathBuilder::new();
    b.move_to(pts[0][0], pts[0][1]);
    for i in 0..n {
        let [p, q, r, s] = [pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n], pts[(i + 2) % n]];
        b.cubic_to(q[0] + (r[0] - p[0]) / 6.0, q[1] + (r[1] - p[1]) / 6.0, r[0] - (s[0] - q[0]) / 6.0, r[1] - (s[1] - q[1]) / 6.0, r[0], r[1]);
    }
    b.close();
    b.finish()
}

fn oval(x: f32, y: f32, rx: f32, ry: f32) -> Option<Path> {
    PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(x - rx, y - ry, x + rx, y + ry)?)
}

fn arc(a: Pt, c: Pt, b: Pt) -> Option<Path> {
    let mut p = PathBuilder::new();
    p.move_to(a[0], a[1]);
    p.quad_to(c[0], c[1], b[0], b[1]);
    p.finish()
}

fn seg(a: Pt, b: Pt) -> Option<Path> {
    arc(a, mid(a, b), b)
}

fn mid(a: Pt, b: Pt) -> Pt {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn lerp(a: Pt, b: Pt, k: f32) -> Pt {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
}

fn at(m: &Transform, p: Pt) -> Pt {
    [m.sx * p[0] + m.kx * p[1] + m.tx, m.ky * p[0] + m.sy * p[1] + m.ty]
}

/// Un membre de longueur `long`, de `a` vers `b`. `bend` : de quel côté il plie. Rend son bout, et de quoi tracer sa courbe.
struct Limb {
    a: Pt,
    c: Pt,
    b: Pt,
}

impl Limb {
    fn new(a: Pt, b: Pt, long: f32, bend: f32) -> Limb {
        let d = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
        // Trop loin, la main s'arrête au bout du bras.
        let b = if d > long * 0.995 { lerp(a, b, long * 0.995 / d) } else { b };
        let (dx, dy) = ((b[0] - a[0]) / d.min(long), (b[1] - a[1]) / d.min(long));
        let h = (long * long - d.min(long).powi(2)).max(0.0).sqrt() / 2.0 * bend;
        let m = mid(a, b);
        let elbow = [m[0] + dy * h, m[1] - dx * h];
        Limb { a, c: [2.0 * elbow[0] - m[0], 2.0 * elbow[1] - m[1]], b }
    }

    fn path(&self) -> Option<Path> {
        arc(self.a, self.c, self.b)
    }

    /// Le début du membre, jusqu'à la part `k`.
    fn part(&self, k: f32) -> Option<Path> {
        let (p, q) = (lerp(self.a, self.c, k), lerp(self.c, self.b, k));
        arc(self.a, p, lerp(p, q, k))
    }

    /// Le coude, ou le genou.
    fn mid(&self) -> Pt {
        lerp(mid(self.a, self.b), self.c, 0.5)
    }

    /// Direction au bout, en degrés.
    fn end(&self) -> f32 {
        let (dx, dy) = (self.b[0] - self.c[0], self.b[1] - self.c[1]);
        if dx.hypot(dy) < 1.0 { 90.0 } else { dy.atan2(dx).to_degrees() }
    }
}

/// Une main : la paume, quatre doigts, le pouce. `side` : 1 à droite de l'image.
fn hand(p: &mut Pen, at: Pt, angle: f32, fingers: f32, side: f32, skin: Color) {
    let spread = 0.35 + 0.65 * fingers.min(1.0);
    let point = (fingers - 1.0).clamp(0.0, 1.0);
    let mut lines = Vec::new();
    for (i, a) in [-27.0f32, -9.0, 9.0, 27.0].iter().enumerate() {
        let index = if side > 0.0 { i == 0 } else { i == 3 };
        let long = [40.0, 47.0, 47.0, 40.0][i] * (0.86 + 0.14 * spread);
        let long = if index { long + 16.0 * point } else { long * (1.0 - 0.5 * point) };
        let a = (a * spread * if index { 1.0 - point } else { 1.0 - 0.4 * point }).to_radians();
        lines.push(seg([a.cos() * 18.0, a.sin() * 24.0], [a.cos() * long, a.sin() * long * 1.05]));
    }
    let t = (-side * (38.0 + 34.0 * spread)).to_radians();
    lines.push(seg([4.0, -side * 6.0], [6.0 + t.cos() * 30.0, t.sin() * 34.0]));
    let palm = oval(17.0, 0.0, 19.0, 18.0);
    p.with(Transform::from_rotate(angle).post_translate(at[0], at[1]), |p| {
        for l in &lines {
            p.line(l, 13.0 + LINE * 2.0, INK);
        }
        p.shape(palm, skin);
        for l in &lines {
            p.line(l, 13.0, skin);
        }
    });
}

fn darker(c: Color) -> Color {
    c.shade(0.82)
}

/// Point de l'ovale de la tête, à cet angle : 0 à droite, -90 en haut. `g` : plus loin du bord.
fn rim(deg: f32, g: f32) -> Pt {
    let (s, c) = deg.to_radians().sin_cos();
    [c * (RX + g), s * (RY + g)]
}

/// Cheveux posés sur le crâne : le haut de la tête, et la ligne du front.
fn scalp(from: f32, g: f32, front: &[Pt]) -> Option<Path> {
    let mut v: Vec<Pt> = (0..=40).map(|i| rim(-180.0 - from + (180.0 + 2.0 * from) * i as f32 / 40.0, g)).collect();
    v.extend(front);
    poly(&v)
}

/// Contour en boucles, comme des cheveux bouclés.
fn curls(c: Pt, (rx, ry): Pt2, n: usize, bump: f32, from: f32, to: f32) -> Option<Path> {
    let at = |i: usize| {
        let a = (from + (to - from) * i as f32 / n as f32).to_radians();
        [c[0] + a.cos() * rx, c[1] + a.sin() * ry]
    };
    let mut b = PathBuilder::new();
    b.move_to(at(0)[0], at(0)[1]);
    for i in 0..n {
        let (p, q) = (at(i), at(i + 1));
        let m = mid(p, q);
        let (dx, dy) = (m[0] - c[0], m[1] - c[1]);
        let d = dx.hypot(dy).max(1.0);
        b.quad_to(m[0] + dx / d * bump * 2.0, m[1] + dy / d * bump * 2.0, q[0], q[1]);
    }
    b.close();
    b.finish()
}

type Pt2 = (f32, f32);

impl Looks {
    fn trousers(&self) -> bool {
        matches!(self.outfit, Outfit::Shirt | Outfit::Suit)
    }

    /// Une cravate qui se voit sur la veste.
    fn tie(&self) -> Color {
        if self.outfit == Outfit::Suit && self.low.r > 150 { Color::hex(0x1F4FA8) } else { Color::hex(0xC8303C) }
    }
}

/// Cheveux derrière la tête.
fn hair_back(p: &mut Pen, l: &Looks, sway: f32) {
    let c = l.hair_color;
    match l.hair {
        Hair::Afro => p.shape(curls([0.0, -46.0], (208.0, 192.0), 17, 13.0, 0.0, 360.0), c),
        Hair::Curly => p.shape(curls([0.0, -30.0], (166.0, 156.0), 13, 15.0, 0.0, 360.0), c),
        Hair::Long => p.shape(blob(&[[-150.0, -60.0], [0.0, -164.0], [150.0, -60.0], [172.0 + sway * 0.4, 90.0], [158.0 + sway, 232.0], [92.0 + sway, 246.0], [0.0, 160.0], [-92.0 + sway, 246.0], [-158.0 + sway, 232.0], [-172.0 + sway * 0.4, 90.0]]), c),
        Hair::Bob => p.shape(blob(&[[-150.0, -70.0], [0.0, -168.0], [150.0, -70.0], [176.0, 40.0], [170.0 + sway * 0.6, 142.0], [96.0 + sway * 0.6, 158.0], [0.0, 120.0], [-96.0 + sway * 0.6, 158.0], [-170.0 + sway * 0.6, 142.0], [-176.0, 40.0]]), c),
        Hair::Tail => p.shape(blob(&[[60.0, -130.0], [150.0, -118.0], [204.0, -20.0], [206.0 + sway, 110.0], [172.0 + sway * 1.3, 196.0], [150.0 + sway, 100.0], [140.0, 10.0]]), c),
        Hair::Bun => p.shape(curls([-6.0, -204.0], (58.0, 52.0), 9, 7.0, 0.0, 360.0), c),
        _ => {}
    }
}

/// Une tresse qui pend, avec ses nœuds et sa perle.
fn braid(p: &mut Pen, top: Pt, long: f32, sway: f32, c: Color, bead: Color) {
    let end = [top[0] + sway, top[1] + long];
    let l = Limb { a: top, c: [top[0], top[1] + long * 0.6], b: end };
    p.line(&l.path(), 23.0 + LINE * 2.0, INK);
    p.line(&l.path(), 23.0, c);
    let n = (long / 21.0) as usize;
    for i in 1..n {
        let k = i as f32 / n as f32;
        let (a, b) = (lerp(l.a, l.c, k), lerp(l.c, l.b, k));
        let q = lerp(a, b, k);
        p.line(&arc([q[0] - 9.0, q[1] - 6.0], [q[0], q[1] + 5.0], [q[0] + 9.0, q[1] - 6.0]), 3.5, INK);
    }
    p.shape(oval(end[0], end[1] + 4.0, 12.0, 12.0), bead);
}

fn hair_front(p: &mut Pen, l: &Looks, main: Color, turn: f32, sway: f32) {
    let c = l.hair_color;
    let s = turn * 16.0;
    match l.hair {
        Hair::Bald => p.line(&arc([-70.0 - s, -112.0], [-34.0 - s, -140.0], [8.0 - s, -140.0]), 9.0, l.skin.shade(1.22)),
        Hair::Short => {
            p.shape(scalp(-14.0, 9.0, &[[128.0 + s * 0.4, -52.0], [112.0 + s, -88.0], [40.0 + s, -100.0], [-40.0 + s, -100.0], [-112.0 + s, -88.0], [-128.0 + s * 0.4, -52.0]]), c);
        }
        Hair::Afro | Hair::Curly => {
            let mut v: Vec<Pt> = (0..=24).map(|i| rim(-166.0 + 152.0 * i as f32 / 24.0, 11.0)).collect();
            v.extend([[118.0 + s, -72.0], [70.0 + s, -98.0], [26.0 + s, -92.0], [-20.0 + s, -104.0], [-66.0 + s, -92.0], [-116.0 + s, -72.0]]);
            // Sans contour en haut : la masse de derrière continue.
            p.put(poly(&v), c);
            for w in v[24..].windows(2) {
                p.line(&seg(w[0], w[1]), LINE, INK);
            }
        }
        Hair::Braids => {
            p.shape(scalp(4.0, 9.0, &[[140.0, 4.0], [122.0 + s, -62.0], [64.0 + s, -98.0], [s, -112.0], [-64.0 + s, -98.0], [-122.0 + s, -62.0], [-140.0, 4.0]]), c);
            for x in [-78.0, -40.0, 0.0, 40.0, 78.0] {
                p.line(&arc([x * 1.05 + s, -108.0 + x.abs() * 0.18], [x * 0.8 + s * 0.6, -136.0], [x * 0.45, -159.0 + x.abs() * 0.05]), 3.5, c.shade(2.2));
            }
            for (x, y, long) in [(-158.0, 2.0, 172.0), (-139.0, 22.0, 196.0), (158.0, 2.0, 172.0), (139.0, 22.0, 196.0)] {
                braid(p, [x, y], long, sway * 1.25 + x * 0.05, c, main);
            }
        }
        Hair::Bun | Hair::Tail => p.shape(scalp(2.0, 8.0, &[[138.0, -8.0], [120.0 + s, -66.0], [56.0 + s, -104.0], [-14.0 + s, -112.0], [-78.0 + s, -96.0], [-124.0 + s, -58.0], [-138.0, -8.0]]), c),
        Hair::Long => {
            // La raie sur le côté, et une longue mèche de chaque côté du visage.
            p.shape(blob(&[[-34.0 + s, -152.0], [-104.0 + s, -124.0], [-160.0, -46.0], [-172.0 + sway * 0.5, 60.0], [-162.0 + sway, 158.0], [-138.0 + sway * 0.8, 96.0], [-128.0 + s * 0.5, -10.0], [-84.0 + s, -84.0]]), c);
            p.shape(blob(&[[-44.0 + s, -156.0], [52.0 + s, -160.0], [142.0, -88.0], [170.0, 6.0], [168.0 + sway * 0.6, 100.0], [156.0 + sway, 164.0], [138.0 + sway * 0.7, 84.0], [126.0 + s * 0.5, -22.0], [56.0 + s, -92.0]]), c);
            p.line(&arc([30.0 + s, -128.0], [92.0 + s, -118.0], [126.0, -66.0]), 6.0, c.shade(2.0));
        }
        Hair::Bob => {
            p.shape(scalp(16.0, 12.0, &[[150.0, 78.0], [128.0 + s * 0.5, 40.0], [124.0 + s, -58.0], [64.0 + s, -66.0], [s, -68.0], [-64.0 + s, -66.0], [-124.0 + s, -58.0], [-128.0 + s * 0.5, 40.0], [-150.0, 78.0]]), c);
            p.line(&arc([-92.0 + s * 0.5, -116.0], [-40.0 + s * 0.5, -140.0], [24.0 + s * 0.5, -136.0]), 7.0, c.shade(2.0));
        }
    }
}

/// L'ouverture de l'œil : haut et bas à l'abscisse `x`, de -1 à 1. `out` : 1 si le coin extérieur est à droite.
struct Lids {
    rx: f32,
    ry: f32,
    top: f32,
    slope: f32,
    low: f32,
    out: f32,
}

impl Lids {
    fn at(&self, x: f32) -> (f32, f32) {
        let r = (1.0 - x * x).max(0.0).sqrt() * self.ry;
        let lid = self.top - self.slope * x * self.out;
        let top = (-r).max(lid).min(r);
        (top, r.min(self.low + 0.35 * self.ry * x * x).max(top))
    }

    fn path(&self) -> Option<Path> {
        let n = 36;
        let x = |i: usize| -(std::f32::consts::PI * i as f32 / n as f32).cos();
        let mut v: Vec<Pt> = (0..=n).map(|i| [x(i) * self.rx, self.at(x(i)).0]).collect();
        v.extend((0..=n).rev().map(|i| [x(i) * self.rx, self.at(x(i)).1]));
        poly(&v)
    }

    /// Un rond, là où l'œil est ouvert.
    fn disc(&self, c: Pt, r: f32) -> Option<Path> {
        let v: Vec<Pt> = (0..48)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 48.0;
                let x = ((c[0] + a.cos() * r) / self.rx).clamp(-1.0, 1.0);
                let (top, low) = self.at(x);
                [x * self.rx, (c[1] + a.sin() * r).max(top).min(low)]
            })
            .collect();
        poly(&v)
    }
}

fn eye(p: &mut Pen, l: &Looks, f: &Face, c: Pt, side: f32, narrow: f32) {
    let (rx, ry, tilt) = match l.eyes {
        Eyes::Round => (54.0, 64.0, 0.0),
        Eyes::Almond => (57.0, 50.0, -5.0),
        Eyes::Small => (43.0, 50.0, 0.0),
    };
    let (rx, ry) = if l.glasses { (rx * 0.84, ry * 0.84) } else { (rx, ry) };
    let (rx, big) = (rx * narrow, f.eyes.max(1.0));
    let ry = ry * (0.4 + 0.6 * big);
    let m = Transform::from_rotate(tilt * side).post_translate(c[0], c[1]);
    p.with(m, |p| {
        let shut = f.eyes < 0.14;
        if shut {
            // Fermé : un arc. Vers le haut quand il rit, vers le bas sinon.
            let k = f.cheek * 2.0 - 1.0;
            p.line(&arc([-rx * 0.82, 10.0 + 8.0 * k], [0.0, 10.0 - 46.0 * k], [rx * 0.82, 10.0 + 8.0 * k]), LINE * 1.25, INK);
            if l.lashes {
                for (x, y) in [(0.72, -1.0), (0.9, 6.0)] {
                    let a = [side * rx * x, 8.0 - y - k * 6.0];
                    p.line(&seg(a, [a[0] + side * 16.0, a[1] - 9.0 * k]), LINE * 0.8, INK);
                }
            }
            return;
        }
        let open = Lids { rx, ry, top: ry - 2.0 * ry * f.eyes.min(1.0), slope: f.lid * ry * 0.52, low: ry * (1.0 - 0.75 * f.cheek), out: side };
        let hole = open.path();
        p.put(oval(0.0, 0.0, rx, ry), darker(l.skin));
        if l.lashes {
            for d in [-34.0f32, -14.0, 6.0] {
                let (s, k) = d.to_radians().sin_cos();
                let y = (s * ry).max(open.at(k * 0.98).0);
                p.line(&seg([side * k * rx, y], [side * (k * rx + 19.0), y - 11.0 + d * 0.12]), LINE * 0.85, INK);
            }
        }
        p.shape(hole, Color::WHITE);
        let at = [f.look[0] * rx * 0.46, f.look[1] * ry * 0.5 + 3.0];
        let r = 27.0 * f.iris * if l.eyes == Eyes::Small { 0.84 } else { 1.0 };
        p.put(open.disc(at, r + 3.0), INK);
        p.put(open.disc(at, r), l.iris);
        p.put(open.disc(at, r * 0.56), INK);
        p.put(open.disc([at[0] + r * 0.34, at[1] - r * 0.38], r * 0.3), Color::WHITE);
        p.put(open.disc([at[0] - r * 0.36, at[1] + r * 0.4], r * 0.14), Color::WHITE.alpha(200));
    });
}

fn mouth(p: &mut Pen, f: &Face, c: Pt, narrow: f32) {
    let w = 56.0 * f.wide * narrow;
    let lift = f.smile * 24.0;
    let open = f.open.max(0.0);
    p.with(Transform::from_translate(c[0], c[1]), |p| {
        if open < 0.07 {
            let line = arc([-w, -lift * 0.7], [0.0, lift * 1.1], [w, -lift * 0.7]);
            p.line(&line, LINE * 1.1, INK);
            if f.smile > 0.2 {
                for s in [-1.0, 1.0] {
                    p.line(&arc([s * (w - 3.0), -lift * 0.7 - 7.0], [s * (w + 7.0), -lift * 0.7 - 1.0], [s * (w + 3.0), -lift * 0.7 + 7.0]), LINE * 0.8, INK);
                }
            }
            return;
        }
        // Bouche ouverte : deux courbes, d'un coin à l'autre.
        let (high, low) = (lift * 0.35 - open * 34.0 * (1.0 - f.smile.max(0.0)), lift * 0.6 + open * 84.0);
        let curve = |x: f32, y: f32| -lift * 0.7 * x * x + y * (1.0 - x * x) + 0.0;
        let round = |x: f32| (1.0 - x * x).max(0.0).powf(0.62);
        let top = |x: f32| -lift * 0.7 + (curve(0.0, high.min(low - 6.0)) + lift * 0.7) * if f.smile > 0.3 { 1.0 - x * x } else { round(x) };
        let bot = |x: f32| -lift * 0.7 + (curve(0.0, low) + lift * 0.7) * round(x);
        let between = |a: &dyn Fn(f32) -> f32, b: &dyn Fn(f32) -> f32| {
            let n = 30;
            let x = |i: usize| -(std::f32::consts::PI * i as f32 / n as f32).cos();
            let mut v: Vec<Pt> = (0..=n).map(|i| [x(i) * w, a(x(i))]).collect();
            v.extend((0..=n).rev().map(|i| [x(i) * w, b(x(i)).max(a(x(i)))]));
            poly(&v)
        };
        p.shape(between(&top, &bot), Color::hex(0x6B1424));
        let tongue = |x: f32| (bot(0.0) - (bot(0.0) - top(0.0)) * 0.42 * (1.0 - (x * 1.3).powi(2)).max(0.0).sqrt() + 200.0 * ((x * 1.3).abs() - 1.0).max(0.0)).max(top(x));
        p.put(between(&|x| tongue(x).min(bot(x)), &bot), Color::hex(0xE8606E));
        if f.teeth > 0.05 {
            let deep = 21.0 * f.teeth;
            p.put(between(&top, &|x| (top(x) + deep).min(bot(x))), Color::WHITE);
        }
    });
}

fn tears(p: &mut Pen, f: &Face, t: f32, c: Pt, side: f32) {
    if f.tear < 0.3 {
        return;
    }
    let laugh = f.cheek > 0.5;
    let k = (t * if laugh { 1.6 } else { 0.62 } + side * 0.25).rem_euclid(1.0);
    let (x, y) = if laugh { (c[0] + side * (56.0 + k * 26.0), c[1] + 4.0 - 40.0 * k + 70.0 * k * k) } else { (c[0] + side * 26.0, c[1] + 44.0 + 96.0 * k * k) };
    let r = (if laugh { 10.0 } else { 13.0 }) * (k * 8.0).min(1.0) * ((1.0 - k) * 6.0).min(1.0) * f.tear.min(1.0).max(0.6);
    if r > 1.0 {
        let drop = blob(&[[x, y - r * 1.7], [x + r, y + r * 0.2], [x, y + r * 1.1], [x - r, y + r * 0.2]]);
        p.line(&drop, LINE, INK);
        p.put(drop, Color::hex(0x7CCBF2));
    }
}

fn head(p: &mut Pen, l: &Looks, main: Color, q: &Pose, t: f32, sway: f32) {
    let f = &q.face;
    let turn = q.turn.clamp(-1.0, 1.0);
    let (fx, fy) = (turn * 46.0, q.nod);
    hair_back(p, l, sway);
    for s in [-1.0, 1.0] {
        if matches!(l.hair, Hair::Bob | Hair::Long) {
            break;
        }
        let x = s * 150.0 - turn * 24.0;
        p.shape(oval(x, 18.0 + fy * 0.4, 24.0, 32.0), l.skin);
        p.line(&arc([x + s * 6.0, 4.0 + fy * 0.4], [x - s * 8.0, 14.0 + fy * 0.4], [x + s * 4.0, 32.0 + fy * 0.4]), 5.0, darker(l.skin));
        if l.earrings {
            p.shape(oval(x + s * 3.0, 58.0 + fy * 0.4, 9.0, 9.0), Color::hex(0xF4C542));
        }
    }
    let skull: Vec<Pt> = (0..16).map(|i| i as f32 * 22.5).map(|a| { let q = rim(a, 0.0); [q[0] * if q[1] > 0.0 { 1.0 - 0.05 * (q[1] / RY) } else { 1.0 }, q[1]] }).collect();
    p.shape(blob(&skull), l.skin);
    if l.beard {
        // Une barbe courte, d'une oreille à l'autre, autour de la bouche.
        let mut v: Vec<Pt> = (0..=30).map(|i| rim(6.0 + 168.0 * i as f32 / 30.0, -2.0)).map(|q| [q[0] * (1.0 - 0.05 * (q[1] / RY).max(0.0)), q[1]]).collect();
        v.extend([[-128.0 + fx * 0.4, 44.0], [-92.0 + fx, 60.0 + fy], [-50.0 + fx, 50.0 + fy], [fx, 46.0 + fy], [50.0 + fx, 50.0 + fy], [92.0 + fx, 60.0 + fy], [128.0 + fx * 0.4, 44.0]]);
        p.put(poly(&v), l.hair_color.alpha(225));
        let gap = oval(fx, 88.0 + fy, 62.0, 30.0 + 26.0 * f.open.min(1.0));
        p.put(gap, l.skin);
    }
    let far = |s: f32| 1.0 - 0.2 * (turn * s).max(0.0);
    if f.blush > 0.02 {
        for s in [-1.0, 1.0] {
            let c = Color::hex(0xF0506A).alpha((95.0 * f.blush.min(1.0)) as u8);
            p.put(oval(fx * 1.05 + s * 96.0 * far(s), 62.0 + fy, 27.0 * far(s), 16.0), c);
        }
    }
    let place = |s: f32| [fx + s * 59.0 * far(s), -6.0 + fy];
    for s in [-1.0, 1.0] {
        eye(p, l, f, place(s), s, far(s));
    }
    for s in [-1.0, 1.0] {
        // Les sourcils : ils montent, ils se froncent.
        let c = place(s);
        let y = c[1] - 78.0 - f.brow * 17.0;
        let (inner, outer) = (y + f.frown * 17.0 + 3.0, y - f.frown * 9.0 + 6.0);
        let k = far(s);
        p.line(&arc([c[0] - s * 34.0 * k, inner], [c[0] + s * 4.0, y - 11.0 + f.frown.abs() * 5.0], [c[0] + s * 40.0 * k, outer]), 13.0, if l.hair_color.r > 120 { l.hair_color.shade(0.62) } else { INK });
    }
    if l.glasses {
        for s in [-1.0, 1.0] {
            let c = place(s);
            p.line(&oval(c[0], c[1] + 1.0, 60.0 * far(s), 62.0), 9.0, Color::hex(0x2B2B33));
            p.line(&arc([c[0] - 34.0, c[1] - 34.0], [c[0] - 22.0, c[1] - 46.0], [c[0] - 6.0, c[1] - 50.0]), 6.0, Color::WHITE.alpha(130));
        }
    }
    let n = [fx * 1.22, 50.0 + fy];
    let way = if turn < -0.2 { -1.0 } else { 1.0 };
    p.line(&arc([n[0] - 11.0 * way, n[1] - 2.0], [n[0] + 15.0 * way, n[1] + 15.0], [n[0] + 9.0 * way, n[1] - 9.0]), LINE * 0.85, INK);
    mouth(p, f, [fx * 1.12, 88.0 + fy], 1.0 - 0.1 * turn.abs());
    hair_front(p, l, main, turn, sway);
    for s in [-1.0, 1.0] {
        tears(p, f, t, place(s), s);
    }
    if l.cap {
        // La toque : le bandeau, le plateau, le gland qui balance.
        let s = turn * 12.0;
        p.shape(blob(&[[-118.0 + s, -92.0], [-112.0 + s, -152.0], [0.0, -170.0], [112.0 + s, -152.0], [118.0 + s, -92.0], [0.0, -112.0]]), main.shade(0.72));
        p.shape(poly(&[[-196.0 + s, -168.0], [s, -224.0], [196.0 + s, -168.0], [s, -118.0]]), main);
        let end = [150.0 + s + sway * 0.8, -62.0];
        p.line(&arc([s, -170.0], [142.0 + s, -168.0], [146.0 + s, -128.0]), 7.0, Color::hex(0xF4C542));
        p.line(&seg([146.0 + s, -128.0], end), 7.0, Color::hex(0xF4C542));
        p.shape(oval(end[0], end[1] + 10.0, 11.0, 18.0), Color::hex(0xF4C542));
    }
}

/// Ce qu'on peut saisir pour changer une pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Chest,
    Hips,
    /// 0 : à gauche de l'image.
    Hand(usize),
    Elbow(usize),
    Foot(usize),
    /// Le corps entier.
    Whole,
}

pub type Joints = [(Part, [f32; 2]); 10];

/// Le squelette : les attaches du corps dans une pose.
pub(super) struct Rig {
    /// Du corps au plan du calque : bascule, saut, étirement.
    whole: Transform,
    /// Le buste, penché autour des hanches.
    up: Transform,
    head: Transform,
    hip: Pt,
    neck: f32,
    half: f32,
    turn: f32,
    arms: [Limb; 2],
    legs: [Limb; 2],
    /// Entre les pieds, que le corps soit à terre ou en l'air.
    root: Pt,
}

/// Longueur du bras, pour ces proportions.
fn arm_scale(l: &Looks) -> f32 {
    0.45 + 0.55 * l.legs
}

impl Rig {
    pub(super) fn of(l: &Looks, q: &Pose) -> Rig {
        let (legs, arms) = (l.legs, arm_scale(l));
        let turn = q.turn.clamp(-1.0, 1.0);
        let whole = Transform::from_translate(q.x, GROUND)
            .pre_concat(Transform::from_translate(0.0, q.y * legs))
            .pre_concat(Transform::from_rotate(q.roll))
            .pre_concat(Transform::from_scale(1.0 / q.stretch.max(0.5), q.stretch));
        let hip = [0.0, (HIP + q.crouch) * legs];
        let up = Transform::from_rotate_at(q.lean, hip[0], hip[1]);
        let neck = hip[1] + SHOULDER - HIP;
        let half = 50.0 * l.build * (1.0 - 0.42 * turn.abs());
        let arm = |i: usize| {
            let a = at(&up, [side(i) * half, neck + 24.0]);
            let b = [a[0] + q.hands[i][0] * arms, a[1] + q.hands[i][1] * arms];
            Limb::new(a, b, ARM * arms, q.elbows[i])
        };
        let leg = |i: usize| {
            let s = side(i);
            let a = [s * 27.0 * l.build * (1.0 - 0.6 * turn.abs()), hip[1] + 6.0];
            let ankle = [q.feet[i][0] * legs, q.feet[i][1] * legs - 24.0];
            let knee = if turn.abs() > 0.3 { turn.signum() } else { s * (0.3 + if l.trousers() { 0.7 } else { 0.1 } * ((q.crouch - 6.0) / 30.0).clamp(0.0, 1.0)) };
            Limb::new(a, ankle, LEG * legs, knee)
        };
        let head = Transform::from_scale(l.head, l.head)
            .post_concat(Transform::from_translate(turn * 8.0, neck - 8.0 - 148.0 * l.head + q.nod * 0.35))
            .post_concat(Transform::from_rotate_at(q.head, 0.0, neck))
            .post_concat(up);
        Rig { whole, up, head, hip, neck, half, turn, arms: [arm(0), arm(1)], legs: [leg(0), leg(1)], root: [q.x, GROUND + q.y * legs] }
    }

    pub(super) fn joints(&self) -> Joints {
        let m = |p: Pt| at(&self.whole, p);
        let elbow = |i: usize| m(self.arms[i].mid());
        let foot = |i: usize| m([self.legs[i].b[0], self.legs[i].b[1] + 14.0]);
        [
            (Part::Whole, [self.root[0], self.root[1] + 46.0]),
            (Part::Chest, m(at(&self.up, [0.0, self.neck + 78.0]))),
            (Part::Hips, m(self.hip)),
            (Part::Head, m(at(&self.head, [0.0, -60.0]))),
            (Part::Elbow(0), elbow(0)),
            (Part::Elbow(1), elbow(1)),
            (Part::Foot(0), foot(0)),
            (Part::Foot(1), foot(1)),
            (Part::Hand(0), m(self.arms[0].b)),
            (Part::Hand(1), m(self.arms[1].b)),
        ]
    }
}

fn side(i: usize) -> f32 {
    if i == 0 { -1.0 } else { 1.0 }
}

/// La pose `from`, une fois cette partie du corps tirée de `d`.
pub(super) fn pull(l: &Looks, from: &Pose, part: Part, d: Pt) -> Pose {
    let (rig, mut q) = (Rig::of(l, from), *from);
    let arms = arm_scale(l);
    // Dans le repère du corps, qui a pu basculer.
    let own = |d: Pt| {
        let m = rig.whole.invert().unwrap_or_default();
        [m.sx * d[0] + m.kx * d[1], m.ky * d[0] + m.sy * d[1]]
    };
    let turned = |c: Pt, p: Pt, d: Pt| {
        let angle = |p: Pt| (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees();
        let a = angle([p[0] + d[0], p[1] + d[1]]) - angle(p);
        (a + 180.0).rem_euclid(360.0) - 180.0
    };
    let e = own(d);
    match part {
        Part::Hand(i) => {
            // Le bras s'arrête au bout de sa longueur : on repart de là où la main se voit.
            let (a, b) = (rig.arms[i].a, rig.arms[i].b);
            let v = [(b[0] - a[0] + e[0]) / arms, (b[1] - a[1] + e[1]) / arms];
            let k = (ARM / v[0].hypot(v[1]).max(1.0)).min(1.0);
            q.hands[i] = [v[0] * k, v[1] * k];
        }
        Part::Elbow(i) => {
            let limb = &rig.arms[i];
            let (m, p) = (mid(limb.a, limb.b), limb.mid());
            let long = (limb.b[0] - limb.a[0]).hypot(limb.b[1] - limb.a[1]).max(1.0);
            let n = [(limb.b[1] - limb.a[1]) / long, -(limb.b[0] - limb.a[0]) / long];
            let most = ((ARM * arms).powi(2) - long * long).max(100.0).sqrt() / 2.0;
            let far = (p[0] + e[0] - m[0]) * n[0] + (p[1] + e[1] - m[1]) * n[1];
            q.elbows[i] = (far / most).clamp(-1.0, 1.0);
        }
        Part::Foot(i) => {
            let v = [q.feet[i][0] + e[0] / l.legs, q.feet[i][1] + e[1] / l.legs];
            q.feet[i] = [v[0].clamp(-330.0, 330.0), v[1].clamp(-330.0, 0.0)];
        }
        Part::Hips => {
            // Les pieds restent où ils sont.
            q.x += d[0];
            q.feet.iter_mut().for_each(|f| f[0] -= d[0] / l.legs);
            q.crouch = (q.crouch + e[1] / l.legs).clamp(-6.0, 175.0);
        }
        Part::Chest => q.lean = (q.lean + turned(rig.hip, at(&rig.up, [0.0, rig.neck + 78.0]), e)).clamp(-75.0, 75.0),
        Part::Head => {
            let (c, p) = (at(&rig.up, [0.0, rig.neck]), at(&rig.head, [0.0, -60.0]));
            q.head = (q.head + turned(c, p, e)).clamp(-50.0, 50.0);
            let far = |p: Pt| (p[0] - c[0]).hypot(p[1] - c[1]);
            q.nod = (q.nod - far([p[0] + e[0], p[1] + e[1]]) + far(p)).clamp(-24.0, 36.0);
        }
        Part::Whole => {
            q.x += d[0];
            q.y = (q.y + d[1] / l.legs).min(0.0);
        }
    }
    q
}

/// L'objet qu'il tient, droit dans la main quelle que soit la direction du bras.
fn held(p: &mut Pen, l: &Looks, at: Pt, side: f32) {
    let gold = Color::hex(0xF4C542);
    let m = Transform::from_rotate(side * -12.0).post_translate(at[0], at[1]);
    p.with(m, |p| match l.held {
        Held::Nothing => {}
        Held::Mic => {
            p.shape(poly(&[[-9.0, -34.0], [9.0, -34.0], [7.0, 52.0], [-7.0, 52.0]]), Color::hex(0x33333D));
            p.shape(oval(0.0, -48.0, 20.0, 22.0), Color::hex(0x9AA0AC));
            p.line(&seg([-15.0, -38.0], [15.0, -38.0]), 5.0, gold);
        }
        Held::Book => {
            p.shape(poly(&[[-46.0, -58.0], [40.0, -58.0], [40.0, 56.0], [-46.0, 56.0]]), Color::hex(0x7A2632));
            p.put(poly(&[[-40.0, 44.0], [36.0, 44.0], [36.0, 52.0], [-40.0, 52.0]]), Color::hex(0xFFF6E4));
            p.line(&seg([-3.0, -38.0], [-3.0, 18.0]), 7.0, gold);
            p.line(&seg([-20.0, -20.0], [14.0, -20.0]), 7.0, gold);
        }
        Held::Phone => {
            p.shape(poly(&[[-24.0, -50.0], [24.0, -50.0], [24.0, 44.0], [-24.0, 44.0]]), Color::hex(0x23232B));
            p.put(poly(&[[-18.0, -40.0], [18.0, -40.0], [18.0, 32.0], [-18.0, 32.0]]), Color::hex(0x8FD3F2));
        }
        Held::Diploma => {
            p.shape(poly(&[[-62.0, -16.0], [62.0, -16.0], [62.0, 16.0], [-62.0, 16.0]]), Color::hex(0xFFF6E4));
            p.shape(oval(62.0, 0.0, 8.0, 16.0), Color::hex(0xEBDCB9));
            p.line(&seg([0.0, -14.0], [0.0, 14.0]), 14.0, Color::hex(0xC8303C));
        }
    });
}

/// Le personnage, `t` secondes après le début de son calque : ses taches de couleur, du fond vers l'avant. `loud` : le
/// niveau de sa voix à cet instant.
pub(crate) fn figure(props: &ToonProps, main: Color, t: f32, loud: f32) -> Vec<Dab> {
    let t = t + props.skip;
    let (l, q) = (&props.looks, Pose::at(props, t, loud));
    let old = Pose::at(props, t - 0.1, loud);
    // Les cheveux arrivent un peu après la tête.
    let sway = ((old.x - q.x) * 0.5 + (old.head - q.head) * 5.0 + (old.turn - q.turn) * 40.0).clamp(-46.0, 46.0) - (q.head + q.roll * 0.4) * 1.2;
    let rig = Rig::of(l, &q);
    let Rig { up, hip, neck, half, turn, .. } = rig;
    let (legs, wide) = (l.legs, l.build);
    let mut p = Pen { out: Vec::new(), m: Transform::from_translate(q.x, GROUND) };
    // L'ombre au sol rétrécit quand il saute, et s'allonge quand il est couché.
    let lies = (q.roll.to_radians().sin().abs() - 0.2).max(0.0) / 0.8;
    let high = (-q.y / 260.0 * (1.0 - lies)).clamp(0.0, 0.7);
    let long = 122.0 * wide.max(0.8) * (1.0 - high) + 230.0 * lies;
    p.put(oval(q.roll.to_radians().sin() * 250.0 * lies, 4.0, long, 17.0 * (1.0 - high)), Color::BLACK.alpha(52));
    p.m = rig.whole;

    // En se tournant, le côté vers lequel il va passe derrière.
    let back = if turn > 0.35 { Some(1) } else if turn < -0.35 { Some(0) } else { None };
    let long_sleeve = matches!(l.outfit, Outfit::Gown | Outfit::Suit);
    let arm = |p: &mut Pen, i: usize| {
        let limb = &rig.arms[i];
        let (thick, skin) = (25.0, if back == Some(i) { darker(l.skin) } else { l.skin });
        let cloth = if back == Some(i) { darker(main) } else { main };
        p.line(&limb.path(), thick + LINE * 2.0, INK);
        // Ce qu'il tient passe dans ses doigts.
        if i == 1 && l.held != Held::Nothing {
            let (s, c) = limb.end().to_radians().sin_cos();
            held(p, l, [limb.b[0] + c * 18.0, limb.b[1] + s * 18.0], 1.0);
        }
        hand(p, limb.b, limb.end() + q.wrists[i], if i == 1 && l.held != Held::Nothing { 0.0 } else { q.fingers[i] }, side(i), skin);
        p.line(&limb.path(), thick, skin);
        let (long, extra) = if l.outfit == Outfit::Gown { (0.8, 18.0) } else if long_sleeve { (0.93, 11.0) } else { (0.36, 11.0) };
        let sleeve = limb.part(long);
        if l.outfit == Outfit::Suit {
            p.line(&limb.part(0.98), thick + 4.0, Color::WHITE);
        }
        p.line(&sleeve, thick + extra + LINE * 2.0, INK);
        p.line(&sleeve, thick + extra, cloth);
    };
    let leg = |p: &mut Pen, i: usize| {
        let limb = &rig.legs[i];
        let far = back == Some(i);
        let c = if l.trousers() { l.low } else { l.skin };
        let c = if far { darker(c) } else { c };
        p.line(&limb.path(), 31.0 + LINE * 2.0, INK);
        // La chaussure tourne avec le pied.
        let way = if turn.abs() > 0.3 { turn.signum() } else { side(i) };
        let m = Transform::from_scale(way, 1.0).post_concat(Transform::from_rotate(q.toes[i] * -way)).post_translate(limb.b[0], limb.b[1]);
        let shoe = if far { darker(l.shoes) } else { l.shoes };
        p.with(m, |p| {
            p.shape(blob(&[[-20.0, -8.0], [6.0, -14.0], [34.0, -2.0], [54.0, 10.0], [52.0, 23.0], [12.0, 25.0], [-20.0, 23.0], [-26.0, 8.0]]), shoe);
            p.line(&seg([-20.0, 15.0], [50.0, 16.0]), 4.0, INK.alpha(150));
        });
        p.line(&limb.path(), 31.0, c);
    };

    let order = if back == Some(0) { [0, 1] } else { [1, 0] };
    if let Some(i) = back {
        arm(&mut p, i);
    }
    order.iter().for_each(|i| leg(&mut p, *i));

    // Le buste, du cou aux hanches, plus ou moins long selon le vêtement.
    let (w, h) = (half + 14.0, 46.0 * wide * (1.0 - 0.25 * turn.abs()));
    let swing = sway * 0.35;
    // Assis, la robe et la toge s'arrêtent au sol.
    let floor = -14.0;
    p.with(up, |p| {
        p.line(&seg([0.0, neck - 26.0], [0.0, neck + 14.0]), 42.0 + LINE * 2.0, INK);
        p.line(&seg([0.0, neck - 26.0], [0.0, neck + 14.0]), 42.0, darker(l.skin));
        let y = hip[1];
        let body = |low: f32, flare: f32| {
            let low = low.min(floor);
            blob(&[[-22.0, neck + 2.0], [-w + 4.0, neck + 10.0], [-w, neck + 52.0], [-h, (neck + y) / 2.0 + 14.0], [-flare + swing, low - 8.0], [-flare * 0.6 + swing, low + 5.0], [flare * 0.6 + swing, low + 5.0], [flare + swing, low - 8.0], [h, (neck + y) / 2.0 + 14.0], [w, neck + 52.0], [w - 4.0, neck + 10.0], [22.0, neck + 2.0]])
        };
        match l.outfit {
            Outfit::Shirt => {
                p.shape(oval(0.0, y + 4.0, h + 4.0, 30.0), l.low);
                p.shape(body(y + 4.0, h + 5.0), main);
                p.line(&arc([-26.0 + turn * 10.0, neck + 6.0], [turn * 16.0, neck + 34.0], [26.0 + turn * 10.0, neck + 6.0]), 9.0, main.shade(0.7));
            }
            Outfit::Suit => {
                p.shape(oval(0.0, y + 4.0, h + 4.0, 30.0), l.low);
                p.shape(body(y + 22.0, h + 9.0), main);
                let c = turn * 18.0;
                // La chemise, la cravate, les revers, le bouton.
                p.shape(poly(&[[c - 27.0, neck + 6.0], [c + 27.0, neck + 6.0], [c, neck + 118.0]]), Color::WHITE);
                p.put(poly(&[[c - 9.0, neck + 12.0], [c + 9.0, neck + 12.0], [c + 6.0, neck + 26.0], [c + 11.0, neck + 82.0], [c, neck + 104.0], [c - 11.0, neck + 82.0], [c - 6.0, neck + 26.0]]), l.tie());
                for s in [-1.0, 1.0] {
                    p.line(&arc([c + s * 31.0, neck + 8.0], [c + s * 29.0, neck + 74.0], [c, neck + 122.0]), 11.0, main.shade(0.7));
                }
                p.line(&seg([c, neck + 124.0], [c * 0.8 + swing, (y + 22.0).min(floor)]), 5.0, main.shade(0.55));
                p.put(oval(c + 11.0, neck + 144.0, 5.0, 5.0), main.shade(0.45));
            }
            Outfit::Dress => {
                p.shape(body(y + 78.0 * legs, h + 52.0), main);
                p.line(&arc([-h - 3.0, y - 46.0], [0.0, y - 34.0], [h + 3.0, y - 46.0]), 15.0, l.low);
                p.line(&arc([-26.0 + turn * 10.0, neck + 6.0], [turn * 16.0, neck + 38.0], [26.0 + turn * 10.0, neck + 6.0]), 10.0, Color::WHITE);
            }
            Outfit::Gown => {
                p.shape(body(y + 126.0 * legs, h + 48.0), main);
                p.line(&seg([swing * 0.5 + turn * 14.0, neck + 60.0], [swing + turn * 18.0, (y + 118.0 * legs).min(floor)]), 4.5, main.shade(0.6));
                // L'étole.
                for s in [-1.0, 1.0] {
                    let a = [s * 27.0 + turn * 12.0, neck + 8.0];
                    let b = [s * 30.0 + turn * 18.0 + swing * 0.6, y + 20.0];
                    p.line(&seg(a, b), 23.0 + LINE, INK);
                    p.line(&seg(a, b), 23.0, l.low);
                }
            }
        }
    });

    p.with(rig.head, |p| head(p, l, main, &q, t, sway));
    for i in 0..2 {
        if back != Some(i) {
            arm(&mut p, i);
        }
    }
    p.out
}
