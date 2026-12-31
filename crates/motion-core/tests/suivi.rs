//! Un calque accroché à un objet d'une vidéo reste dessus dans l'image finale. La vidéo d'essai montre un carré
//! qui se promène sur un décor (voir `tools/videos.py`) ; le calque est un petit rond rouge.

use motion_core::export::{self, Settings};
use motion_core::render::{Options, render};
use motion_core::video::{For, Mark};
use motion_core::{
    Aspect, Asset, Color, Fill, Follow, ImageProps, Kind, LabelProps, Layer, Mount, MountStyle, Project, Scene, ShapeKind, ShapeProps, Take, Vec2, Video, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RED: Color = Color::hex(0xFF0000);

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
}

/// Milieu du carré à l'image `n`, en proportion.
fn square(n: f64) -> (f32, f32) {
    let y = 68.0 + 20.0 * (n / 10.0).sin();
    ((50.0 + 2.0 * n as f32) / 240.0, y as f32 / 136.0)
}

fn mark(n: usize) -> Mark {
    let (x, y) = square(n as f64);
    Mark { at: n as f64 / 60.0, x, y }
}

fn clip(id: u64, asset: u64, size: Vec2, start: f64, end: f64, take: Take) -> Layer {
    let kind = Kind::Image(ImageProps { video: Some(take), ..ImageProps::new(asset, size) });
    Layer { pos: vec2(960.0, 540.0).into(), ..Layer::new(id, "film", kind, start, end) }
}

fn dot(id: u64, on: u64, marks: Vec<Mark>) -> Layer {
    let kind = Kind::Shape(ShapeProps::new(ShapeKind::Ellipse, 40.0, 40.0));
    let follow = Some(Follow { on, marks, grow: false });
    Layer { fill: Fill::solid(RED), follow, ..Layer::new(id, "rond", kind, 0.0, 1.0) }
}

/// Une scène d'une seconde : le film (1), et un rond accroché au carré (2).
fn project(name: &str) -> Project {
    let mut p = Project::empty("essai", 1920, 1080);
    p.next_id = 100;
    p.videos.insert(50, Arc::new(Video::open(&file(name)).unwrap()));
    let mut s = Scene::new(10, "Scène", 1.0, Fill::solid(Color::BLACK));
    s.layers = vec![clip(1, 50, vec2(1200.0, 680.0), 0.0, 1.0, Take::default()), dot(2, 1, vec![mark(30)])];
    p.scenes.push(s);
    p
}

fn seek(p: &Project) {
    let times = (0..=(p.duration() * 60.0) as usize).map(|k| k as f64 / 60.0);
    let quests = p.quests(times);
    for (id, v) in &p.videos {
        v.find_paths(For::Preview, quests[id].clone(), None);
        let since = Instant::now();
        while v.paths_progress(For::Preview).is_some() {
            assert!(since.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(v.paths_error(), None);
    }
}

/// Milieu de ce qui est rouge dans l'image, en points du projet.
fn red(p: &Project, t: f64) -> Option<(f32, f32)> {
    let pm = render(p, t, &Options::fit(p, p.width / 2));
    let (mut x, mut y, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for (i, c) in pm.pixels().iter().enumerate() {
        if c.red() > 200 && c.green() < 60 && c.blue() < 60 {
            (x, y, n) = (x + (i % pm.width() as usize) as f64, y + (i / pm.width() as usize) as f64, n + 1.0);
        }
    }
    (n > 40.0).then(|| (((x / n + 0.5) * 2.0) as f32, ((y / n + 0.5) * 2.0) as f32))
}

/// Écart entre le rond et la place où devrait être le carré.
fn off(p: &Project, t: f64, want: (f32, f32)) -> f32 {
    let (x, y) = red(p, t).unwrap_or_else(|| panic!("rien de rouge à {t}"));
    (x - want.0).hypot(y - want.1)
}

fn film(p: &mut Project) -> &mut Layer {
    &mut p.scenes[0].layers[0]
}

#[test]
fn a_layer_stays_on_the_thing_it_follows() {
    for name in ["suivi.mp4", "suivi-telephone.mp4"] {
        let p = project(name);
        seek(&p);
        for n in [2.0, 13.0, 30.0, 44.0, 49.0] {
            let (x, y) = square(n);
            let gap = off(&p, (n + 0.3) / 60.0, (360.0 + x * 1200.0, 200.0 + y * 680.0));
            assert!(gap < 12.0, "{name} image {n} : {gap}");
        }
    }
}

#[test]
fn moving_the_video_moves_what_is_attached() {
    let mut p = project("suivi.mp4");
    let turn = 20f32.to_radians();
    film(&mut p).pos = vec2(700.0, 400.0).into();
    film(&mut p).rot = 20.0.into();
    film(&mut p).scale = vec2(0.5, 0.5).into();
    p.scenes[0].layers[1].pos = vec2(30.0, -20.0).into();
    seek(&p);
    for n in [5.0, 25.0, 50.0] {
        let (x, y) = square(n);
        let (dx, dy) = ((x - 0.5) * 600.0, (y - 0.5) * 340.0);
        let want = (700.0 + dx * turn.cos() - dy * turn.sin() + 30.0, 400.0 + dx * turn.sin() + dy * turn.cos() - 20.0);
        let gap = off(&p, (n + 0.3) / 60.0, want);
        assert!(gap < 8.0, "image {n} : {gap}");
    }
}

#[test]
fn a_frame_that_crops_the_picture_keeps_the_link() {
    let mut p = project("suivi.mp4");
    let Kind::Image(i) = &mut film(&mut p).kind else { panic!() };
    // Un cadre carré ne montre que le milieu de l'image.
    i.size = vec2(700.0, 700.0).into();
    i.mount = Some(Mount::new(MountStyle::Border));
    seek(&p);
    let window = i_window(&p);
    let side = window.3 - window.1;
    for n in [15.0, 30.0, 45.0] {
        let (x, y) = square(n);
        let full = side * 240.0 / 136.0;
        let want = (window.0 + side / 2.0 + (x - 0.5) * full, window.1 + y * side);
        let gap = off(&p, (n + 0.3) / 60.0, want);
        assert!(gap < 14.0, "image {n} : {gap}");
    }
}

/// Fenêtre du cadre, en points du projet.
fn i_window(p: &Project) -> (f32, f32, f32, f32) {
    let Kind::Image(i) = &p.scenes[0].layers[0].kind else { panic!() };
    let b = i.mount.as_ref().unwrap().window(motion_core::geom::Box2::centered(700.0, 700.0));
    (960.0 + b.x0, 540.0 + b.y0, 960.0 + b.x1, 540.0 + b.y1)
}

#[test]
fn a_video_cut_in_two_or_slowed_down_is_still_followed() {
    let mut p = project("suivi.mp4");
    let second = film(&mut p).split(0.5, 3).unwrap();
    film(&mut p).pos = vec2(900.0, 540.0).into();
    p.scenes[0].layers.insert(1, second);
    seek(&p);
    for (n, shift) in [(10.0, -60.0), (28.0, -60.0), (31.0, 0.0), (50.0, 0.0)] {
        let (x, y) = square(n);
        let gap = off(&p, (n + 0.3) / 60.0, (360.0 + shift + x * 1200.0, 200.0 + y * 680.0));
        assert!(gap < 12.0, "image {n} : {gap}");
    }
    let mut p = project("suivi.mp4");
    film(&mut p).take_mut().unwrap().speed = 0.5;
    seek(&p);
    for n in [10.0, 25.0, 40.0] {
        let (x, y) = square(n / 2.0);
        let gap = off(&p, (n + 0.3) / 60.0, (360.0 + x * 1200.0, 200.0 + y * 680.0));
        assert!(gap < 12.0, "image {n} : {gap}");
    }
}

#[test]
fn what_is_lost_fades_away() {
    let mut p = project("suivi.mp4");
    p.scenes[0].duration = 1.5;
    p.scenes[0].layers.iter_mut().for_each(|l| l.end = 1.5);
    seek(&p);
    assert!(red(&p, 0.7).is_some() && red(&p, 1.1).is_none() && red(&p, 1.4).is_none());
    // Hors du passage montré par la vidéo, il n'y a rien à suivre non plus.
    let mut p = project("suivi.mp4");
    film(&mut p).end = 0.5;
    seek(&p);
    assert!(red(&p, 0.4).is_some() && red(&p, 0.6).is_none());
}

#[test]
fn a_layer_may_grow_with_the_thing() {
    let mut p = project("suivi.mp4");
    p.scenes[0].layers[1].follow.as_mut().unwrap().grow = true;
    seek(&p);
    // Le carré garde sa taille : le rond aussi.
    let l = motion_core::follow::resolve(&p, &p.scenes[0].layers[1], 0.4);
    assert!((l.scale.at(0.0).x - 1.0).abs() < 0.06 && l.follow.is_none(), "{:?}", l.scale);
}

#[test]
fn a_photo_can_carry_too() {
    let mut p = project("suivi.mp4");
    let photo = p.keep_asset(Arc::new(Asset::plain(tiny_skia::Pixmap::new(400, 200).unwrap())));
    let kind = Kind::Image(ImageProps::new(photo, vec2(800.0, 400.0)));
    let mut l = Layer::new(4, "photo", kind, 0.0, 1.0);
    l.pos.v = vec2(500.0, 500.0);
    l.pos.put_key(0.0, vec2(500.0, 500.0));
    l.pos.put_key(1.0, vec2(900.0, 500.0));
    p.scenes[0].layers[0] = l;
    p.scenes[0].layers[1].follow = Some(Follow { on: 4, marks: vec![Mark { at: 0.0, x: 0.75, y: 0.25 }], grow: false });
    for (t, x) in [(0.0, 700.0), (1.0 - 1e-3, 1100.0)] {
        assert!(off(&p, t, (x, 400.0)) < 3.0, "{:?}", red(&p, t));
    }
    // Rien à chercher dans une photo.
    assert!(p.quests([0.0, 0.5].into_iter()).values().all(Vec::is_empty));
}

#[test]
fn a_click_on_the_picture_finds_the_spot_and_back() {
    let mut p = project("suivi.mp4");
    film(&mut p).rot = 30.0.into();
    film(&mut p).tilt_y = 25.0.into();
    let l = &p.scenes[0].layers[0];
    for at in [(0.2, 0.3), (0.9, 0.85), (0.5, 0.5)] {
        let (x, y) = motion_core::follow::spot_at(&p, l, 0.3, at);
        let (u, v) = motion_core::follow::source_at(&p, l, 0.3, (x, y)).unwrap();
        assert!((u - at.0).abs() < 1e-3 && (v - at.1).abs() < 1e-3, "{at:?} {u} {v}");
    }
    assert!(motion_core::follow::source_at(&p, l, 0.3, (10.0, 10.0)).is_none());
}

#[test]
fn the_link_survives_copies_and_a_new_format() {
    let mut p = project("suivi.mp4");
    let s = p.clone_scene(0);
    assert_eq!(s.layers[1].follow.as_ref().unwrap().on, s.layers[0].id);
    assert_ne!(s.layers[0].id, 1);
    p.scenes.push(s);
    let mut other = Project::fresh(Aspect::Tall);
    let ids = other.lay(p.clone(), 5.0, false);
    let led = other.layers().filter_map(|l| l.follow.as_ref()).map(|f| f.on).collect::<Vec<_>>();
    assert!(led.len() == 2 && led[0] != led[1] && led.iter().all(|id| ids.contains(id)));
    seek(&other);
    // Le rond est toujours sur le carré, dans une vidéo centrée, aussi grande que le permettent les marges.
    let film = other.layer(led[1]).unwrap();
    let (k, c) = (film.scale.v.x, film.pos.v);
    assert!((1200.0 * k - 972.0).abs() < 1.0 && (c.x - 540.0).abs() < 1.0 && (c.y - 960.0).abs() < 1.0, "{k} {c:?}");
    let (x, y) = square(30.0);
    let want = (c.x + (x - 0.5) * 1200.0 * k, c.y + (y - 0.5) * 680.0 * k);
    assert!(off(&other, 6.0 + 30.3 / 60.0, want) < 8.0);
}

#[test]
fn a_missing_video_or_link_is_no_drama() {
    let mut p = project("suivi.mp4");
    p.videos.insert(50, Arc::new(Video::lost("nulle/part.mp4".into(), 240, 136, 1.5)));
    let (x, y) = square(30.0);
    // Sans fichier, le rond reste où il a été posé.
    assert!(off(&p, 0.2, (360.0 + x * 1200.0, 200.0 + y * 680.0)) < 2.0);
    // Deux calques accrochés l'un à l'autre ne tournent pas en rond.
    p.scenes[0].layers[0].follow = Some(Follow { on: 2, marks: vec![mark(3)], grow: false });
    render(&p, 0.2, &Options::fit(&p, 480));
    // Un projet abîmé : sans vidéo ni point, le calque redevient ordinaire et reste dans l'image.
    let mut p = project("suivi.mp4");
    p.scenes[0].layers.remove(0);
    let q = Project::from_json(&p.to_json().unwrap()).unwrap();
    assert!(q.scenes[0].layers[0].follow.is_none());
    assert!(off(&q, 0.2, (960.0, 540.0)) < 2.0);
}

#[test]
fn a_followed_layer_is_saved_and_an_ordinary_one_writes_nothing_more() {
    let p = project("suivi.mp4");
    let s = p.to_json().unwrap();
    let q = Project::from_json(&s).unwrap();
    assert_eq!(p, q);
    assert_eq!(s.matches("\"follow\"").count(), 1);
}

#[test]
fn the_export_waits_for_the_path() {
    let p = project("suivi.mp4");
    let dir = std::env::temp_dir().join(format!("md-suivi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("essai.mp4");
    export::run(&p, &Settings { side: 540, fps: 30, ..Settings::default() }, &out, &Default::default()).unwrap();
    let v = Video::open(&out).unwrap();
    for n in [4.0, 30.0, 52.0] {
        let a = v.picture((n + 0.5) / 60.0, 1.0).unwrap();
        let (mut sx, mut sy, mut k) = (0.0, 0.0, 0.0);
        for (i, c) in a.image.pixels().iter().enumerate() {
            if c.red() > 170 && c.green() < 90 {
                (sx, sy, k) = (sx + (i as u32 % a.image.width()) as f32, sy + (i as u32 / a.image.width()) as f32, k + 1.0);
            }
        }
        let (x, y) = square((n / 2.0).floor() * 2.0);
        let gap = (sx / k * 2.0 - 360.0 - x * 1200.0).hypot(sy / k * 2.0 - 200.0 - y * 680.0);
        assert!(gap < 14.0, "image {n} : {gap}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

fn label(on: u64) -> Layer {
    let mut props = LabelProps::fresh(vec2(400.0, 700.0), (1920.0, 1080.0));
    (props.title, props.note) = ("Titre".into(), "Seconde ligne".into());
    (props.arm, props.draw_in, props.draw_out) = (vec2(260.0, -180.0), 0.3, 0.2);
    let follow = Some(Follow { on, marks: vec![mark(30)], grow: false });
    Layer { fill: Fill::solid(RED), follow, ..Layer::new(7, "étiquette", Kind::Label(props), 0.0, 0.8) }
}

#[test]
fn a_label_draws_its_dot_its_line_then_its_texts() {
    let mut p = project("suivi.mp4");
    p.scenes[0].layers[1] = label(1);
    seek(&p);
    let l = &p.scenes[0].layers[1];
    let count = |t| motion_core::scene::build(&p, l, t, motion_core::scene::View::new(&p, 1.0)).len();
    // Disque et anneau, puis le trait, le bandeau et son titre, la seconde ligne ; et l'inverse à la fin.
    let steps: Vec<usize> = [0.0, 0.02, 0.1, 0.16, 0.29, 0.5, 0.7, 0.79].map(count).to_vec();
    assert_eq!((steps[0], steps[1], steps[2]), (0, 2, 3));
    assert!(steps.is_sorted_by(|a, b| a <= b) || steps[..6].is_sorted(), "{steps:?}");
    assert!(steps[5] == 6 && steps[6] < 6 && steps[7] <= 3, "{steps:?}");
    // Coupée en deux, elle ne se redessine pas au milieu.
    let mut first = l.clone();
    let second = first.split(0.4, 8).unwrap();
    let at = |l: &Layer, t| motion_core::scene::build(&p, l, t, motion_core::scene::View::new(&p, 1.0)).len();
    assert_eq!((at(&first, 0.39), at(&second, 0.0)), (6, 6));
}

#[test]
fn a_steady_title_stays_put_while_its_dot_follows() {
    let mut p = project("suivi.mp4");
    let mut l = label(1);
    let Kind::Label(props) = &mut l.kind else { panic!() };
    props.pin = Some(vec2(1300.0, 250.0));
    p.scenes[0].layers[1] = l;
    seek(&p);
    // Le bandeau est rouge : son milieu ne bouge pas.
    let (a, b) = (red(&p, 0.35).unwrap(), red(&p, 0.55).unwrap());
    assert!((a.0 - b.0).abs() < 2.0 && (a.1 - b.1).abs() < 2.0 && a.0 > 1300.0, "{a:?} {b:?}");
    let arm = |t| match &motion_core::follow::resolve(&p, &p.scenes[0].layers[1], t).kind {
        Kind::Label(l) => l.arm,
        _ => panic!(),
    };
    assert!((arm(0.35).x - arm(0.55).x - 0.2 * 60.0 * 2.0 / 240.0 * 1200.0).abs() < 8.0);
    // Dans un autre format, il garde sa place dans l'image.
    p.set_size(1080, 1920);
    let c = red(&p, 0.35).unwrap();
    let k = 1080.0 / 1920.0;
    assert!((c.0 - (540.0 + (a.0 - 960.0) * k)).abs() < 4.0 && (c.1 - (960.0 + (a.1 - 540.0) * k)).abs() < 4.0, "{c:?}");
}

#[test]
fn removing_the_video_leaves_the_layer_where_it_was() {
    let mut p = project("suivi.mp4");
    p.scenes[0].layers.push(label(1));
    seek(&p);
    let t = 30.3 / 60.0;
    let places = |p: &Project| -> Vec<_> {
        let own = p.scenes[0].layers.iter().filter(|l| l.id != 1);
        own.map(|l| motion_core::scene::layer_proj(p, l, t).map(50.0, 20.0)).collect()
    };
    let before = places(&p);
    p.unhook_from(0, &[1], t);
    p.scenes[0].layers.remove(0);
    assert!(p.scenes[0].layers.iter().all(|l| l.follow.is_none()));
    let after = places(&p);
    assert!(before.iter().zip(&after).all(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 0.01), "{before:?} {after:?}");
    // S'il reste un morceau de la même vidéo, le lien passe à lui.
    let mut p = project("suivi.mp4");
    let second = film(&mut p).split(0.5, 3).unwrap();
    p.scenes[0].layers.insert(1, second);
    p.unhook_from(0, &[1], 0.2);
    p.scenes[0].layers.remove(0);
    assert_eq!(p.scenes[0].layers[1].follow.as_ref().unwrap().on, 3);
}

#[test]
fn the_colors_of_a_label_are_in_the_palette() {
    let mut p = project("suivi.mp4");
    p.scenes[0].layers = vec![Layer { follow: None, ..label(1) }];
    let all = p.palette();
    assert!([RED, Color::BLACK, Color::WHITE].iter().all(|c| all.contains(c)), "{all:?}");
    p.replace_color(Color::WHITE, Color::hex(0x00FF00));
    assert!(matches!(&p.scenes[0].layers[0].kind, Kind::Label(l) if l.line == Color::hex(0x00FF00)));
}

#[test]
fn a_label_draws_itself_when_its_object_comes_into_view() {
    let mut p = project("suivi.mp4");
    // L'objet n'est montré qu'à partir de 0,3 s : avant, sa vidéo n'est pas encore là.
    film(&mut p).start = 0.3;
    p.scenes[0].layers[1] = label(1);
    seek(&p);
    let l = &p.scenes[0].layers[1];
    let count = |t| motion_core::scene::build(&p, l, t, motion_core::scene::View::new(&p, 1.0)).len();
    assert_eq!([0.1, 0.29, 0.32, 0.4, 0.61].map(count), [0, 0, 2, 3, 6]);
}
