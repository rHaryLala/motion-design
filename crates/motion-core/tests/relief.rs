//! Une image plate éclairée comme un objet en relief.

use motion_core::render::{Options, render};
use motion_core::*;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Un disque gris au milieu d'une image vide.
fn disc() -> Asset {
    let mut pm = Pixmap::new(400, 400).unwrap();
    for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % 400) as f32 - 199.5, (i / 400) as f32 - 199.5);
        if x.hypot(y) < 150.0 {
            d.copy_from_slice(&[128, 128, 128, 255]);
        }
    }
    Asset::plain(pm)
}

fn page(f: impl Fn(&mut Layer, &mut ImageProps)) -> Project {
    let mut p = Project::empty("t", 800, 800);
    p.next_id = 10;
    p.assets.insert(9, Arc::new(disc()));
    let mut i = ImageProps { relief: Some(Relief::default()), ..ImageProps::new(9, vec2(800.0, 800.0)) };
    let mut l = Layer::new(1, "x", Kind::Text(TextProps::new("x", "Inter", 400, 10.0)), 0.0, 5.0);
    l.pos = vec2(400.0, 400.0).into();
    f(&mut l, &mut i);
    l.kind = Kind::Image(i);
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::BLACK));
    s.layers.push(l);
    p.scenes.push(s);
    p
}

fn shot(p: &Project, t: f64) -> Pixmap {
    render(p, t, &Options::fit(p, 800))
}

/// Clarté moyenne autour d'un point.
fn luma(pm: &Pixmap, x: u32, y: u32) -> f32 {
    let list = (x - 3..x + 3).flat_map(|x| (y - 3..y + 3).map(move |y| (x, y)));
    list.map(|(x, y)| pm.pixel(x, y).unwrap().green() as f32).sum::<f32>() / 36.0
}

fn lit(i: &mut ImageProps) -> &mut Relief {
    i.relief.as_mut().unwrap()
}

#[test]
fn the_edge_facing_the_light_is_brighter_and_the_flat_keeps_its_colour() {
    // Le bord du disque est à 300 points du centre ; la lumière vient de la droite, puis de la gauche.
    for (angle, bright, dark) in [(90.0, 690, 110), (-90.0, 110, 690)] {
        let pm = shot(&page(|_, i| lit(i).angle = angle.into()), 1.0);
        let (a, b, mid) = (luma(&pm, bright, 400), luma(&pm, dark, 400), luma(&pm, 400, 400));
        assert!(a > mid + 15.0 && b < mid - 15.0, "{angle} : {a} {mid} {b}");
        assert!((mid - 128.0).abs() < 8.0, "{mid}");
    }
}

#[test]
fn the_light_can_move_and_stays_put_when_the_picture_turns() {
    let p = page(|_, i| {
        lit(i).angle.set(0.0, -90.0, true);
        lit(i).angle.set(2.0, 90.0, true);
    });
    let side = |p: &Project, t: f64| luma(&shot(p, t), 690, 400) - luma(&shot(p, t), 110, 400);
    assert!(side(&p, 0.0) < -20.0 && side(&p, 2.0) > 20.0);
    // L'image tourne d'un demi-tour : le côté éclairé reste celui de la lumière.
    let turned = page(|l, i| (l.rot, lit(i).angle) = (180.0.into(), 90.0.into()));
    assert!(side(&turned, 1.0) > 20.0);
}

#[test]
fn darkness_hides_the_far_side_and_height_zero_is_flat() {
    let dark = shot(&page(|_, i| (lit(i).dim, lit(i).angle) = (1.0, 90.0.into())), 1.0);
    let clear = shot(&page(|_, i| lit(i).angle = 90.0.into()), 1.0);
    assert!(luma(&dark, 200, 400) < luma(&clear, 200, 400) * 0.6);
    assert!(luma(&dark, 600, 400) > luma(&clear, 600, 400) * 0.8);
    let flat = shot(&page(|_, i| lit(i).height = 0.0), 1.0);
    assert!((luma(&flat, 690, 400) - luma(&flat, 110, 400)).abs() < 2.0);
}

#[test]
fn a_tilted_picture_shows_its_thickness() {
    let red = Color::hex(0xFF0000);
    let of = |tilt: f32| {
        let p = page(|l, _| (l.tilt_y, l.extrude) = (tilt.into(), Some(Extrude { depth: 80.0, color: red })));
        shot(&p, 1.0).pixels().iter().filter(|p| p.red() > 90 && p.green() < 20).count()
    };
    assert!(of(0.0) < 1500 && of(35.0) > 5000, "{} {}", of(0.0), of(35.0));
}
