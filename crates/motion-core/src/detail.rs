//! Petits signes d'affiche : code-barres, cercle pointillé, coins, cadre à poignées, gribouillis.
//! Ils se dessinent morceau par morceau, au lieu d'être tracés d'un seul trait.

use crate::Within;
use crate::geom::trim;
use crate::model::{ShapeKind, ShapeProps};
use crate::scene::rnd;
use tiny_skia::{LineCap, LineJoin, Path, PathBuilder, Rect, Stroke, Transform};

/// Épaisseur d'un trait, en pixels du projet.
fn thick(s: &ShapeProps) -> f32 {
    (s.inner * 20.0).clamp(0.5, 20.0)
}

/// La part `part` d'un détail de `w` × `h`, centré sur l'origine.
pub fn path(s: &ShapeProps, w: f32, h: f32, part: f32) -> Option<Path> {
    let part = part.clamp(0.0, 1.0);
    if part <= 0.0 {
        return None;
    }
    let t = thick(s).min(w.min(h) / 3.0);
    if s.shape == ShapeKind::Scribble {
        return scribble(s.sides, w, h, t, part);
    }
    let (x0, y0) = (-w / 2.0, -h / 2.0);
    let mut b = PathBuilder::new();
    let mut bar = |x: f32, y: f32, w: f32, h: f32| {
        if let Some(r) = Rect::from_xywh(x, y, w, h).filter(|r| r.width() > 0.0 && r.height() > 0.0) {
            b.push_rect(r);
        }
    };
    // Avancée du morceau `i` sur `n` : ils se suivent en se chevauchant un peu.
    let step = |i: usize, n: usize| {
        let (at, own) = (i as f32 / n as f32 * 0.8, 0.2);
        ((part - at) / own).clamp(0.0, 1.0)
    };
    match s.shape {
        ShapeKind::Barcode => {
            let bars = bars(s.sides, (w / h * 24.0).clamp(24.0, 120.0));
            let k = w / bars.last().map_or(1.0, |b| b.0 + b.1);
            for (i, (x, wide)) in bars.iter().enumerate() {
                bar(x0 + x * k, y0, wide * k, h * step(i, bars.len()));
            }
        }
        ShapeKind::Dotted => {
            let around = std::f32::consts::PI * (w + h) / 2.0;
            let d = thick(s).max(1.0);
            // Un multiple de quatre : un point à chaque bout, le cercle touche ses bords.
            let n = (around / (d * 12.8)).round().clamp(2.0, 60.0) as usize * 4;
            for i in 0..n {
                let r = d / 2.0 * step(i, n);
                let a = std::f32::consts::TAU * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2;
                let (x, y) = (a.cos() * (w - d) / 2.0, a.sin() * (h - d) / 2.0);
                if let Some(o) = Rect::from_ltrb(x - r, y - r, x + r, y + r).filter(|_| r > 0.0) {
                    b.push_oval(o);
                }
            }
        }
        ShapeKind::Corners => {
            // Chaque équerre pousse depuis son coin.
            let arm = (w.min(h) * 0.18 * part).max(t);
            for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0f32)] {
                let mut side = |lx: f32, ly: f32| {
                    let (x, y) = (x0 * sx, y0 * sy);
                    bar(x.min(x + lx * sx), y.min(y + ly * sy), lx, ly);
                };
                side(arm, t);
                side(t, arm);
            }
        }
        ShapeKind::Handles => {
            // Le trait fait le tour ; une poignée se pose à chaque coin atteint.
            let q = (t * 5.0).min(w.min(h) / 3.0);
            let (iw, ih) = (w - q, h - q);
            let (l, u, r, d) = (-iw / 2.0, -ih / 2.0, iw / 2.0, ih / 2.0);
            let mut left = part * 2.0 * (iw + ih);
            let line = t / 2.0;
            let mut pull = |len: f32| {
                let v = left.within(0.0, len);
                left -= len;
                v
            };
            let (a, c, e, f) = (pull(iw), pull(ih), pull(iw), pull(ih));
            bar(l, u - line, a, t);
            bar(r - line, u, t, c);
            bar(r - e, d - line, e, t);
            bar(l - line, d - f, t, f);
            for (x, y, on) in [(l, u, true), (r, u, a >= iw), (r, d, c >= ih), (l, d, e >= iw)] {
                if on {
                    bar(x - q / 2.0, y - q / 2.0, q, q);
                }
            }
        }
        _ => return None,
    }
    b.finish()
}

/// Quelques allers-retours d'un stylo pressé, d'un bout à l'autre de `w` × `h`.
fn scribble(seed: u32, w: f32, h: f32, t: f32, part: f32) -> Option<Path> {
    let turns = 5 + seed % 4;
    let at = |i: u32| {
        let k = i as f32 / turns as f32;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        // Large : il file en travers. Haut : il monte et descend.
        let (along, across) = (side * (0.36 + 0.14 * rnd(seed, i, 0)), k - 0.5 + 0.16 * (rnd(seed, i, 1) - 0.5));
        if w > h * 1.2 { (along * w, across * h) } else { (across * w, along * h) }
    };
    let mut b = PathBuilder::new();
    let first = at(0);
    b.move_to(first.0, first.1);
    for i in 1..=turns {
        let (a, c) = (at(i - 1), at(i));
        // Le trait se courbe un peu : la main tourne autour du poignet.
        let bend = (rnd(seed, i, 2) - 0.5) * 0.2;
        let (dx, dy) = (c.0 - a.0, c.1 - a.1);
        b.quad_to(a.0 + dx / 2.0 - dy * bend, a.1 + dy / 2.0 + dx * bend, c.0, c.1);
    }
    let line = b.finish()?;
    let pen = Stroke { width: t, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let k = line.compute_tight_bounds()?;
    // Le gribouillis entier remplit exactement sa place, épaisseur comprise.
    let (sx, sy) = ((w - t) / k.width().max(1e-3), (h - t) / k.height().max(1e-3));
    let fit = Transform::from_translate(-k.left() - k.width() / 2.0, -k.top() - k.height() / 2.0).post_scale(sx, sy);
    trim(&line.transform(fit)?, part)?.stroke(&pen, 4.0)
}

/// Barres d'un code, (place, largeur) en modules. Il ne code rien : deux numéros différents se voient, c'est tout.
fn bars(seed: u32, modules: f32) -> Vec<(f32, f32)> {
    let (mut x, mut i, mut out) = (0.0, 0, Vec::new());
    // Comme un vrai : deux barres fines à chaque bout.
    for _ in 0..2 {
        out.push((x, 1.0));
        x += 2.0;
    }
    while x < modules - 6.0 {
        let wide = 1.0 + (rnd(seed, i, 0).powi(2) * 3.6).floor();
        out.push((x, wide));
        x += wide + 1.0 + (rnd(seed, i, 1).powi(2) * 3.0).floor();
        i += 1;
    }
    for _ in 0..2 {
        out.push((x, 1.0));
        x += 2.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ShapeKind; 5] =
        [ShapeKind::Barcode, ShapeKind::Dotted, ShapeKind::Corners, ShapeKind::Handles, ShapeKind::Scribble];

    fn draw(k: ShapeKind, w: f32, h: f32, part: f32) -> Option<Path> {
        path(&ShapeProps { inner: 0.2, ..ShapeProps::new(k, w, h) }, w, h, part)
    }

    /// Longueur dessinée : tous les contours mis bout à bout.
    fn ink(p: &Path) -> f32 {
        let mut n = 0.0;
        for s in p.segments() {
            n += matches!(s, tiny_skia::PathSegment::MoveTo(_)) as u32 as f32;
        }
        n
    }

    #[test]
    fn a_detail_fills_its_size_and_never_leaves_it() {
        for k in ALL {
            for (w, h) in [(300.0, 100.0), (900.0, 1600.0), (40.0, 40.0), (12.0, 200.0)] {
                let b = draw(k, w, h, 1.0).unwrap().bounds();
                // Un trait de main se mesure à un pixel près.
                let near = |a: f32, b: f32| (a - b).abs() < if k == ShapeKind::Scribble { 1.0 } else { 0.6 };
                assert!(near(b.width(), w) && near(b.height(), h), "{k:?} {w}×{h} : {b:?}");
                assert!(near(b.left() + b.right(), 0.0) && near(b.top() + b.bottom(), 0.0), "{k:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_detail_draws_itself_piece_by_piece() {
        for k in ALL {
            assert!(draw(k, 400.0, 200.0, 0.0).is_none());
            let (few, all) = (draw(k, 400.0, 200.0, 0.3).unwrap(), draw(k, 400.0, 200.0, 1.0).unwrap());
            let size = |p: &Path| ink(p) * 1000.0 + p.bounds().width() + p.bounds().height();
            if k == ShapeKind::Corners {
                // Les quatre équerres sont là dès le début, plus courtes.
                assert_eq!(ink(&few), ink(&all));
            } else if k == ShapeKind::Scribble {
                // Un seul trait, qui descend.
                assert!(few.bounds().height() < all.bounds().height() * 0.7);
            } else {
                assert!(size(&few) < size(&all) * 0.8, "{k:?}");
            }
        }
    }

    #[test]
    fn the_number_of_a_barcode_decides_its_bars() {
        let of = |n: u32| path(&ShapeProps { sides: n, ..ShapeProps::new(ShapeKind::Barcode, 300.0, 100.0) }, 300.0, 100.0, 1.0).unwrap();
        assert_eq!(of(5), of(5));
        assert_ne!(of(5), of(6));
        assert!((18.0..45.0).contains(&ink(&of(5))), "{}", ink(&of(5)));
    }
}
