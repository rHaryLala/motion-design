//! Un sujet gardé au milieu de l'écran. Dans la vidéo d'essai, un carré se promène sur un décor (voir
//! `tools/videos.py`) ; un rond rouge accroché au carré dit où il est dans l'image finale.

use motion_core::export::{self, Settings};
use motion_core::render::{Options, render};
use motion_core::video::{For, Mark};
use motion_core::{
    Anim, Asset, Camera, Center, Color, Fill, Follow, ImageProps, Key, Kind, Layer, Mount, MountStyle, Move, Project, Scene, ShapeKind, ShapeProps, Take,
    Vec2, Video, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
}

/// Milieu du carré à l'image `n`, en proportion.
fn square(n: f64) -> (f32, f32) {
    ((50.0 + 2.0 * n as f32) / 240.0, (68.0 + 20.0 * (n / 10.0).sin()) as f32 / 136.0)
}

fn mark(n: usize) -> Mark {
    let (x, y) = square(n as f64);
    Mark { at: n as f64 / 60.0, x, y }
}

/// Une seconde du film dans un projet de cette taille, et le rond rouge accroché au carré.
fn project(w: u32, h: u32, size: Vec2, center: Center) -> Project {
    let mut p = Project::empty("essai", w, h);
    p.next_id = 100;
    p.videos.insert(50, Arc::new(Video::open(&file("suivi.mp4")).unwrap()));
    let mut s = Scene::new(10, "Scène", 1.0, Fill::solid(Color::hex(0x00FF00)));
    let kind = Kind::Image(ImageProps { video: Some(Take::default()), center: Some(center), ..ImageProps::new(50, size) });
    let film = Layer { pos: vec2(w as f32 / 2.0, h as f32 / 2.0).into(), ..Layer::new(1, "film", kind, 0.0, 1.0) };
    let dot = Kind::Shape(ShapeProps::new(ShapeKind::Ellipse, 40.0, 40.0));
    let follow = Some(Follow { on: 1, marks: vec![mark(30)], grow: false });
    s.layers = vec![film, Layer { fill: Fill::solid(Color::hex(0xFF0000)), follow, ..Layer::new(2, "rond", dot, 0.0, 1.0) }];
    p.scenes.push(s);
    p
}

fn on(n: usize) -> Center {
    Center { marks: vec![mark(n)], ..Center::default() }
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

fn image(p: &mut Project) -> &mut ImageProps {
    let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
    i
}

/// Milieu du rond rouge, en points du projet, et nombre de points verts : le fond, qui ne doit jamais se voir.
fn look(p: &Project, t: f64) -> (f32, f32, usize) {
    let pm = render(p, t, &Options::fit(p, p.width / 2));
    let (mut x, mut y, mut n, mut green) = (0.0f64, 0.0f64, 0.0f64, 0);
    for (i, c) in pm.pixels().iter().enumerate() {
        green += (c.green() > 150 && c.red() < 100 && c.blue() < 100) as usize;
        if c.red() > 200 && c.green() < 60 && c.blue() < 60 {
            (x, y, n) = (x + (i % pm.width() as usize) as f64, y + (i / pm.width() as usize) as f64, n + 1.0);
        }
    }
    assert!(n > 40.0, "rien de rouge à {t}");
    (((x / n + 0.5) * 2.0) as f32, ((y / n + 0.5) * 2.0) as f32, green)
}

#[test]
fn the_subject_stays_in_the_middle_of_a_tall_screen() {
    // Une vidéo large qui remplit un écran de téléphone : on n'en voit qu'un tiers, le bon.
    let mut p = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm: 0.0, ..on(30) });
    seek(&p);
    for t in [0.02, 0.2, 0.45, 0.7, 0.78] {
        let (x, y, green) = look(&p, t);
        assert!((x - 540.0).abs() < 25.0 && (y - 960.0).abs() < 60.0 && green == 0, "à {t} : {x}, {y}, {green}");
    }
    // Sans zoom, il reste au milieu dans un sens ; dans l'autre, l'image se voit déjà en entier.
    image(&mut p).center.as_mut().unwrap().zoom = Some(1.0);
    let (x, y, green) = look(&p, 0.27);
    assert!((x - 540.0).abs() < 25.0 && (y - square(16.0).1 * 1920.0).abs() < 40.0 && green == 0, "{x}, {y}, {green}");
}

#[test]
fn at_the_edge_of_the_video_the_picture_still_fills_the_screen() {
    // Écran de mêmes proportions : sans zoom, rien ne peut bouger. Le zoom s'arrête à deux.
    let p = project(1920, 1080, vec2(1920.0, 1088.0), Center { calm: 0.0, ..on(30) });
    seek(&p);
    for t in [0.02, 0.5, 0.78] {
        let (x, y, green) = look(&p, t);
        assert_eq!(green, 0, "à {t}");
        // Au début, le carré est au bord gauche : il ne peut pas arriver tout à fait au milieu.
        let want = if t < 0.1 { 200.0 } else { 25.0 };
        assert!((x - 960.0).abs() < want && (y - 540.0).abs() < 60.0, "à {t} : {x}, {y}");
    }
    let plan = motion_core::center::plan(&p, &p.scenes[0].layers[0]).unwrap();
    assert!(plan.found && plan.done && plan.zoom > 1.8 && plan.zoom <= 2.0, "{plan:?}");
}

#[test]
fn a_framed_video_keeps_its_place() {
    let mut p = project(1920, 1080, vec2(700.0, 700.0), Center { calm: 0.0, ..on(30) });
    p.scenes[0].layers[0].pos = vec2(500.0, 400.0).into();
    image(&mut p).mount = Some(Mount { tape: false, ..Mount::new(MountStyle::Polaroid) });
    seek(&p);
    let window = Mount::new(MountStyle::Polaroid).window(motion_core::geom::Box2::centered(700.0, 700.0)).center();
    for t in [0.1, 0.5, 0.78] {
        let (x, y, _) = look(&p, t);
        assert!((x - 500.0 - window.0).abs() < 25.0 && (y - 400.0 - window.1).abs() < 25.0, "à {t} : {x}, {y}");
    }
    // Penché, le cadre penche toujours.
    p.scenes[0].layers[0].rot = 8.0.into();
    let (x, y, _) = look(&p, 0.5);
    assert!((x - 500.0).abs() < 40.0 && (y - 400.0).abs() < 90.0, "{x}, {y}");
}

#[test]
fn a_calm_window_moves_little_and_smoothly() {
    let jump = |calm: f32| {
        let mut p = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm, zoom: Some(1.0), ..on(30) });
        // La vidéo change brusquement de vitesse : le carré file, puis s'arrête presque.
        p.scenes[0].layers.remove(1);
        seek(&p);
        let plan = motion_core::center::plan(&p, &p.scenes[0].layers[0]).unwrap();
        let x: Vec<f32> = (0..=60).map(|k| plan.look(k as f64 / 60.0).0).collect();
        let speed: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
        speed.windows(2).map(|s| (s[1] - s[0]).abs()).fold(0.0, f32::max)
    };
    let (hard, soft) = (jump(0.0), jump(0.8));
    assert!(soft < hard, "{hard} {soft}");
}

#[test]
fn a_photo_is_framed_on_the_chosen_point() {
    let mut p = project(1080, 1920, vec2(3840.0, 1920.0), Center::default());
    let mut pm = motion_core::tiny_skia::Pixmap::new(400, 200).unwrap();
    for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % 400, i / 400);
        c.copy_from_slice(if x.abs_diff(300) < 8 && y.abs_diff(90) < 8 { &[255, 0, 0, 255] } else { &[90, 90, 90, 255] });
    }
    p.assets.insert(60, Arc::new(Asset::plain(pm)));
    p.scenes[0].layers.remove(1);
    let i = image(&mut p);
    (i.asset, i.video, i.center) = (60, None, Some(Center { marks: vec![Mark { at: 0.0, x: 0.75, y: 0.45 }], ..Center::default() }));
    let (x, y, green) = look(&p, 0.5);
    assert!((x - 540.0).abs() < 30.0 && (y - 960.0).abs() < 30.0 && green == 0, "{x}, {y}, {green}");
}

#[test]
fn a_moving_camera_never_shows_the_edge() {
    let mut p = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm: 0.2, ..on(30) });
    p.scenes[0].camera = Some(Camera::from(Move::Orbit));
    seek(&p);
    for t in [0.02, 0.3, 0.6, 0.78] {
        let (x, _, green) = look(&p, t);
        assert!(green == 0 && (x - 540.0).abs() < 120.0, "à {t} : {x}, {green}");
    }
}

#[test]
fn a_zooming_layer_and_a_flipped_one_still_work() {
    let mut p = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm: 0.0, ..on(30) });
    let key = |t: f64, v: f32| Key { t, v: vec2(v, v), ease: Default::default() };
    p.scenes[0].layers[0].scale = Anim { v: vec2(1.0, 1.0), keys: vec![key(0.0, 1.0), key(1.0, 1.3)] };
    seek(&p);
    for t in [0.1, 0.6, 0.78] {
        let (x, y, green) = look(&p, t);
        assert!((x - 540.0).abs() < 40.0 && (y - 960.0).abs() < 90.0 && green == 0, "à {t} : {x}, {y}, {green}");
    }
    p.scenes[0].layers[0].scale = vec2(-1.0, 1.0).into();
    let (x, _, green) = look(&p, 0.6);
    assert!((x - 540.0).abs() < 40.0 && green == 0, "{x}, {green}");
}

#[test]
fn an_export_waits_and_shows_what_the_preview_shows() {
    let dir = std::env::temp_dir().join(format!("motion-centre-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Rien n'est encore cherché : l'export doit attendre le trajet entier, même pour une seule image.
    let p = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm: 0.3, ..on(30) });
    export::snapshot(&p, 0.8, &Settings { side: 540, ..Settings::default() }, &dir.join("x.png")).unwrap();
    let a = motion_core::tiny_skia::Pixmap::load_png(dir.join("x.png")).unwrap();
    let q = project(1080, 1920, vec2(3388.0, 1920.0), Center { calm: 0.3, ..on(30) });
    seek(&q);
    let b = render(&q, 0.8, &Options::fit(&q, a.width()));
    let gap = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f32 / a.data().len() as f32;
    assert!((a.width(), a.height()) == (b.width(), b.height()) && gap < 1.5, "{gap}");
    _ = std::fs::remove_dir_all(dir);
}

#[test]
fn it_is_saved_and_a_damaged_file_is_repaired() {
    let p = project(1080, 1920, vec2(3388.0, 1920.0), Center { zoom: Some(1.5), ..on(12) });
    let s = p.to_json().unwrap();
    let mut q = Project::from_json(&s).unwrap();
    assert_eq!(image(&mut q).center, Some(Center { zoom: Some(1.5), ..on(12) }));
    let bad = s.replace("\"zoom\":1.5", "\"zoom\":900.0").replace("\"calm\":0.5", "\"calm\":-3.0");
    let c = image(&mut Project::from_json(&bad).unwrap()).center.clone().unwrap();
    assert_eq!((c.zoom, c.calm), (Some(4.0), 0.0));
    // Un projet d'avant n'en parle pas.
    let mut plain = p.clone();
    image(&mut plain).center = None;
    assert!(!plain.to_json().unwrap().contains("center"));
}
