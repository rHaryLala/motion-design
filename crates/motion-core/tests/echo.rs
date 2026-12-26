//! Un mot répété au-dessus de lui-même, coupé de plus en plus haut.

use motion_core::presets::{Motion, Preset};
use motion_core::render::{Options, render};
use motion_core::*;
use tiny_skia::Pixmap;

fn page(echo: Option<Echo>, enter: Option<Motion>) -> Project {
    let mut p = Project::empty("t", 1000, 1000);
    p.next_id = 10;
    let t = TextProps { echo, ..TextProps::new("EH", "Bebas Neue", 400, 240.0) };
    let mut l = Layer::new(1, "x", Kind::Text(t), 0.0, 5.0);
    (l.pos, l.enter) = (vec2(500.0, 700.0).into(), enter);
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::BLACK));
    s.layers.push(l);
    p.scenes.push(s);
    p
}

fn shot(p: &Project, t: f64) -> Pixmap {
    render(p, t, &Options::fit(p, 1000))
}

/// Bandes de lignes où il y a quelque chose : (haut, bas).
fn bands(pm: &Pixmap) -> Vec<(usize, usize)> {
    let lit = |y: usize| pm.pixels()[y * 1000..][..1000].iter().any(|p| p.red() > 60);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for y in (0..1000).filter(|y| lit(*y)) {
        match out.last_mut() {
            Some(b) if b.1 + 1 == y => b.1 = y,
            _ => out.push((y, y)),
        }
    }
    out
}

const E: Echo = Echo { count: 2, cut: 0.6 };

#[test]
fn the_copies_show_the_top_of_the_letters() {
    let pm = shot(&page(Some(E), None), 1.0);
    let b = bands(&pm);
    assert_eq!(b.len(), 3, "{b:?}");
    let tall = |i: usize| (b[i].1 - b[i].0 + 1) as f32;
    // Le mot entier en bas, à sa place habituelle ; au-dessus, 60 % puis 36 %.
    assert_eq!(b[2], bands(&shot(&page(None, None), 1.0))[0]);
    assert!((tall(1) / tall(2) - 0.6).abs() < 0.03 && (tall(0) / tall(2) - 0.36).abs() < 0.03, "{b:?}");
    // Ce qu'on en voit est bien le haut des lettres.
    let row = |y: usize| -> Vec<bool> { pm.pixels()[y * 1000..][..1000].iter().map(|p| p.red() > 128).collect() };
    for d in [8, 30, 50] {
        assert!(row(b[0].0 + d) == row(b[2].0 + d) && row(b[1].0 + d) == row(b[2].0 + d), "{d}");
    }
}

#[test]
fn the_copies_arrive_one_after_the_other() {
    let p = page(Some(E), Some(Motion::new(Preset::Reveal, 0.4)));
    // Un dévoilement ne déborde jamais de la bande de sa copie.
    let rest = bands(&shot(&p, 3.0));
    for k in 0..14 {
        for b in bands(&shot(&p, k as f64 * 0.05)).into_iter().filter(|b| b.0 < rest[2].0 - 2) {
            assert!(rest.iter().any(|r| b.0 + 2 >= r.0 && b.1 <= r.1 + 2), "{b:?} hors de {rest:?} à {k}");
        }
    }
    let first = bands(&shot(&p, 0.07));
    assert!(first.iter().all(|b| b.0 + 2 >= rest[2].0), "le mot arrive avant ses copies : {first:?}");
    assert_eq!(rest.len(), 3);
}

#[test]
fn an_echo_survives_odd_settings() {
    for (count, cut) in [(0, 0.5), (1, 1.0), (200, 0.99), (3, 0.0), (2, f32::NAN)] {
        let p = page(Some(Echo { count, cut }), None);
        let p = Project::from_json(&p.to_json().unwrap()).unwrap_or(p);
        assert!(!bands(&shot(&p, 1.0)).is_empty(), "{count} {cut}");
    }
    let mut p = page(Some(E), None);
    if let Kind::Text(t) = &mut p.scenes[0].layers[0].kind {
        t.text = " \n".into();
    }
    assert!(bands(&shot(&p, 1.0)).is_empty());
}
