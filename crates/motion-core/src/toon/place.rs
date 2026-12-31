//! Décors dessinés, au trait des personnages.

use super::Dab;
use crate::model::{Color, DecorStyle};
use tiny_skia::{Path, PathBuilder, Rect};

fn poly(pts: &[[f32; 2]]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { b.move_to(p[0], p[1]) } else { b.line_to(p[0], p[1]) }
    }
    b.close();
    b.finish()
}

/// La main qui dessine un décor : `u` vaut un pixel d'une image Full HD.
struct Brush {
    out: Vec<Dab>,
    u: f32,
}

impl Brush {
    fn put(&mut self, path: Option<Path>, c: u32) {
        if let Some(path) = path {
            self.out.push(Dab { path, color: Color::hex(c) });
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: u32) {
        self.put(Rect::from_ltrb(x0, y0, x1, y1).map(PathBuilder::from_rect), c);
    }

    fn oval(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: u32) {
        self.put(Rect::from_ltrb(x - rx, y - ry, x + rx, y + ry).and_then(PathBuilder::from_oval), c);
    }

    fn poly(&mut self, pts: &[[f32; 2]], c: u32) {
        self.put(poly(pts), c);
    }

    /// Un rectangle au sommet arrondi, comme une fenêtre d'église.
    fn arch(&mut self, x: f32, y0: f32, y1: f32, half: f32, c: u32) {
        let mut v: Vec<[f32; 2]> = (0..=24).map(|i| (std::f32::consts::PI * (1.0 + i as f32 / 24.0)).sin_cos()).map(|(s, k)| [x + k * half, y0 + half + s * half]).collect();
        v.extend([[x + half, y1], [x - half, y1]]);
        self.poly(&v, c);
    }

    /// Le ciel, plus clair vers l'horizon `g`, et ses nuages qui passent.
    fn sky(&mut self, a: Area, g: f32, tints: [u32; 4], t: f32) {
        let u = self.u;
        for (i, c) in tints.into_iter().enumerate() {
            self.rect(a.x0, a.y0 + (g - a.y0) * i as f32 * 0.25, a.x1, a.y1, c);
        }
        self.oval(a.x1 - a.w * 0.16, a.y0 + a.h * 0.13, 74.0 * u, 74.0 * u, 0xFFE9A3);
        for (i, (x, y, s)) in [(0.12, 0.12, 1.0), (0.52, 0.2, 0.75), (0.83, 0.07, 0.6)].into_iter().enumerate() {
            let span = a.w + 500.0 * u;
            let x = a.x0 - 250.0 * u + (x * span + t * (13.0 + 5.0 * i as f32) * u).rem_euclid(span);
            let (y, s) = (a.y0 + a.h * y, s * u);
            for (dx, dy, r) in [(-78.0, 12.0, 42.0), (-26.0, -16.0, 58.0), (40.0, -4.0, 50.0), (88.0, 16.0, 36.0)] {
                self.oval(x + dx * s, y + dy * s, r * s, r * s, 0xFFFFFF);
            }
            self.rect(x - 82.0 * s, y + 8.0 * s, x + 92.0 * s, y + 53.0 * s, 0xFFFFFF);
        }
    }

    fn hills(&mut self, a: Area, g: f32, list: [(u32, f32, f32, f32); 2]) {
        for (c, rise, k, off) in list {
            let hill = |i: usize| {
                let f = i as f32 / 60.0;
                [a.x0 + a.w * f, g - rise * self.u * (0.55 + 0.45 * (f * 5.0 * k + off).sin())]
            };
            let mut v: Vec<[f32; 2]> = (0..=60).map(hill).collect();
            v.extend([[a.x1, g + 10.0], [a.x0, g + 10.0]]);
            self.poly(&v, c);
        }
    }

    fn tree(&mut self, x: f32, g: f32, s: f32, t: f32) {
        let s = s * self.u;
        let y = g + 26.0 * s;
        let lean = (t * 0.9 + x * 0.01).sin() * 5.0 * s;
        self.oval(x, y, 92.0 * s, 13.0 * s, 0x6FA653);
        self.poly(&[[x - 17.0 * s, y], [x - 10.0 * s, y - 190.0 * s], [x + 10.0 * s, y - 190.0 * s], [x + 17.0 * s, y]], 0x8A5A3B);
        for (dx, dy, r, c) in [(-62.0, -196.0, 74.0, 0x3F8F55), (62.0, -196.0, 74.0, 0x3F8F55), (0.0, -268.0, 92.0, 0x4BA163), (-20.0, -290.0, 52.0, 0x63B679)] {
            self.oval(x + dx * s + lean * (-dy / 200.0), y + dy * s, r * s, r * s, c);
        }
    }

    /// Une fenêtre à deux battants, posée par son milieu haut.
    fn window(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let b = 7.0 * self.u;
        self.rect(x - w - b, y - b, x + w + b, y + h + b, 0xFFFFFF);
        self.rect(x - w, y, x + w, y + h, 0x5F93B5);
        self.poly(&[[x - w, y + h * 0.65], [x + w * 0.42, y], [x + w, y], [x - w, y + h * 0.9]], 0x86B4CF);
        self.rect(x - b * 0.45, y, x + b * 0.45, y + h, 0xFFFFFF);
    }
}

/// L'image entière, autour du milieu du calque.
#[derive(Clone, Copy)]
struct Area {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w: f32,
    h: f32,
}

/// Un décor de `w` × `h`. `t` fait passer les nuages et bouger les arbres. Rien si ce style n'est pas dessiné ainsi.
pub(crate) fn drawn(style: DecorStyle, w: f32, h: f32, main: Color, t: f32) -> Option<Vec<Dab>> {
    let a = Area { x0: -w / 2.0, y0: -h / 2.0, x1: w / 2.0, y1: h / 2.0, w, h };
    let mut b = Brush { out: Vec::new(), u: w.min(h) / 1080.0 };
    let main = u32::from(main.r) << 16 | u32::from(main.g) << 8 | u32::from(main.b);
    match style {
        DecorStyle::Campus => campus(&mut b, a, main, t),
        DecorStyle::Classroom => classroom(&mut b, a, main),
        DecorStyle::Church => church(&mut b, a, main),
        DecorStyle::Village => village(&mut b, a, t),
        DecorStyle::Street => street(&mut b, a, main, t),
        _ => return None,
    }
    Some(b.out)
}

/// Une cour : bâtiment, arbres, allée.
fn campus(b: &mut Brush, a: Area, main: u32, t: f32) {
    let (u, w) = (b.u, a.w);
    // La ligne d'herbe, un peu plus haut que les pieds.
    let g = a.y0 + a.h * 0.7;
    b.sky(a, g, [0x8FD3F2, 0xA6DDF4, 0xBFE7F6, 0xD8F0F7], t);
    b.hills(a, g, [(0x9CC9A4, 215.0, 1.0, 0.4), (0x7DB886, 140.0, 1.7, 2.1)]);
    // Le bâtiment : deux étages, un toit de tuiles, un porche.
    let bw = (w * 0.37).min(560.0 * u);
    let cx = if w > a.h { w * 0.06 } else { 0.0 };
    let (l, r, top) = (cx - bw, cx + bw, g - 330.0 * u);
    b.rect(l, top, r, g + 4.0, 0xF6E7CB);
    b.rect(l, g - 170.0 * u, r, g - 156.0 * u, 0xE3CDA6);
    b.rect(l, g - 26.0 * u, r, g + 4.0, 0xD9BF95);
    b.poly(&[[l - 34.0 * u, top + 8.0 * u], [l + 60.0 * u, top - 92.0 * u], [r - 60.0 * u, top - 92.0 * u], [r + 34.0 * u, top + 8.0 * u]], 0xC8553D);
    b.poly(&[[l - 34.0 * u, top + 8.0 * u], [l - 18.0 * u, top - 10.0 * u], [r + 18.0 * u, top - 10.0 * u], [r + 34.0 * u, top + 8.0 * u]], 0xA9432F);
    let n = ((bw * 2.0) / (128.0 * u)).floor().max(3.0) as i32;
    for i in 0..n {
        let x = l + bw * 2.0 * (i as f32 + 0.5) / n as f32;
        if (x - cx).abs() < 95.0 * u {
            continue;
        }
        for y in [top + 46.0 * u, g - 128.0 * u] {
            b.window(x, y, 28.0 * u, 80.0 * u);
        }
    }
    b.rect(cx - 104.0 * u, g - 196.0 * u, cx + 104.0 * u, g + 4.0, 0xFFF6E4);
    b.poly(&[[cx - 132.0 * u, g - 190.0 * u], [cx, g - 272.0 * u], [cx + 132.0 * u, g - 190.0 * u]], main);
    b.rect(cx - 56.0 * u, g - 140.0 * u, cx + 56.0 * u, g + 4.0, 0x6A4632);
    b.rect(cx - 3.0 * u, g - 140.0 * u, cx + 3.0 * u, g + 4.0, 0x4D3223);
    for s in [-1.0, 1.0] {
        b.rect(cx + s * 88.0 * u - 11.0 * u, g - 190.0 * u, cx + s * 88.0 * u + 11.0 * u, g + 4.0, 0xFFFFFF);
    }
    // L'herbe, l'allée, les arbres.
    let y1 = a.y1;
    b.rect(a.x0, g, a.x1, y1, 0x8CC56B);
    b.rect(a.x0, g + (y1 - g) * 0.62, a.x1, y1, 0x7FB85F);
    b.poly(&[[cx - 60.0 * u, g], [cx + 60.0 * u, g], [cx + w * 0.42, y1], [cx - w * 0.42, y1]], 0xEBCB9A);
    b.poly(&[[cx - 60.0 * u, g], [cx - 48.0 * u, g], [cx - w * 0.37, y1], [cx - w * 0.42, y1]], 0xD9B47F);
    b.poly(&[[cx + 60.0 * u, g], [cx + 48.0 * u, g], [cx + w * 0.37, y1], [cx + w * 0.42, y1]], 0xD9B47F);
    for (x, s) in [(a.x0 + w * 0.07, 1.1), (a.x1 - w * 0.06, 1.25), (a.x0 + w * 0.2, 0.75)] {
        b.tree(x, g, s, t);
    }
}

/// Une salle de classe : tableau, fenêtres, bureau, plancher.
fn classroom(b: &mut Brush, a: Area, main: u32) {
    let (u, w) = (b.u, a.w);
    let g = a.y0 + a.h * 0.72;
    b.rect(a.x0, a.y0, a.x1, a.y1, 0xF4E6CC);
    b.rect(a.x0, g - 190.0 * u, a.x1, g, 0xDDEAE0);
    b.rect(a.x0, g - 200.0 * u, a.x1, g - 188.0 * u, 0xB98B5E);
    b.rect(a.x0, a.y0, a.x1, a.y0 + 26.0 * u, 0xE2CFAE);
    // Le tableau.
    let half = (w * 0.3).min(430.0 * u);
    let (top, low) = (g - 610.0 * u, g - 250.0 * u);
    b.rect(-half - 16.0 * u, top - 16.0 * u, half + 16.0 * u, low + 16.0 * u, 0x8A5F3C);
    b.rect(-half, top, half, low, 0x2F6B55);
    b.poly(&[[-half, low], [-half * 0.4, top], [-half * 0.05, top], [-half * 0.65, low]], 0x377A62);
    for (k, long) in [0.72, 0.52, 0.62].into_iter().enumerate() {
        let y = top + (80.0 + 84.0 * k as f32) * u;
        b.rect(-half * 0.8, y, -half * 0.8 + half * 1.6 * long, y + 9.0 * u, 0xCFE3D8);
    }
    b.rect(-half * 0.5, low + 16.0 * u, half * 0.5, low + 30.0 * u, 0x6F4A2E);
    b.rect(half * 0.18, low + 7.0 * u, half * 0.3, low + 16.0 * u, 0xFFFFFF);
    // Une fenêtre et une affiche, s'il reste de la place sur les côtés.
    let room = a.x1 - half - 40.0 * u;
    if room > 180.0 * u {
        for s in [-1.0, 1.0] {
            b.window(s * (half + 40.0 * u + room / 2.0), top - 10.0 * u, (room * 0.33).min(130.0 * u), 330.0 * u);
        }
    } else {
        b.oval(0.0, top - 96.0 * u, 58.0 * u, 58.0 * u, 0x8A5F3C);
        b.oval(0.0, top - 96.0 * u, 48.0 * u, 48.0 * u, 0xFFFFFF);
        b.rect(-3.0 * u, top - 132.0 * u, 3.0 * u, top - 94.0 * u, 0x2B2B33);
        b.rect(-3.0 * u, top - 99.0 * u, 26.0 * u, top - 93.0 * u, 0x2B2B33);
    }
    // Le plancher et ses lames.
    b.rect(a.x0, g, a.x1, a.y1, 0xD8A56C);
    b.rect(a.x0, g, a.x1, g + 14.0 * u, 0xA87545);
    for k in 1..5 {
        let y = g + (a.y1 - g) * (k as f32 / 5.0).powf(1.5);
        b.rect(a.x0, y, a.x1, y + 4.0 * u, 0xC48F58);
    }
    // Le bureau, avec des livres et une pomme.
    let x = a.x1 - (w * 0.17).max(190.0 * u);
    let (d, y) = (185.0 * u, g - 96.0 * u);
    b.rect(x - d * 0.9, y, x + d * 0.9, g + 66.0 * u, 0x9A6840);
    b.rect(x - d * 0.55, y + 40.0 * u, x + d * 0.55, g + 40.0 * u, 0x875833);
    b.rect(x - d, y - 18.0 * u, x + d, y + 6.0 * u, 0xB67E50);
    for (k, c) in [main, 0xE2503F, 0xF9B418].into_iter().enumerate() {
        let y = y - (18.0 + 22.0 * k as f32) * u;
        let o = [0.0, 9.0, -5.0][k] * u;
        b.rect(x - 128.0 * u + o, y - 22.0 * u, x - 22.0 * u + o, y, c);
        b.rect(x - 128.0 * u + o, y - 7.0 * u, x - 22.0 * u + o, y - 4.0 * u, 0xFFFFFF);
    }
    b.oval(x + 78.0 * u, y - 42.0 * u, 25.0 * u, 24.0 * u, 0xD8393B);
    b.rect(x + 76.0 * u, y - 80.0 * u, x + 81.0 * u, y - 60.0 * u, 0x6F4A2E);
}

/// L'intérieur d'une église : vitraux, croix, estrade, bancs.
fn church(b: &mut Brush, a: Area, main: u32) {
    let (u, w) = (b.u, a.w);
    let g = a.y0 + a.h * 0.7;
    b.rect(a.x0, a.y0, a.x1, a.y1, 0xF3E9DA);
    // La voûte, puis le chœur.
    b.arch(0.0, g - 860.0 * u, g, (w * 0.4).min(520.0 * u), 0xE7D8C1);
    b.arch(0.0, g - 780.0 * u, g, (w * 0.31).min(400.0 * u), 0xFBF5EA);
    let glass = [main, 0xF2B632, 0xC9473D, 0x4C9A78];
    let pane = |b: &mut Brush, x: f32, half: f32, top: f32, low: f32| {
        b.arch(x, top - 12.0 * u, low + 12.0 * u, half + 12.0 * u, 0xC9B291);
        b.arch(x, top, low, half, 0xBFE0EE);
        let rows = 5;
        for k in 0..rows {
            let (p, q) = (top + half + (low - top - half) * k as f32 / rows as f32, top + half + (low - top - half) * (k + 1) as f32 / rows as f32);
            for s in [0, 1] {
                let x = x + (s as f32 - 1.0) * half;
                let m = [x + half / 2.0, (p + q) / 2.0];
                b.poly(&[[m[0], p + 7.0 * u], [x + half - 7.0 * u, m[1]], [m[0], q - 7.0 * u], [x + 7.0 * u, m[1]]], glass[(k + s) % 4]);
            }
        }
        b.rect(x - 3.0 * u, top, x + 3.0 * u, low, 0xC9B291);
    };
    let off = (w * 0.38).min(690.0 * u);
    for s in [-1.0, 1.0] {
        pane(b, s * off, (w * 0.075).min(82.0 * u), g - 600.0 * u, g - 210.0 * u);
    }
    // La croix.
    b.rect(-15.0 * u, g - 640.0 * u, 15.0 * u, g - 330.0 * u, 0x8A5F3C);
    b.rect(-88.0 * u, g - 556.0 * u, 88.0 * u, g - 526.0 * u, 0x8A5F3C);
    // L'estrade, le tapis et le pupitre.
    b.rect(a.x0, g - 40.0 * u, a.x1, a.y1, 0xB98B5E);
    b.rect(a.x0, g - 40.0 * u, a.x1, g - 26.0 * u, 0xD3A877);
    b.rect(a.x0, g, a.x1, a.y1, 0xCFA173);
    b.rect(a.x0, g, a.x1, g + 12.0 * u, 0x9A6F47);
    b.poly(&[[-90.0 * u, g - 40.0 * u], [90.0 * u, g - 40.0 * u], [w * 0.3, a.y1], [-w * 0.3, a.y1]], 0xA8323A);
    b.poly(&[[-90.0 * u, g - 40.0 * u], [-78.0 * u, g - 40.0 * u], [-w * 0.27, a.y1], [-w * 0.3, a.y1]], 0xE4BE66);
    b.poly(&[[90.0 * u, g - 40.0 * u], [78.0 * u, g - 40.0 * u], [w * 0.27, a.y1], [w * 0.3, a.y1]], 0xE4BE66);
    let x = (w * 0.27).min(420.0 * u);
    b.poly(&[[x - 84.0 * u, g - 214.0 * u], [x + 84.0 * u, g - 214.0 * u], [x + 62.0 * u, g - 26.0 * u], [x - 62.0 * u, g - 26.0 * u]], 0x7A5233);
    b.poly(&[[x - 104.0 * u, g - 236.0 * u], [x + 104.0 * u, g - 236.0 * u], [x + 92.0 * u, g - 204.0 * u], [x - 92.0 * u, g - 204.0 * u]], 0x94673F);
    b.rect(x - 6.0 * u, g - 170.0 * u, x + 6.0 * u, g - 84.0 * u, 0xE4BE66);
    b.rect(x - 26.0 * u, g - 146.0 * u, x + 26.0 * u, g - 134.0 * u, 0xE4BE66);
    // Le premier rang, de chaque côté, au ras de l'image.
    for s in [-1.0, 1.0] {
        let (p, q) = (s * w * 0.34, s * w * 0.52);
        let y = a.y1 - 150.0 * u;
        b.rect(p.min(q), y, p.max(q), a.y1, 0x7A5233);
        b.rect(p.min(q), y, p.max(q), y + 20.0 * u, 0x94673F);
        b.rect(p - 13.0 * u, y - 24.0 * u, p + 13.0 * u, a.y1, 0x94673F);
    }
}

/// Un village des Hautes Terres : maisons de brique aux toits pentus, rizières en terrasses.
fn village(b: &mut Brush, a: Area, t: f32) {
    let (u, w) = (b.u, a.w);
    let g = a.y0 + a.h * 0.7;
    b.sky(a, g, [0x86CBEE, 0xA3D9F1, 0xC6E8F3, 0xF3EFD9], t);
    b.hills(a, g, [(0xA9B98E, 300.0, 0.8, 1.2), (0x86A86C, 190.0, 1.3, 3.4)]);
    // Les rizières, marche après marche.
    for (k, c) in [0x9CC86A, 0x86B955, 0xA9D277].into_iter().enumerate() {
        let y = g - (92.0 - 30.0 * k as f32) * u;
        let wave = |i: usize| [a.x0 + w * i as f32 / 40.0, y + (i as f32 * 0.42 + k as f32 * 1.7).sin() * 9.0 * u];
        let mut v: Vec<[f32; 2]> = (0..=40).map(wave).collect();
        v.extend([[a.x1, g + 8.0], [a.x0, g + 8.0]]);
        b.poly(&v, c);
    }
    b.rect(a.x0, g, a.x1, a.y1, 0xC9824F);
    b.rect(a.x0, g, a.x1, g + 16.0 * u, 0x8CB85C);
    b.rect(a.x0, g + (a.y1 - g) * 0.66, a.x1, a.y1, 0xBD7543);
    let house = |b: &mut Brush, x: f32, s: f32, wall: u32, shade: u32| {
        let s = s * u;
        let (hw, top, y) = (150.0 * s, g - 292.0 * s, g + 26.0 * s);
        b.oval(x, y, 190.0 * s, 15.0 * s, 0xA9683C);
        b.rect(x - hw, top, x + hw, y, wall);
        b.rect(x + hw * 0.62, top, x + hw, y, shade);
        // Quelques briques.
        for (dx, dy) in [(-0.8, 0.14), (-0.5, 0.86), (0.3, 0.1), (-0.86, 0.6), (0.42, 0.62)] {
            let (p, q) = (x + dx * hw, top + dy * (y - top));
            b.rect(p, q, p + 34.0 * s, q + 11.0 * s, shade);
        }
        // Le toit de chaume, très pentu, et ses deux cornes.
        b.poly(&[[x - hw - 40.0 * s, top + 14.0 * s], [x - 26.0 * s, top - 236.0 * s], [x + 26.0 * s, top - 236.0 * s], [x + hw + 40.0 * s, top + 14.0 * s]], 0xB98F56);
        b.poly(&[[x - hw - 40.0 * s, top + 14.0 * s], [x - hw - 27.0 * s, top - 12.0 * s], [x + hw + 27.0 * s, top - 12.0 * s], [x + hw + 40.0 * s, top + 14.0 * s]], 0x94703F);
        for d in [-0.5f32, 0.0, 0.5] {
            b.poly(&[[x + d * 26.0 * s, top - 210.0 * s], [x + d * hw * 1.7 + 5.0 * s, top - 18.0 * s], [x + d * hw * 1.7 - 5.0 * s, top - 18.0 * s]], 0xA57F49);
        }
        for d in [-1.0, 1.0] {
            b.poly(&[[x + d * 8.0 * s, top - 232.0 * s], [x + d * 44.0 * s, top - 292.0 * s], [x + d * 26.0 * s, top - 232.0 * s]], 0x6F4A2E);
        }
        // Le balcon, les volets, la porte.
        b.rect(x - hw * 0.72, top + 118.0 * s, x + hw * 0.72, top + 132.0 * s, 0x6F4A2E);
        for d in [-0.42, 0.42] {
            let c = x + d * hw;
            b.rect(c - 34.0 * s, top + 36.0 * s, c + 34.0 * s, top + 104.0 * s, 0x3E7C8C);
            b.rect(c - 2.0 * s, top + 36.0 * s, c + 2.0 * s, top + 104.0 * s, 0x2C5C69);
        }
        b.rect(x - 38.0 * s, y - 138.0 * s, x + 38.0 * s, y, 0x3E7C8C);
        b.rect(x - 2.0 * s, y - 138.0 * s, x + 2.0 * s, y, 0x2C5C69);
    };
    let far = if w > a.h { 0.3 } else { 0.27 };
    house(b, 0.03 * w, 0.72, 0xC4694A, 0xA95639);
    house(b, -far * w, 1.0, 0xB95B3E, 0x9C4930);
    house(b, (far + 0.05) * w, 1.12, 0xCB7450, 0xAE5F3F);
    for (x, s) in [(a.x0 + w * 0.03, 1.15), (a.x1 - w * 0.02, 0.95)] {
        b.tree(x, g, s, t);
    }
}

/// Une rue : immeubles colorés, lampadaires, trottoir et chaussée.
fn street(b: &mut Brush, a: Area, main: u32, t: f32) {
    let (u, w) = (b.u, a.w);
    let g = a.y0 + a.h * 0.7;
    b.sky(a, g, [0x9AD4EE, 0xB2DFF1, 0xCBE9F4, 0xE4F3F4], t);
    // Au loin, des silhouettes.
    let n = (w / (150.0 * u)).ceil() as i32;
    for i in 0..n {
        let x = a.x0 + i as f32 * 150.0 * u;
        let h = (430.0 + 130.0 * ((i * 7 % 5) as f32 - 2.0) * 0.6) * u;
        b.rect(x, g - h, x + 152.0 * u, g, if i % 2 == 0 { 0xB5D3DC } else { 0xA8C9D4 });
    }
    // Les façades.
    let tints = [(0xF2C48D, 0xD9A66B), (0xE98B73, 0xC96E57), (0x8FC3B5, 0x72A899), (0xF3DFA2, 0xD8C07F), (0xB7A6D6, 0x9A88BC)];
    let wide = 330.0 * u;
    let n = (w / wide).ceil() as i32 + 1;
    let first = -(n as f32) * wide / 2.0;
    for i in 0..n {
        let (x, (wall, shade)) = (first + i as f32 * wide, tints[i as usize % 5]);
        let top = g - (400.0 + 95.0 * (i * 3 % 4) as f32) * u;
        b.rect(x, top, x + wide, g, wall);
        b.rect(x + wide - 22.0 * u, top, x + wide, g, shade);
        b.rect(x - 7.0 * u, top - 20.0 * u, x + wide + 7.0 * u, top + 6.0 * u, shade);
        let rows = ((g - 214.0 * u - top) / (128.0 * u)).floor().max(1.0) as i32;
        for r in 0..rows {
            for c in [0.24, 0.52, 0.79] {
                b.window(x + wide * c, top + (38.0 + 128.0 * r as f32) * u, 26.0 * u, 74.0 * u);
            }
        }
        // La boutique, sous son auvent rayé.
        b.rect(x + 28.0 * u, g - 138.0 * u, x + wide - 46.0 * u, g, 0x5F93B5);
        b.poly(&[[x + 28.0 * u, g - 40.0 * u], [x + 150.0 * u, g - 138.0 * u], [x + 196.0 * u, g - 138.0 * u], [x + 40.0 * u, g - 8.0 * u]], 0x86B4CF);
        b.rect(x + wide - 128.0 * u, g - 138.0 * u, x + wide - 52.0 * u, g, 0x4A3A34);
        let k = 8;
        let (l, r) = (x + 14.0 * u, x + wide - 32.0 * u);
        for j in 0..k {
            let at = |j: i32| l + (r - l) * j as f32 / k as f32;
            let c = if j % 2 == 0 { [main, 0xC9473D, 0x3E7C8C][i as usize % 3] } else { 0xFFFFFF };
            b.poly(&[[at(j) * 0.97 + (l + r) * 0.015, g - 186.0 * u], [at(j + 1) * 0.97 + (l + r) * 0.015, g - 186.0 * u], [at(j + 1), g - 126.0 * u], [at(j), g - 126.0 * u]], c);
        }
    }
    // Le trottoir, puis la chaussée tout en bas.
    let road = g + (a.y1 - g) * 0.66;
    b.rect(a.x0, g, a.x1, a.y1, 0xD9D4CB);
    b.rect(a.x0, g, a.x1, g + 10.0 * u, 0xB9B3A8);
    for i in 0..=((w / (190.0 * u)) as i32) {
        let x = (i as f32 - (w / (380.0 * u)).floor()) * 190.0 * u;
        b.poly(&[[x, g + 10.0 * u], [x + 4.0 * u, g + 10.0 * u], [x * 1.25 + 5.0 * u, road], [x * 1.25, road]], 0xC6C0B5);
    }
    b.rect(a.x0, road, a.x1, a.y1, 0x5B606B);
    b.rect(a.x0, road, a.x1, road + 20.0 * u, 0xA39E94);
    let mut x = a.x0 + 40.0 * u;
    while x < a.x1 {
        b.rect(x, (road + a.y1) / 2.0 + 14.0 * u, x + 130.0 * u, (road + a.y1) / 2.0 + 28.0 * u, 0xF1E9C9);
        x += 240.0 * u;
    }
    // Les lampadaires.
    for x in [a.x0 + w * 0.09, a.x1 - w * 0.09] {
        let s = -x.signum();
        b.rect(x - 7.0 * u, g - 470.0 * u, x + 7.0 * u, g + 30.0 * u, 0x3A3F4A);
        b.rect(x - 16.0 * u, g + 4.0 * u, x + 16.0 * u, g + 32.0 * u, 0x3A3F4A);
        b.rect(x.min(x + s * 84.0 * u), g - 470.0 * u, x.max(x + s * 84.0 * u), g - 458.0 * u, 0x3A3F4A);
        b.oval(x + s * 78.0 * u, g - 446.0 * u, 30.0 * u, 14.0 * u, 0xFFE9A3);
    }
}
