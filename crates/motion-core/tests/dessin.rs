//! « Tracé » sur une image : ses traits se dessinent, puis elle apparaît.

use motion_core::presets::{Motion, Preset};
use motion_core::render::{Options, render};
use motion_core::*;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Un carré rouge plein, entouré de vide, dans une image de 400 × 200.
fn logo() -> Asset {
    let mut pm = Pixmap::new(400, 200).unwrap();
    for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        if (100..300).contains(&(i % 400)) && (50..150).contains(&(i / 400)) {
            d.copy_from_slice(&[200, 30, 30, 255]);
        }
    }
    Asset::plain(pm)
}

fn page(f: impl Fn(&mut Layer, &mut ImageProps)) -> Project {
    let mut p = Project::empty("t", 1000, 500);
    p.next_id = 10;
    p.assets.insert(9, Arc::new(logo()));
    let mut i = ImageProps::new(9, vec2(800.0, 400.0));
    let mut l = Layer::new(1, "x", Kind::Decor(DecorProps { style: DecorStyle::Dots, size: vec2(1.0, 1.0), count: 1, scale: 1.0, speed: 0.0, angle: 0.0, seed: 0 }), 0.0, 5.0);
    (l.pos, l.enter) = (vec2(500.0, 250.0).into(), Some(Motion::new(Preset::Draw, 2.0)));
    f(&mut l, &mut i);
    l.kind = Kind::Image(i);
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::BLACK));
    s.layers.push(l);
    p.scenes.push(s);
    p
}

fn shot(p: &Project, t: f64) -> Pixmap {
    render(p, t, &Options::fit(p, 1000))
}

fn red(pm: &Pixmap, x: u32, y: u32) -> u8 {
    pm.pixel(x, y).unwrap().red()
}

#[test]
fn the_lines_come_first_and_the_picture_after() {
    let p = page(|_, _| {});
    let lit = |t: f64| shot(&p, t).pixels().iter().filter(|p| p.red() > 60).count();
    assert_eq!(lit(0.0), 0);
    // Au milieu : un trait fin sur le bord du carré, rien dedans.
    let half = shot(&p, 0.5);
    assert!(lit(0.5) > 100 && lit(0.5) < 12_000, "{}", lit(0.5));
    assert_eq!(red(&half, 500, 250), 0);
    // À la fin : l'image seule, exactement.
    let still = page(|l, _| l.enter = None);
    assert_eq!(shot(&p, 3.0).data(), shot(&still, 3.0).data());
}

#[test]
fn the_pencil_can_be_chosen_and_a_cropped_picture_stays_in_its_frame() {
    let blue = page(|l, _| l.stroke = Some(Stroke { color: Color::hex(0x0000FF), width: 6.0 }));
    let pm = shot(&blue, 0.5);
    assert!(pm.pixels().iter().any(|p| p.blue() > 200) && pm.pixels().iter().all(|p| p.red() < 60));
    // Zoomée trois fois, on ne voit plus que l'intérieur du carré : ses bords sont dehors.
    let crop = page(|_, i| {
        i.size = vec2(400.0, 300.0).into();
        i.mount = Some(Mount { zoom: 1.0, ..Mount::new(MountStyle::Full) });
    });
    let pm = shot(&crop, 0.5);
    for (i, p) in pm.pixels().iter().enumerate() {
        let (x, y) = (i % 1000, i / 1000);
        if !(299..=701).contains(&x) || !(99..=401).contains(&y) {
            assert_eq!(p.red(), 0, "{x} {y}");
        }
    }
}
