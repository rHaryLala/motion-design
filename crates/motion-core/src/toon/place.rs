//! Décors dessinés, au trait des personnages.

use super::Dab;
use crate::model::Color;
use tiny_skia::{Path, PathBuilder, Rect};

fn poly(pts: &[[f32; 2]]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { b.move_to(p[0], p[1]) } else { b.line_to(p[0], p[1]) }
    }
    b.close();
    b.finish()
}

/// Une cour de campus : ciel, collines, bâtiment, arbres, allée. `w` × `h`, autour du milieu ; `t` fait passer les nuages.
pub(crate) fn campus(w: f32, h: f32, main: Color, t: f32) -> Vec<Dab> {
    let mut out = Vec::new();
    let mut put = |path: Option<Path>, c: u32| {
        if let Some(path) = path {
            out.push(Dab { path, color: Color::hex(c) });
        }
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_ltrb(x0, y0, x1, y1).map(PathBuilder::from_rect);
    let oval = |x: f32, y: f32, rx: f32, ry: f32| Rect::from_ltrb(x - rx, y - ry, x + rx, y + ry).and_then(PathBuilder::from_oval);
    let (x0, x1, y0, y1) = (-w / 2.0, w / 2.0, -h / 2.0, h / 2.0);
    let u = w.min(h) / 1080.0;
    // La ligne d'herbe, un peu plus haut que les pieds.
    let g = y0 + h * 0.7;
    for (i, c) in [0x8FD3F2, 0xA6DDF4, 0xBFE7F6, 0xD8F0F7].iter().enumerate() {
        put(rect(x0, y0 + (g - y0) * i as f32 * 0.25, x1, y1), *c);
    }
    put(oval(x1 - w * 0.16, y0 + h * 0.13, 74.0 * u, 74.0 * u), 0xFFE9A3);
    for (i, (x, y, s)) in [(0.12, 0.12, 1.0), (0.52, 0.2, 0.75), (0.83, 0.07, 0.6)].into_iter().enumerate() {
        let span = w + 500.0 * u;
        let x = x0 - 250.0 * u + (x * span + t * (13.0 + 5.0 * i as f32) * u).rem_euclid(span);
        let y = y0 + h * y;
        for (dx, dy, r) in [(-78.0, 12.0, 42.0), (-26.0, -16.0, 58.0), (40.0, -4.0, 50.0), (88.0, 16.0, 36.0)] {
            put(oval(x + dx * u * s, y + dy * u * s, r * u * s, r * u * s), 0xFFFFFF);
        }
        put(rect(x - 82.0 * u * s, y + 8.0 * u * s, x + 92.0 * u * s, y + 53.0 * u * s), 0xFFFFFF);
    }
    // Les collines au loin.
    for (c, rise, k, off) in [(0x9CC9A4, 215.0, 1.0, 0.4), (0x7DB886, 140.0, 1.7, 2.1)] {
        let mut v: Vec<[f32; 2]> = (0..=60).map(|i| { let f = i as f32 / 60.0; [x0 + w * f, g - rise * u * (0.55 + 0.45 * (f * 5.0 * k + off).sin())] }).collect();
        v.extend([[x1, g + 10.0], [x0, g + 10.0]]);
        put(poly(&v), c);
    }
    // Le bâtiment : deux étages, un toit de tuiles, un porche.
    let bw = (w * 0.37).min(560.0 * u);
    let cx = if w > h { w * 0.06 } else { 0.0 };
    let (l, r, top) = (cx - bw, cx + bw, g - 330.0 * u);
    put(rect(l, top, r, g + 4.0), 0xF6E7CB);
    put(rect(l, g - 170.0 * u, r, g - 156.0 * u), 0xE3CDA6);
    put(rect(l, g - 26.0 * u, r, g + 4.0), 0xD9BF95);
    put(poly(&[[l - 34.0 * u, top + 8.0 * u], [l + 60.0 * u, top - 92.0 * u], [r - 60.0 * u, top - 92.0 * u], [r + 34.0 * u, top + 8.0 * u]]), 0xC8553D);
    put(poly(&[[l - 34.0 * u, top + 8.0 * u], [l - 18.0 * u, top - 10.0 * u], [r + 18.0 * u, top - 10.0 * u], [r + 34.0 * u, top + 8.0 * u]]), 0xA9432F);
    let n = ((bw * 2.0) / (128.0 * u)).floor().max(3.0) as i32;
    for i in 0..n {
        let x = l + bw * 2.0 * (i as f32 + 0.5) / n as f32;
        if (x - cx).abs() < 95.0 * u {
            continue;
        }
        for y in [top + 46.0 * u, g - 128.0 * u] {
            put(rect(x - 35.0 * u, y - 6.0 * u, x + 35.0 * u, y + 88.0 * u), 0xFFFFFF);
            put(rect(x - 28.0 * u, y, x + 28.0 * u, y + 80.0 * u), 0x5F93B5);
            put(poly(&[[x - 28.0 * u, y + 52.0 * u], [x + 12.0 * u, y], [x + 28.0 * u, y], [x - 28.0 * u, y + 72.0 * u]]), 0x86B4CF);
            put(rect(x - 3.0 * u, y, x + 3.0 * u, y + 80.0 * u), 0xFFFFFF);
        }
    }
    let m = u32::from(main.r) << 16 | u32::from(main.g) << 8 | u32::from(main.b);
    put(rect(cx - 104.0 * u, g - 196.0 * u, cx + 104.0 * u, g + 4.0), 0xFFF6E4);
    put(poly(&[[cx - 132.0 * u, g - 190.0 * u], [cx, g - 272.0 * u], [cx + 132.0 * u, g - 190.0 * u]]), m);
    put(rect(cx - 56.0 * u, g - 140.0 * u, cx + 56.0 * u, g + 4.0), 0x6A4632);
    put(rect(cx - 3.0 * u, g - 140.0 * u, cx + 3.0 * u, g + 4.0), 0x4D3223);
    for s in [-1.0, 1.0] {
        put(rect(cx + s * 88.0 * u - 11.0 * u, g - 190.0 * u, cx + s * 88.0 * u + 11.0 * u, g + 4.0), 0xFFFFFF);
    }
    // L'herbe, l'allée, les arbres.
    put(rect(x0, g, x1, y1), 0x8CC56B);
    put(rect(x0, g + (y1 - g) * 0.62, x1, y1), 0x7FB85F);
    put(poly(&[[cx - 60.0 * u, g], [cx + 60.0 * u, g], [cx + w * 0.42, y1], [cx - w * 0.42, y1]]), 0xEBCB9A);
    put(poly(&[[cx - 60.0 * u, g], [cx - 48.0 * u, g], [cx - w * 0.37, y1], [cx - w * 0.42, y1]]), 0xD9B47F);
    put(poly(&[[cx + 60.0 * u, g], [cx + 48.0 * u, g], [cx + w * 0.37, y1], [cx + w * 0.42, y1]]), 0xD9B47F);
    for (x, s) in [(x0 + w * 0.07, 1.1), (x1 - w * 0.06, 1.25), (x0 + w * 0.2, 0.75)] {
        let s = s * u;
        let y = g + 26.0 * s;
        let lean = (t * 0.9 + x * 0.01).sin() * 5.0 * s;
        put(oval(x, y, 92.0 * s, 13.0 * s), 0x6FA653);
        put(poly(&[[x - 17.0 * s, y], [x - 10.0 * s, y - 190.0 * s], [x + 10.0 * s, y - 190.0 * s], [x + 17.0 * s, y]]), 0x8A5A3B);
        for (dx, dy, r, c) in [(-62.0, -196.0, 74.0, 0x3F8F55), (62.0, -196.0, 74.0, 0x3F8F55), (0.0, -268.0, 92.0, 0x4BA163), (-20.0, -290.0, 52.0, 0x63B679)] {
            put(oval(x + dx * s + lean * (-dy / 200.0), y + dy * s, r * s, r * s), c);
        }
    }
    out
}
