//! Matières et décors dessinés par le logiciel, et photo peinte au pinceau.

use motion_core::presets::{Motion, Preset};
use motion_core::render::{Options, render};
use motion_core::*;
use std::sync::Arc;
use tiny_skia::Pixmap;

const SIDE: u32 = 500;

fn page(kind: Kind, f: impl Fn(&mut Layer)) -> Project {
    let mut p = Project::empty("t", 1000, 1000);
    p.next_id = 10;
    let mut red = Pixmap::new(80, 60).unwrap();
    red.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
    p.assets.insert(9, Arc::new(Asset::decode("rouge.png", red.encode_png().unwrap()).unwrap()));
    let mut l = Layer::new(1, "x", kind, 0.0, 5.0);
    l.pos = vec2(500.0, 500.0).into();
    f(&mut l);
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::BLACK));
    s.layers.push(l);
    p.scenes.push(s);
    p
}

fn shot(p: &Project, t: f64) -> Pixmap {
    render(p, t, &Options::fit(p, SIDE))
}

fn decor(style: DecorStyle, size: Vec2, count: u32, seed: u32) -> Kind {
    Kind::Decor(DecorProps { style, size, count, scale: 1.0, speed: 0.0, angle: 0.0, seed })
}

/// Pixels choisis : combien, et leur étendue.
fn seen(pm: &Pixmap, pick: impl Fn([u8; 3]) -> bool) -> (usize, [u32; 4]) {
    let (mut n, mut b) = (0, [SIDE, SIDE, 0, 0]);
    for (i, c) in pm.pixels().iter().enumerate() {
        let (x, y) = (i as u32 % SIDE, i as u32 / SIDE);
        if pick([c.red(), c.green(), c.blue()]) {
            n += 1;
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
    }
    (n, b)
}

fn lit(c: [u8; 3]) -> bool {
    c.iter().any(|v| *v > 24)
}

const NEW: [(DecorStyle, u32); 5] =
    [(DecorStyle::Hatch, 60), (DecorStyle::Dots, 10), (DecorStyle::Diamonds, 5), (DecorStyle::Wall, 1), (DecorStyle::Plaster, 1)];

#[test]
fn a_decor_fills_its_frame_and_stays_in_it() {
    for (style, n) in NEW {
        let p = page(decor(style, vec2(600.0, 300.0), n, 4), |_| {});
        let (count, b) = seen(&shot(&p, 1.0), lit);
        assert!(b[0] >= 99 && b[1] >= 174 && b[2] <= 401 && b[3] <= 326, "{style:?} sort de son cadre : {b:?}");
        assert!(b[2] - b[0] > 240 && b[3] - b[1] > 110, "{style:?} ne remplit pas son cadre : {b:?}");
        let all = 300 * 150;
        let part = count as f32 / all as f32;
        let ok = match style {
            DecorStyle::Hatch => 0.05..0.5,
            DecorStyle::Dots => 0.005..0.2,
            DecorStyle::Diamonds => 0.3..1.01,
            _ => 0.2..1.01,
        };
        assert!(ok.contains(&part), "{style:?} : {part}");
    }
}

#[test]
fn the_same_number_gives_the_same_picture() {
    for (style, n) in NEW {
        let of = |seed| shot(&page(decor(style, vec2(900.0, 900.0), n, seed), |_| {}), 1.0);
        assert!(of(5) == of(5), "{style:?}");
        // Une grille de points est la même partout.
        assert!(style == DecorStyle::Dots || of(5) != of(6), "{style:?}");
    }
}

#[test]
fn a_wall_takes_the_colours_of_its_layer() {
    for style in [DecorStyle::Wall, DecorStyle::Plaster] {
        let blue = page(decor(style, vec2(1000.0, 1000.0), 1, 3), |l| {
            l.fill = Fill::linear(Color::hex(0x3060FF), Color::hex(0x101840), 0.0);
        });
        let pm = shot(&blue, 1.0);
        let (mut lo, mut hi) = (255, 0);
        for c in pm.pixels() {
            assert!(c.blue() >= c.red() && c.blue() >= c.green(), "{style:?}");
            (lo, hi) = (lo.min(c.blue()), hi.max(c.blue()));
        }
        // Une matière, pas un aplat.
        assert!(hi - lo > 40, "{style:?} : {lo}..{hi}");
    }
}

#[test]
fn a_hatching_draws_itself_line_by_line() {
    let p = page(decor(DecorStyle::Hatch, vec2(800.0, 800.0), 80, 4), |l| l.enter = Some(Motion::new(Preset::Draw, 2.0)));
    let n = |t| seen(&shot(&p, t), lit).0;
    let (none, some, all) = (n(0.0), n(1.0), n(3.0));
    assert!(none == 0 && some > all / 5 && some < all * 4 / 5, "{none} {some} {all}");
}

fn photo(m: Mount) -> Kind {
    Kind::Image(ImageProps { mount: Some(m), ..ImageProps::new(9, vec2(800.0, 600.0)) })
}

#[test]
fn a_brush_paints_the_photo() {
    let red = |c: [u8; 3]| c[0] > 128;
    let p = page(photo(Mount::new(MountStyle::Brush)), |l| l.enter = Some(Motion::new(Preset::Draw, 2.0)));
    let n = |t| seen(&shot(&p, t), red);
    let (none, some, all) = (n(0.0), n(1.0), n(3.0));
    assert_eq!(none.0, 0);
    assert!(some.0 > all.0 / 5 && some.0 < all.0 * 4 / 5, "{some:?} {all:?}");
    // Le coup de pinceau garde le cœur de la photo, va jusqu'à ses bords et pas au-delà.
    let part = all.0 as f32 / (400.0 * 300.0);
    assert!((0.5..0.92).contains(&part), "{part}");
    let b = all.1;
    assert!(b[0] >= 49 && b[1] >= 99 && b[2] <= 451 && b[3] <= 401 && b[2] - b[0] > 370 && b[3] - b[1] > 270, "{b:?}");
    // Sans animation, tout est peint dès le début, quelle que soit la forme du cadre.
    for (w, h) in [(300.0, 900.0), (900.0, 200.0), (40.0, 40.0)] {
        let kind = Kind::Image(ImageProps { mount: Some(Mount::new(MountStyle::Brush)), ..ImageProps::new(9, vec2(w, h)) });
        let (k, _) = seen(&shot(&page(kind, |_| {}), 0.0), red);
        assert!(k as f32 > w * h / 4.0 * 0.45, "{w} × {h} : {k}");
    }
}

#[test]
fn a_scribble_is_drawn_by_hand() {
    let of = |seed: u32, t: f64| {
        let s = ShapeProps { sides: seed, inner: 0.3, ..ShapeProps::new(ShapeKind::Scribble, 600.0, 200.0) };
        let p = page(Kind::Shape(s), |l| l.enter = Some(Motion::new(Preset::Draw, 2.0)));
        shot(&p, t)
    };
    let (half, all) = (seen(&of(2, 0.9), lit), seen(&of(2, 3.0), lit));
    assert!(half.0 > 50 && half.0 < all.0 * 3 / 4, "{half:?} {all:?}");
    assert!(of(2, 3.0) != of(3, 3.0));
}
