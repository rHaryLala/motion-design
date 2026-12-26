//! Le pinceau sur une vidéo, du projet à l'export. `suivi.mp4` montre un carré qui traverse le décor à
//! 60 images par seconde, puis un tout autre plan à partir de l'image 60 (voir `tools/videos.py`).

use motion_core::cut::{Cut, CutMode, Paint, Touch, When};
use motion_core::export::{self, Format, Progress, Settings};
use motion_core::model::*;
use motion_core::video::{For, Video};
use motion_core::want::wanted;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

fn open(name: &str) -> Video {
    Video::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)).unwrap()
}

/// Milieu du carré à l'image `n`, en proportion.
fn square(n: usize) -> (f32, f32) {
    let y = 68.0 + (20.0 * (n as f32 / 10.0).sin()).round();
    ((50.0 + 2.0 * n as f32) / 240.0, y / 136.0)
}

fn touch(keep: bool, n: usize, size: f32) -> Touch {
    let (x, y) = square(n);
    Touch { keep, size: size / 240.0, points: vec![vec2(x, y)], when: Some(When::new(n as f64 / 60.0)) }
}

/// Rien n'est vert dans la vidéo : sans pinceau, elle reste entière.
fn cut(touches: Vec<Touch>) -> Cut {
    Cut { mode: CutMode::Key, key: Color::hex(0x00FF00), touches, ..Cut::default() }
}

fn finish(v: &Video) {
    let since = Instant::now();
    while v.trail_progress(For::Preview).is_some() {
        assert!(since.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(v.trail_error(), None);
}

fn alpha(p: &Pixmap, x: f32, y: f32) -> u8 {
    p.pixel((x * p.width() as f32) as u32, (y * p.height() as f32) as u32).unwrap().alpha()
}

#[test]
fn a_correction_follows_on_every_picture() {
    for name in ["suivi.mp4", "suivi-telephone.mp4"] {
        let v = open(name);
        let cut = cut(vec![touch(false, 20, 40.0)]);
        v.find_trail(For::Preview, &[(0.0, 1.5)], None, None);
        finish(&v);
        for n in (0..90).step_by(7) {
            let img = &v.picture_cut(n as f64 / 60.0, 1.0, &cut).unwrap().image;
            let (x, y) = square(n);
            let cleared = img.pixels().iter().filter(|p| p.alpha() < 128).count();
            if n < 60 {
                assert_eq!((alpha(img, x, y), alpha(img, 0.02, 0.05)), (0, 255), "{name} {n}");
                // Le trait garde à peu près sa surface.
                assert!((900..1700).contains(&cleared), "{name} {n} : {cleared}");
                // Le décor où il était passé réapparaît derrière lui.
                let was = square(n.saturating_sub(33));
                assert!(n < 33 || alpha(img, was.0, was.1) > 200, "{name} {n}");
            } else {
                assert_eq!(cleared, 0, "{name} {n}");
            }
        }
    }
}

#[test]
fn the_last_stroke_wins_wherever_it_was_painted() {
    let v = open("suivi.mp4");
    let cut = cut(vec![touch(false, 40, 40.0), touch(true, 10, 16.0)]);
    v.find_trail(For::Preview, &[(0.0, 1.0)], None, None);
    finish(&v);
    for n in [0, 11, 25, 40, 55] {
        let img = &v.picture_cut(n as f64 / 60.0, 1.0, &cut).unwrap().image;
        let (x, y) = square(n);
        let (inside, around) = (alpha(img, x, y), alpha(img, x + 15.0 / 240.0, y));
        assert!(inside == 255 && around < 10, "{n} : {inside} {around}");
    }
}

#[test]
fn the_preview_is_redone_when_the_stroke_arrives() {
    let v = open("suivi.mp4");
    let cut = cut(vec![touch(false, 20, 40.0)]);
    _ = wanted();
    v.find_trail(For::Preview, &[(0.0, 1.0)], None, None);
    // L'image peinte n'attend rien.
    let (x, y) = square(20);
    assert_eq!(alpha(&v.picture_cut(20.0 / 60.0, 1.0, &cut).unwrap().image, x, y), 0);
    assert!(wanted().is_empty());
    let (x, y) = square(50);
    let look = || alpha(&v.picture_cut(50.0 / 60.0, 1.0, &cut).unwrap().image, x, y);
    if look() == 255 {
        let want = wanted();
        assert_eq!(want.len(), 1);
        finish(&v);
        assert!(want[0].ready());
    }
    assert_eq!(look(), 0);
}

/// Un projet qui montre la vidéo en entier sur un fond rouge, à la taille de la vidéo.
fn project(take: Take, len: f64) -> Project {
    let v = open("suivi.mp4");
    let mut p = Project::empty("pinceau", 240, 136);
    p.fps = 30;
    let mut s = Scene::new(1, "scène", len, Fill::solid(Color::hex(0xFF0000)));
    let image = ImageProps {
        asset: 50,
        size: vec2(240.0, 136.0).into(),
        radius: 0.0,
        look: Default::default(),
        video: Some(take),
        cut: cut(vec![touch(false, 20, 40.0)]),
        mount: None,
    };
    let mut l = Layer::new(2, "vidéo", Kind::Image(image), 0.0, len);
    l.pos = vec2(120.0, 68.0).into();
    s.layers.push(l);
    p.scenes.push(s);
    p.videos.insert(50, Arc::new(v));
    p.next_id = 60;
    p
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("motion-pinceau-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn an_export_waits_for_the_strokes() {
    // Passage coupé au début et ralenti après la retouche : elle reste sur le carré.
    let p = project(Take { from: 0.1, speed: 0.5, smooth: false, ..Take::default() }, 1.0);
    let dir = folder("export");
    let s = Settings { format: Format::Png, fps: 30, ..Settings::default() };
    export::run(&p, &s, &dir, &Progress::default()).unwrap();
    for i in 0..30 {
        let img = Pixmap::load_png(dir.join(format!("image_{:05}.png", i + 1))).unwrap();
        // Image du fichier montrée à cet instant.
        let (x, y) = square(6 + i);
        let at = |x: f32, y: f32| {
            let (w, h) = (img.width() as f32, img.height() as f32);
            let c = img.pixel((x * w) as u32, (y * h) as u32).unwrap();
            c.red() > 240 && c.green() < 15
        };
        assert!(at(x, y) && !at(0.02, 0.05), "image {i}");
    }
    _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_export_can_be_cancelled_while_it_waits() {
    let p = project(Take::default(), 1.0);
    let prog = Progress::default();
    prog.cancel.store(true, Relaxed);
    let out = folder("annule");
    assert_eq!(export::run(&p, &Settings::default(), &out.join("x.mp4"), &prog).unwrap_err(), export::CANCELLED);
}

#[test]
fn only_useful_passages_are_followed() {
    let spans = |p: &Project| p.brushed((0..30).map(|i| i as f64 / 30.0)).remove(&50).unwrap();
    let near = |s: &[(f64, f64)], a: f64, b: f64| s.len() == 1 && (s[0].0 - a).abs() < 0.04 && (s[0].1 - b).abs() < 0.04;
    // Peint à 0,33 s ; le calque montre de 0,8 à 1,3 s.
    let mut p = project(Take { from: 0.8, ..Take::default() }, 0.5);
    assert!(near(&spans(&p), 20.0 / 60.0, 1.27), "{:?}", spans(&p));
    let props = |p: &mut Project, f: &dyn Fn(&mut ImageProps)| {
        let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { panic!() };
        f(i);
    };
    // Un trait raccourci n'a pas besoin de la suite, ou de rien du tout.
    let to = |x: f64| move |i: &mut ImageProps| i.cut.touches[0].when.as_mut().unwrap().to = Some(x);
    props(&mut p, &to(1.0));
    assert!(near(&spans(&p), 20.0 / 60.0, 1.0), "{:?}", spans(&p));
    props(&mut p, &to(0.5));
    assert_eq!(spans(&p), []);
    props(&mut p, &to(1.0));
    props(&mut p, &|i| i.cut.mode = CutMode::Keep);
    assert_eq!(spans(&p), []);
}

#[test]
fn strokes_and_their_ends_are_saved() {
    let mut p = project(Take::default(), 1.0);
    let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { panic!() };
    i.cut.touches.push(Touch { when: Some(When { at: 0.5, from: Some(0.25), to: None }), ..touch(true, 5, 9.0) });
    let kept = i.cut.clone();
    let dir = folder("projet");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("essai.motion");
    p.save(&path).unwrap();
    let q = Project::load(&path).unwrap();
    let Kind::Image(i) = &q.scenes[0].layers[0].kind else { panic!() };
    assert_eq!(i.cut, kept);
    _ = std::fs::remove_dir_all(dir);
    // Une photo retouchée avec la version d'avant : ses traits n'ont pas de moment.
    let t: Touch = serde_json::from_str(r#"{"keep":true,"size":0.1,"points":[{"x":0.5,"y":0.5}]}"#).unwrap();
    assert_eq!(t.when, None);
    assert!(!serde_json::to_string(&t).unwrap().contains("when"));
}

#[test]
fn the_brush_window_gets_the_picture_and_its_strokes_apart() {
    let v = open("suivi.mp4");
    let c = cut(vec![touch(false, 20, 40.0)]);
    v.find_trail(For::Preview, &[(0.0, 1.0)], None, None);
    let times = v.instants();
    // Une image sur deux à 60 images par seconde.
    assert_eq!((times.len(), (times[1] * 60.0).round()), (45, 2.0));
    let (photo, bare, ready) = v.bench(40.0 / 60.0, 1800, true, &c).unwrap();
    assert!(ready && photo.width() == 240 && photo == bare);
    finish(&v);
    let mut paint = Paint::new(240, 136);
    assert!(v.lay(&mut paint, &c.touches, 40.0 / 60.0));
    let mut out = bare.clone();
    paint.over(&mut out, &photo);
    assert_eq!(out, v.picture_cut(40.0 / 60.0, 1.0, &c).unwrap().image);
    let (x, y) = square(40);
    let mark = paint.tint(Color::hex(0xFF0000), 0.5);
    assert_eq!((alpha(&mark, x, y), alpha(&mark, 0.02, 0.05)), (128, 0));
    // Plus loin que ce qui est calculé, on le sait.
    assert!(!v.lay(&mut paint, &[touch(true, 80, 9.0)], 1.0));
}
