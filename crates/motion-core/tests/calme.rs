//! Une vidéo stabilisée. Celle d'essai est filmée par une main qui tremble (voir `hand` dans `tools/videos.py`) : un rond
//! rouge peint sur le décor dit où il se montre dans l'image finale.

use motion_core::export::{self, Settings};
use motion_core::render::{Options, render};
use motion_core::video::{For, Mark};
use motion_core::{Center, Color, Fill, Follow, ImageProps, Kind, Layer, Project, Scene, ShapeKind, ShapeProps, Steady, Take, Video, steady, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
}

/// Les deux secondes et demie d'avant le changement de plan, sur un fond vert qui ne doit jamais se voir.
fn project(name: &str, steady: Option<Steady>) -> Project {
    let v = Arc::new(Video::open(&file(name)).unwrap());
    let (w, h) = (v.width * 4, v.height * 4);
    let mut p = Project::empty("essai", w, h);
    p.next_id = 100;
    p.videos.insert(50, v);
    let mut s = Scene::new(10, "Scène", 2.5, Fill::solid(Color::hex(0x00FF00)));
    let kind = Kind::Image(ImageProps { video: Some(Take::default()), steady, ..ImageProps::new(50, vec2(w as f32, h as f32)) });
    s.layers = vec![Layer { pos: vec2(w as f32 / 2.0, h as f32 / 2.0).into(), ..Layer::new(1, "film", kind, 0.0, 2.5) }];
    p.scenes.push(s);
    p
}

fn wait(p: &Project, late: impl Fn(&Video) -> bool) {
    let since = Instant::now();
    while p.videos.values().any(|v| late(v)) {
        assert!(since.elapsed().as_secs() < 30);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn study(p: &Project) {
    let times = |p: &Project| (0..=(p.duration() * 60.0) as usize).map(|k| k as f64 / 60.0);
    for (id, spans) in p.shaken(times(p)) {
        p.videos[&id].find_sway(For::Preview, &spans, None, None);
    }
    wait(p, |v| v.sway_progress(For::Preview).is_some());
    for (id, quests) in p.quests(times(p)) {
        p.videos[&id].find_paths(For::Preview, quests, None);
    }
    wait(p, |v| v.paths_progress(For::Preview).is_some());
    p.videos.values().for_each(|v| assert_eq!(v.sway_error(), None));
}

/// Milieu de ce qui est rouge, ou bleu, en points du projet, et nombre de points verts.
fn look(p: &Project, t: f64, blue: bool) -> (f64, f64, usize) {
    let pm = render(p, t, &Options::fit(p, p.width));
    let (mut x, mut y, mut n, mut green) = (0.0, 0.0, 0.0, 0);
    for (i, c) in pm.pixels().iter().enumerate() {
        green += (c.green() > 180 && c.red() < 90 && c.blue() < 90) as usize;
        let (own, other) = if blue { (c.blue(), c.red()) } else { (c.red(), c.blue()) };
        let k = (own as f64 - other.max(c.green()) as f64 - 60.0).max(0.0);
        (x, y, n) = (x + k * (i % pm.width() as usize) as f64, y + k * (i / pm.width() as usize) as f64, n + k);
    }
    assert!(n > 40.0, "rien à {t}");
    (x / n, y / n, green)
}

/// Où se montre le rond à chaque image, et sa secousse habituelle : ce qui ne suit pas ses voisines.
fn track(p: &Project) -> (Vec<(f64, f64)>, f64) {
    let all: Vec<(f64, f64)> = (0..74).map(|k| {
        let (x, y, green) = look(p, (k as f64 + 0.5) / 30.0, false);
        assert_eq!(green, 0, "bord visible à l'image {k}");
        (x, y)
    }).collect();
    let sum: f64 = all.windows(5).map(|w| {
        let mean = w.iter().fold((0.0, 0.0), |t, p| (t.0 + p.0 / 5.0, t.1 + p.1 / 5.0));
        (w[2].0 - mean.0).powi(2) + (w[2].1 - mean.1).powi(2)
    }).sum();
    (all, (sum / 70.0).sqrt())
}

fn at(force: f32) -> Option<Steady> {
    Some(Steady { force, still: false })
}

#[test]
fn a_trembling_hand_becomes_a_calm_one() {
    let (raw, rough) = track(&project("tremble.mp4", None));
    let p = project("tremble.mp4", at(0.5));
    // Tant que l'étude n'est pas finie, l'image se montre telle quelle.
    assert!(steady::plan(&p, &p.scenes[0].layers[0]).is_none());
    assert_eq!(look(&p, 0.5, false), look(&project("tremble.mp4", None), 0.5, false));
    study(&p);
    let (soft, calm) = track(&p);
    assert!(rough > 8.0 && calm < rough / 12.0, "{rough} {calm}");
    // La caméra avance toujours : le rond traverse l'écran d'autant.
    let gone = |v: &[(f64, f64)]| v[5..15].iter().map(|p| p.0).sum::<f64>() / 10.0 - v[58..68].iter().map(|p| p.0).sum::<f64>() / 10.0;
    assert!((gone(&raw) - gone(&soft)).abs() < 14.0, "{} {}", gone(&raw), gone(&soft));
}

#[test]
fn a_file_lying_on_its_side_is_steadied_too() {
    let (_, rough) = track(&project("tremble-telephone.mp4", None));
    let p = project("tremble-telephone.mp4", at(0.5));
    study(&p);
    let (_, calm) = track(&p);
    assert!(rough > 8.0 && calm < rough / 12.0, "{rough} {calm}");
}

#[test]
fn like_on_a_tripod() {
    let p = project("tremble.mp4", Some(Steady { still: true, ..Steady::default() }));
    study(&p);
    let plan = steady::plan(&p, &p.scenes[0].layers[0]).unwrap();
    assert!(plan.still && plan.zoom < 1.5, "{plan:?}");
    let (all, _) = track(&p);
    let far = all.iter().map(|q| (q.0 - all[0].0).hypot(q.1 - all[0].1)).fold(0.0, f64::max);
    assert!(far < 3.0, "{far}");
}

#[test]
fn what_is_attached_and_what_is_framed_follow_the_calm_picture() {
    let spot = |p: &Project, t: f64| {
        let (x, y, _) = look(p, t, false);
        Mark { at: t, x: x as f32 / p.width as f32, y: y as f32 / p.height as f32 }
    };
    // Le rond, là où il est dans la vidéo d'origine.
    let mark = Mark { at: 20.0 / 30.0, ..spot(&project("tremble.mp4", None), 20.5 / 30.0) };
    let mut p = project("tremble.mp4", at(0.6));
    let dot = Kind::Shape(ShapeProps::new(ShapeKind::Ellipse, 30.0, 30.0));
    let follow = Some(Follow { on: 1, marks: vec![mark], grow: false });
    p.scenes[0].layers.push(Layer { fill: Fill::solid(Color::hex(0x0000FF)), follow, ..Layer::new(2, "rond", dot, 0.0, 2.5) });
    study(&p);
    for k in [3, 20, 41, 66] {
        let t = (k as f64 + 0.5) / 30.0;
        let (a, b) = (look(&p, t, false), look(&p, t, true));
        assert!((a.0 - b.0).hypot(a.1 - b.1) < 4.0, "à {t} : {a:?} {b:?}");
    }
    // Le même rond, gardé au centre de l'écran.
    let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
    i.center = Some(Center { marks: vec![mark], calm: 0.0, ..Center::default() });
    p.scenes[0].layers.truncate(1);
    study(&p);
    for k in [3, 20, 41, 66] {
        let (x, y, green) = look(&p, (k as f64 + 0.5) / 30.0, false);
        assert!((x - 640.0).abs() < 25.0 && (y - 360.0).abs() < 25.0 && green == 0, "{k} : {x}, {y}, {green}");
    }
}

#[test]
fn a_film_cut_in_two_does_not_jump() {
    let mut p = project("tremble.mp4", at(0.7));
    let (mut a, mut b) = (p.scenes[0].layers[0].clone(), p.scenes[0].layers[0].clone());
    (a.end, b.start, b.id) = (1.2, 1.2, 2);
    let Kind::Image(i) = &mut b.kind else { unreachable!() };
    i.video.as_mut().unwrap().from = 1.2;
    p.scenes[0].layers = vec![a, b];
    study(&p);
    let plan = |k: usize| steady::plan(&p, &p.scenes[0].layers[k]).unwrap();
    assert_eq!(plan(0).zoom, plan(1).zoom);
    let (_, calm) = track(&p);
    let whole = project("tremble.mp4", at(0.7));
    study(&whole);
    assert!((calm - track(&whole).1).abs() < 0.05, "{calm}");
    // Un morceau retiré au milieu : les deux autres vivent leur vie.
    p.scenes[0].layers[0].end = 0.8;
    study(&p);
    let plan = |k: usize| steady::plan(&p, &p.scenes[0].layers[k]).unwrap();
    assert_ne!(plan(0).zoom, plan(1).zoom);
}

#[test]
fn a_slow_motion_stays_calm() {
    let mut p = project("tremble.mp4", at(0.5));
    let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
    i.video = Some(Take { speed: 0.4, ..Take::default() });
    study(&p);
    let all: Vec<_> = (0..60).map(|k| look(&p, 0.2 + k as f64 / 30.0, false)).collect();
    let worst = all.windows(3).map(|w| (w[0].0 + w[2].0 - 2.0 * w[1].0).hypot(w[0].1 + w[2].1 - 2.0 * w[1].1)).fold(0.0, f64::max);
    assert!(worst < 3.0 && all.iter().all(|a| a.2 == 0), "{worst}");
}

#[test]
fn an_export_waits_and_shows_what_the_preview_shows() {
    let dir = std::env::temp_dir().join(format!("motion-calme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = project("tremble.mp4", at(0.8));
    export::snapshot(&p, 1.1, &Settings { side: 720, ..Settings::default() }, &dir.join("x.png")).unwrap();
    let a = motion_core::tiny_skia::Pixmap::load_png(dir.join("x.png")).unwrap();
    let q = project("tremble.mp4", at(0.8));
    study(&q);
    let b = render(&q, 1.1, &Options::fit(&q, a.width()));
    let gap = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f32 / a.data().len() as f32;
    assert!((a.width(), a.height()) == (b.width(), b.height()) && gap < 1.5, "{gap}");
    _ = std::fs::remove_dir_all(dir);
}
