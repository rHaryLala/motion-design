//! Les bandeaux de nom, une fois rendus.

use motion_core::geom::Box2;
use motion_core::render::{Options, render};
use motion_core::*;

const BLUE: Color = Color::hex(0x2246D2);

fn film(style: BannerStyle, f: impl Fn(&mut BannerProps)) -> Project {
    let mut p = Project::empty("essai", 960, 540);
    let mut b = BannerProps::fresh(style, 960.0, 540.0);
    b.logo = Some(p.keep_asset(templates::logo()));
    f(&mut b);
    let mut s = Scene::new(1, "s", 6.0, Fill::solid(Color::hex(0x505050)));
    let mut l = Layer::new(2, "nom", Kind::Banner(b), 0.5, 5.5);
    (l.fill, l.pos) = (Fill::solid(BLUE), vec2(300.0, 270.0).into());
    s.layers.push(l);
    p.scenes.push(s);
    p.next_id = 100;
    p
}

fn frame(p: &Project, t: f64) -> tiny_skia::Pixmap {
    render(p, t, &Options::fit(p, 960))
}

/// Ce qui n'est plus le fond gris.
fn drawn(p: &Project, t: f64) -> (usize, Box2) {
    let px = frame(p, t);
    let (mut n, mut b) = (0, Box2::EMPTY);
    for (i, c) in px.pixels().iter().enumerate() {
        if [c.red(), c.green(), c.blue()].iter().any(|v| v.abs_diff(0x50) > 12) {
            let (x, y) = ((i % 960) as f32, (i / 960) as f32);
            (n, b) = (n + 1, b.union(&Box2::new(x, y, x + 1.0, y + 1.0)));
        }
    }
    (n, b)
}

#[test]
fn it_comes_stays_and_leaves_alone() {
    for (style, name) in BannerStyle::ALL {
        if style == BannerStyle::Offset {
            continue;
        }
        let p = film(style, |_| {});
        let ink = |t: f64| drawn(&p, t).0;
        let full = ink(3.0);
        assert!(full > 3000, "{name} {full}");
        assert_eq!((ink(0.2), ink(0.5), ink(5.6)), (0, 0, 0), "{name}");
        // Il arrive morceau par morceau, puis repart de même.
        let (a, b) = (ink(0.75), ink(1.0));
        assert!(a > 0 && a < b && b < full + 40, "{name} {a} {b} {full}");
        assert!(ink(5.35) < full * 9 / 10 && ink(5.35) > 0, "{name}");
        assert_eq!((full, ink(1.45)), (ink(4.8), full), "{name}");
    }
}

/// Le nom décalé se brouille puis se pose, sans qu'une image saute, et repart en fondu.
#[test]
fn the_offset_name_settles_smoothly_and_fades_away() {
    let p = film(BannerStyle::Offset, |b| b.name = "Prénom NOM".into());
    let still = frame(&p, 3.0);
    let gap = |a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap| a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>();
    let empty = frame(&p, 0.2);
    let whole = gap(&still, &empty);
    assert_eq!(gap(&frame(&p, 0.5), &empty), 0.0);
    assert_eq!((gap(&frame(&p, 2.15), &still), gap(&frame(&p, 4.8), &still)), (0.0, 0.0));
    // Des couleurs qu'il n'a pas au repos, pendant l'arrivée seulement.
    let red = |x: &tiny_skia::Pixmap| x.pixels().iter().filter(|c| c.red() > 180 && c.green() < 90).count();
    assert!(red(&frame(&p, 1.0)) > 100 && red(&still) == 0);
    let film: Vec<_> = (0..=96).map(|i| frame(&p, 0.5 + i as f64 / 60.0)).collect();
    let steps: Vec<f64> = film.windows(2).map(|w| gap(&w[0], &w[1]) / whole).collect();
    assert!(steps.iter().all(|s| *s < 0.2), "une image saute : {steps:.2?}");
    // En partant, il garde sa forme et s'efface.
    let k = |t: f64| gap(&frame(&p, t), &empty) / whole;
    assert!((k(5.2) - 0.5).abs() < 0.06 && k(5.35) < 0.3 && k(5.6) == 0.0, "{} {}", k(5.2), k(5.35));
}

#[test]
fn the_picture_matches_the_frame_shown_in_the_app() {
    for (style, name) in BannerStyle::ALL {
        for right in [false, true] {
            let p = film(style, |b| (b.right, b.name) = (right, "Prénom NOM".into()));
            let mut p = p;
            let from = if right { 660.0 } else { 300.0 };
            p.scenes[0].layers[0].pos.v.x = from;
            let a = motion_core::scene::content_area(&p.scenes[0].layers[0], 2.0);
            let (_, b) = drawn(&p, 3.0);
            let (x0, x1) = (from + a.x0, from + a.x1);
            assert!((b.x0 - x0).abs() < 5.0 && (b.x1 - x1).abs() < 5.0, "{name} {b:?} {x0} {x1}");
            // Rien ne déborde du cadre pendant qu'il entre ou qu'il sort, sauf les accents.
            for t in [0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 5.1, 5.2, 5.3, 5.4] {
                let (n, m) = drawn(&p, t);
                // Ses couleurs s'écartent d'une partie de lettre, pas plus.
                let out = if style == BannerStyle::Offset { 34.0 } else { 5.0 };
                assert!(n == 0 || (m.x0 > x0 - out && m.x1 < x1 + out && m.y0 > 270.0 + a.y0 - 12.0 && m.y1 < 270.0 + a.y1 + 12.0), "{name} {t} {m:?}");
            }
        }
    }
}

#[test]
fn a_white_banner_colour_still_shows_its_text() {
    // Fonction sur une boîte blanche : le texte passe au foncé.
    let mut p = film(BannerStyle::Boxes, |b| b.name = String::new());
    p.scenes[0].layers[0].fill = Fill::solid(Color::WHITE);
    let px = frame(&p, 3.0);
    let dark = px.pixels().iter().filter(|c| c.red() < 60).count();
    assert!(dark > 150, "{dark}");
}

#[test]
fn a_photo_makes_a_round_logo_and_no_logo_leaves_a_plain_disc() {
    let mut p = film(BannerStyle::Emblem, |_| {});
    let photo = p.keep_asset(templates::sample());
    for logo in [Some(photo), None] {
        let Kind::Banner(b) = &mut p.scenes[0].layers[0].kind else { panic!() };
        b.logo = logo;
        let a = motion_core::scene::content_area(&p.scenes[0].layers[0], 2.0);
        let px = frame(&p, 3.0);
        let at = |x: f32, y: f32| px.pixel(x as u32, y as u32).unwrap();
        let d = 540.0 * 0.07 * 2.3;
        let grey = |c: tiny_skia::PremultipliedColorU8| [c.red(), c.green(), c.blue()].iter().all(|v| v.abs_diff(0x50) < 12);
        // Le coin du carré reste vide, le milieu est plein.
        assert!(grey(at(302.0 + a.x0, 272.0 + a.y0)), "{logo:?}");
        assert!(!grey(at(300.0 + d / 2.0, 270.0 + a.y0 + d / 2.0)), "{logo:?}");
    }
}

#[test]
fn it_is_kept_in_the_file_with_its_logo() {
    let mut p = film(BannerStyle::Emblem, |b| (b.name, b.right) = ("Hanitra Rabe".into(), true));
    p.drop_unused_assets();
    assert_eq!(p.assets.len(), 1, "le logo sert");
    let dir = std::env::temp_dir().join(format!("bandeau-{}.motion", std::process::id()));
    p.save(&dir).unwrap();
    let q = Project::load(&dir).unwrap();
    std::fs::remove_file(&dir).unwrap();
    assert_eq!(p.scenes, q.scenes);
    // Ajouté à un autre projet, il retrouve son logo.
    let mut other = Project::empty("autre", 960, 540);
    other.scenes.push(Scene::new(1, "s", 2.0, Fill::solid(Color::BLACK)));
    other.keep_asset(templates::sample());
    other.lay(q, 0.0, false);
    let b = other.layers().find_map(|l| if let Kind::Banner(b) = &l.kind { Some(b) } else { None }).unwrap();
    assert_eq!(other.assets[&b.logo.unwrap()].image.width(), templates::logo().image.width());
}
