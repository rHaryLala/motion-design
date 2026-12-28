//! Effacer au pinceau. Les vidéos d'essai survolent un sol tacheté : nu, traversé d'une ombre, traversé d'un damier
//! (voir `tools/videos.py`). Une autre suit la petite ombre d'un drone. On sait donc ce qu'il y avait dessous.

use motion_core::cut::{Mask, Touch, When};
use motion_core::export::{self, Format, Progress, Settings};
use motion_core::render::{Options, render};
use motion_core::video::For;
use motion_core::{Asset, Color, Cut, CutMode, Fill, ImageProps, Kind, Layer, Project, Scene, Take, Vec2, Video, Wipe, WipeKind, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
}

fn open(name: &str) -> Arc<Video> {
    Arc::new(Video::open(&file(name)).unwrap())
}

/// Dossier vide, retiré à la fin.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("efface-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn files(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(&self.0).unwrap().filter_map(|e| Some(e.ok()?.path()));
        all.filter(|p| p.extension().is_some_and(|e| e == "efface")).collect()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Milieu de ce qui passe, à l'image `n`, en points.
fn path(n: usize) -> (f32, f32) {
    (120.0 + 22.0 * (n as f32 / 11.0).sin(), 68.0 + 12.0 * (n as f32 / 8.0).cos())
}

/// Un trait sur ce qui passe, un peu large.
fn on(n: usize) -> Touch {
    let ((x, y), at) = (path(n), n as f64 / 30.0);
    Touch { keep: false, size: 40.0 / 240.0, points: vec![vec2((x - 8.0) / 240.0, y / 136.0), vec2((x + 8.0) / 240.0, y / 136.0)], when: Some(When::new(at)) }
}

fn wipe(n: usize) -> Wipe {
    Wipe { touches: vec![on(n)], ..Wipe::default() }
}

fn ready(v: &Video, w: &Wipe, dir: Option<&Path>) {
    let last = v.ranks(v.duration.into()).next().unwrap();
    v.find_wipes(For::Preview, vec![(w.clone(), (0, last))], None, dir);
    let since = Instant::now();
    while v.wipe_progress(For::Preview).is_some() {
        // Large : un vieux Mac met plus d'une minute quand tous les essais tournent ensemble.
        assert!(since.elapsed().as_secs() < 240);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(v.wipe_error(), None);
}

/// Écart moyen avec le sol nu, là où passe l'ombre ou l'objet, puis ailleurs.
fn gap(v: &Video, w: Option<&Wipe>, n: usize) -> (f32, f32) {
    let t = n as f64 / 30.0;
    let a = v.picture_cut(t, 1.0, &Cut::default(), w).unwrap();
    let b = open("sol.mp4").picture(t, 1.0).unwrap();
    let (cx, cy) = path(n);
    let mut sums = [(0.0f32, 0.0f32); 2];
    for (i, (p, q)) in a.image.pixels().iter().zip(b.image.pixels()).enumerate() {
        let (dx, dy) = ((i % 240) as f32 - cx, (i / 240) as f32 - cy);
        let s = &mut sums[(dx.abs() > 34.0 || dy.abs() > 28.0) as usize];
        if dx.hypot(dy) < 17.0 || dx.abs() > 34.0 || dy.abs() > 28.0 {
            *s = (s.0 + (p.green() as f32 - q.green() as f32).abs(), s.1 + 1.0);
        }
    }
    (sums[0].0 / sums[0].1, sums[1].0 / sums[1].1)
}

/// Milieu et taille de la petite ombre de `drone.mp4`, à l'image `n`.
fn drone(n: usize) -> (f32, f32, f32) {
    let t = n as f32;
    (250.0 + 26.0 * (t / 23.0).sin(), 150.0 + 14.0 * (t / 17.0).cos(), 1.0 - t / 400.0)
}

/// Un trait de `size` points sur la petite ombre, à l'image `n`, posé un peu de travers.
fn dab(n: usize, size: f32, kind: WipeKind) -> Wipe {
    let (x, y, _) = drone(n);
    let at = |dx: f32| vec2((x + size * 0.08 + dx) / 480.0, (y - size * 0.06) / 270.0);
    let touch = Touch { keep: false, size: size / 480.0, points: vec![at(-1.0), at(1.0)], when: Some(When::new(n as f64 / 30.0)) };
    Wipe { touches: vec![touch], kind, ..Wipe::default() }
}

/// Écart avec le chemin nu là où passe la petite ombre : en moyenne, puis ce qui est trop clair.
fn trace(v: &Video, w: Option<&Wipe>, n: usize) -> (f32, f32) {
    let t = n as f64 / 30.0;
    let a = v.picture_cut(t, 1.0, &Cut::default(), w).unwrap();
    let b = open("chemin.mp4").picture(t, 1.0).unwrap();
    let (cx, cy, k) = drone(n);
    let (mut sum, mut up, mut all) = (0.0f32, 0.0f32, 0.0f32);
    for (i, (p, q)) in a.image.pixels().iter().zip(b.image.pixels()).enumerate() {
        if ((i % 480) as f32 - cx).abs() < 12.0 * k && ((i / 480) as f32 - cy).abs() < 7.0 * k {
            let d = p.green() as f32 - q.green() as f32;
            (sum, up, all) = (sum + d.abs(), up.max(d), all + 1.0);
        }
    }
    (sum / all, up)
}

fn project(v: Arc<Video>, w: Wipe) -> Project {
    let mut p = Project::empty("essai", 240, 136);
    p.next_id = 100;
    p.videos.insert(50, v);
    let mut s = Scene::new(10, "Scène", 1.0, Fill::solid(Color::BLACK));
    let kind = Kind::Image(ImageProps { video: Some(Take::default()), wipe: Some(w), ..ImageProps::new(50, vec2(240.0, 136.0)) });
    s.layers.push(Layer { pos: vec2(120.0, 68.0).into(), ..Layer::new(1, "film", kind, 0.0, 1.0) });
    p.scenes.push(s);
    p
}

/// Ce que couvrent les taches suivies : à effacer, à protéger.
fn veil(v: &Video, w: &Wipe, t: f64) -> [Mask; 2] {
    let (photo, bare, veil, done) = v.bench_wiped(t, 240, true, Some(w)).unwrap();
    assert!(done && v.is_wiped(w, t));
    assert_ne!(photo.data(), bare.data());
    veil.unwrap()
}

#[test]
fn the_light_comes_back_under_a_shadow() {
    let (v, w) = (open("ombre.mp4"), wipe(20));
    ready(&v, &w, None);
    for n in [0, 12, 20, 33, 47, 59] {
        let (before, after) = (gap(&v, None, n), gap(&v, Some(&w), n));
        assert!(before.0 > 35.0, "{n} : {before:?}");
        // Ce que l'ombre laissait voir est toujours là, à la bonne lumière.
        assert!(after.0 < 8.0, "{n} : {after:?}");
        assert!(after.1 < before.1 + 0.6, "{n} : {after:?} au lieu de {before:?}");
    }
}

#[test]
fn an_object_is_replaced_by_what_it_hid() {
    let (v, w) = (open("objet.mp4"), wipe(20));
    ready(&v, &w, None);
    for n in [0, 12, 20, 33, 47, 59] {
        let (before, after) = (gap(&v, None, n), gap(&v, Some(&w), n));
        assert!(before.0 > 60.0, "{n} : {before:?}");
        assert!(after.0 < 14.0, "{n} : {after:?}");
        assert!(after.1 < before.1 + 0.6, "{n} : {after:?} au lieu de {before:?}");
    }
}

/// L'ombre d'un drone : un trait bien plus large qu'elle, et un moment où elle se perd dans celle d'un arbre.
#[test]
fn a_tiny_shadow_goes_from_start_to_end() {
    let v = open("drone.mp4");
    assert!([5, 40, 125, 140].iter().all(|n| trace(&v, None, *n).0 > 60.0), "l'ombre se voit bien");
    for (at, size) in [(20, 70.0), (125, 50.0)] {
        let w = dab(at, size, WipeKind::Auto);
        ready(&v, &w, None);
        for n in [1, 20, 40, 55, 62, 80, 100, 108, 125, 148] {
            let (gap, _) = trace(&v, Some(&w), n);
            assert!(gap < 4.0, "peinte à {at}, image {n} : {gap}");
        }
        // Le sol que le trait débordait n'a pas bougé.
        let (a, b) = (v.picture_cut(at as f64 / 30.0, 1.0, &Cut::default(), Some(&w)).unwrap(), v.picture(at as f64 / 30.0, 1.0).unwrap());
        let (x, y, _) = drone(at);
        let far = (0..480 * 270).filter(|i| ((i % 480) as f32 - x).abs() > 24.0 || ((i / 480) as f32 - y).abs() > 20.0);
        assert!(far.into_iter().all(|i| a.image.pixels()[i] == b.image.pixels()[i]), "peinte à {at}");
    }
}

/// Le sol d'une image encore à moitié noire ne sert pas aux images claires.
#[test]
fn a_fade_never_leaves_a_dark_hole() {
    let v = open("fondu.mp4");
    for size in [40.0, 90.0] {
        let w = dab(40, size, WipeKind::Auto);
        ready(&v, &w, None);
        for n in [17, 18, 20, 23, 30, 40, 55] {
            let (gap, _) = trace(&v, Some(&w), n);
            assert!(gap < 7.0, "trait de {size}, image {n} : {gap}");
        }
    }
}

/// Une barre noire qui passe n'est pas du sol, même quand elle cache le seul qu'on aurait pu montrer.
#[test]
fn a_wipe_is_never_taken_for_the_ground() {
    let v = open("volet.mp4");
    for size in [40.0, 90.0] {
        let w = dab(2, size, WipeKind::Auto);
        ready(&v, &w, None);
        for n in 0..14 {
            let (gap, _) = trace(&v, Some(&w), n);
            assert!(gap < size / 5.0, "trait de {size}, image {n} : {gap}");
        }
    }
}

/// Rendre la lumière d'une petite ombre ne laisse ni tache noire, ni tache blanche, même près de celle d'un arbre.
#[test]
fn giving_light_back_never_burns() {
    let (v, w) = (open("drone.mp4"), dab(20, 60.0, WipeKind::Shade));
    ready(&v, &w, None);
    for n in [2, 20, 40, 56, 66, 80, 95, 110, 125, 145] {
        let (gap, up) = trace(&v, Some(&w), n);
        assert!(gap < 24.0 && up < 85.0, "image {n} : {gap}, {up}");
    }
}

#[test]
fn what_is_protected_stays() {
    let v = open("objet.mp4");
    let mut w = wipe(20);
    let (x, y) = path(20);
    // La moitié gauche du damier est protégée.
    w.touches.push(Touch { keep: true, size: 14.0 / 240.0, points: vec![vec2((x - 15.0) / 240.0, (y - 12.0) / 136.0), vec2((x - 15.0) / 240.0, (y + 12.0) / 136.0)], ..on(20) });
    ready(&v, &w, None);
    let t = 20.0 / 30.0;
    let (a, b) = (v.picture_cut(t, 1.0, &Cut::default(), Some(&w)).unwrap(), v.picture(t, 1.0).unwrap());
    let off = |dx: f32| {
        let at = |a: &Asset| a.image.pixel((x + dx) as u32, y as u32).unwrap().green() as f32;
        (at(&a) - at(&b)).abs()
    };
    assert!(off(-16.0) < 3.0 && off(-13.0) < 3.0, "{} {}", off(-16.0), off(-13.0));
    assert!((5..16).map(|d| off(d as f32)).fold(0.0, f32::max) > 40.0);
    let [gone, _] = veil(&v, &w, t);
    let at = |m: &motion_core::cut::Mask, dx: f32| m.data[(y / 136.0 * m.h as f32) as usize * m.w + ((x + dx) / 240.0 * m.w as f32) as usize];
    assert!(at(&gone, 8.0) > 200 && at(&gone, -15.0) < 50);
}

#[test]
fn something_protected_on_another_frame_holds_the_stain_back() {
    // Protégé sur l'image 40, le damier reste entier sur toutes, malgré le trait de l'image 20.
    let v = open("objet.mp4");
    let mut w = wipe(20);
    w.touches.push(Touch { keep: true, ..on(40) });
    ready(&v, &w, None);
    for n in [20usize, 40, 55] {
        let t = n as f64 / 30.0;
        let (a, b) = (v.picture_cut(t, 1.0, &Cut::default(), Some(&w)).unwrap(), v.picture(t, 1.0).unwrap());
        // Le damier fait mille points : à peine quelques coins peuvent bouger.
        let far = a.image.pixels().iter().zip(b.image.pixels()).filter(|(a, b)| a.green().abs_diff(b.green()) > 30).count();
        assert!(far < 40, "{n} : {far}");
        assert!(veil(&v, &w, t)[1].data.iter().filter(|c| **c > 200).count() > 200);
    }
}

#[test]
fn an_unmoving_mark_stays_where_it_was_painted() {
    // Un logo : la tache ne suit rien, même si le sol défile.
    let v = open("sol.mp4");
    let (x, y) = path(20);
    let w = Wipe { still: true, ..wipe(20) };
    ready(&v, &w, None);
    for t in [0.0, 1.0, 1.9] {
        let [gone, _] = veil(&v, &w, t);
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0f32);
        for (i, c) in gone.data.iter().enumerate().filter(|(_, c)| **c > 128) {
            let _ = c;
            (sx, sy, n) = (sx + (i % gone.w) as f32, sy + (i / gone.w) as f32, n + 1.0);
        }
        let at = (sx / n / gone.w as f32 * 240.0, sy / n / gone.h as f32 * 136.0);
        assert!((at.0 - x).abs() < 2.0 && (at.1 - y).abs() < 2.0, "{t} : {at:?}");
    }
}

#[test]
fn painting_again_on_another_frame_does_not_double_the_work() {
    let v = open("ombre.mp4");
    let mut w = wipe(12);
    w.touches.push(on(45));
    ready(&v, &w, None);
    for n in [0, 12, 28, 45, 59] {
        let after = gap(&v, Some(&w), n);
        assert!(after.0 < 7.0, "{n} : {after:?}");
    }
}

#[test]
fn the_result_is_kept_on_disk_and_remade_when_damaged() {
    let (dir, w) = (Dir::new("garde"), wipe(20));
    let first = open("objet.mp4");
    ready(&first, &w, Some(&dir.0));
    let want = first.picture_cut(1.0, 1.0, &Cut::default(), Some(&w)).unwrap();
    let files = dir.files();
    assert_eq!(files.len(), 1);
    let again = open("objet.mp4");
    let since = Instant::now();
    ready(&again, &w, Some(&dir.0));
    assert!(since.elapsed().as_millis() < 500, "{:?}", since.elapsed());
    let got = again.picture_cut(1.0, 1.0, &Cut::default(), Some(&w)).unwrap();
    assert!(got.image.data() == want.image.data());
    // Un fichier coupé net, comme par une panne : on recommence, sans se plaindre.
    let bytes = std::fs::read(&files[0]).unwrap();
    std::fs::write(&files[0], &bytes[..bytes.len() * 2 / 3]).unwrap();
    let last = open("objet.mp4");
    ready(&last, &w, Some(&dir.0));
    assert!(gap(&last, Some(&w), 30).0 < 14.0);
}

#[test]
fn changing_ones_mind_stops_the_old_search() {
    let v = open("ombre.mp4");
    let last = v.ranks(v.duration.into()).next().unwrap();
    v.find_wipes(For::Preview, vec![(wipe(20), (0, last))], None, None);
    std::thread::sleep(Duration::from_millis(60));
    let w = wipe(30);
    ready(&v, &w, None);
    assert!(gap(&v, Some(&w), 10).0 < 7.0);
    v.find_wipes(For::Preview, Vec::new(), None, None);
    assert_eq!(v.wipe_progress(For::Preview), None);
}

/// Export en images, puis l'une d'elles.
fn exported(p: &Project, dir: &Dir, n: u32) -> Pixmap {
    let set = Settings { format: Format::Png, side: p.width.min(p.height), fps: 30, ..Settings::default() };
    export::run(p, &set, &dir.0, &Progress::default()).unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir.0).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
    files.sort();
    Pixmap::load_png(&files[n as usize]).unwrap()
}

#[test]
fn an_export_waits_for_it() {
    let (v, dir) = (open("ombre.mp4"), Dir::new("export"));
    let p = project(v, wipe(15));
    let got = exported(&p, &dir, 20);
    let real = open("sol.mp4").picture(20.0 / 30.0, 1.0).unwrap();
    let (cx, cy) = path(20);
    let off = |dx: i32, dy: i32| {
        let at = |m: &Pixmap| m.pixel((cx as i32 + dx) as u32, (cy as i32 + dy) as u32).unwrap().green() as f32;
        (at(&got) - at(&real.image)).abs()
    };
    let mean = (-8..=8).flat_map(|y| (-8..=8).map(move |x| off(x, y))).sum::<f32>() / 289.0;
    assert!(mean < 7.0, "{mean}");
}

/// Une photo rayée, avec une tache rouge.
fn photo() -> Pixmap {
    let mut pm = Pixmap::new(300, 200).unwrap();
    for (i, c) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i % 300) as f32, (i / 300) as f32);
        let v = 120.0 + 50.0 * (y * 0.35).sin();
        let red = (x - 150.0).hypot(y - 100.0) < 24.0;
        *c = if red { tiny_skia::ColorU8::from_rgba(230, 20, 20, 255) } else { tiny_skia::ColorU8::from_rgba(v as u8, v as u8, 90, 255) }.premultiply();
    }
    pm
}

fn still(size: Vec2, w: Wipe) -> Project {
    let mut p = Project::empty("photo", 300, 200);
    p.next_id = 100;
    p.assets.insert(50, Arc::new(Asset::decode("photo", photo().encode_png().unwrap()).unwrap()));
    let mut s = Scene::new(10, "Scène", 1.0, Fill::solid(Color::BLACK));
    let kind = Kind::Image(ImageProps { wipe: Some(w), ..ImageProps::new(50, size) });
    s.layers.push(Layer { pos: vec2(150.0, 100.0).into(), ..Layer::new(1, "photo", kind, 0.0, 1.0) });
    p.scenes.push(s);
    p
}

fn spot() -> Wipe {
    Wipe { touches: vec![Touch { keep: false, size: 0.2, points: vec![vec2(0.5, 0.5)], when: None }], ..Wipe::default() }
}

#[test]
fn a_photo_is_cleaned_too() {
    let p = still(vec2(300.0, 200.0), spot());
    let red = |m: &Pixmap| m.pixels().iter().filter(|c| c.red() > 200 && c.green() < 60).count();
    assert!(red(&render(&p, 0.5, &Options::fit(&p, 300))) > 1000);
    let list = p.smudged();
    assert_eq!(list.len(), 1);
    let (a, w) = list[0];
    a.seek_wipe(w);
    let since = Instant::now();
    while !a.wipe_done(w) {
        assert!(since.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(a.wipe_error(w), None);
    let done = render(&p, 0.5, &Options::fit(&p, 300));
    assert_eq!(red(&done), 0);
    // Les rayures passent maintenant au travers.
    for y in [90u32, 97, 104, 112] {
        let (m, e) = (done.pixel(150, y).unwrap().green() as i32, done.pixel(60, y).unwrap().green() as i32);
        assert!((m - e).abs() < 25, "{y} : {m} au lieu de {e}");
    }
    // L'export attend, sans qu'on ait rien demandé.
    let dir = Dir::new("photo");
    assert_eq!(red(&exported(&still(vec2(300.0, 200.0), spot()), &dir, 3)), 0);
}

#[test]
fn a_cleaned_photo_can_lose_its_background_colour() {
    let mut p = still(vec2(300.0, 200.0), spot());
    let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
    i.cut.mode = CutMode::Key;
    i.cut.key = Color::hex(0xE61414);
    let (a, w) = p.smudged()[0];
    a.seek_wipe(w);
    while !a.wipe_done(w) {
        std::thread::sleep(Duration::from_millis(3));
    }
    // Il ne reste plus de rouge à retirer : la photo est entière.
    let done = render(&p, 0.5, &Options::fit(&p, 300));
    assert!(done.pixel(150, 100).unwrap().green() > 40);
}

#[test]
fn an_older_project_opens_and_a_new_one_keeps_its_strokes() {
    let v = open("ombre.mp4");
    let p = project(v, Wipe { kind: WipeKind::Shade, ..wipe(20) });
    let text = p.to_json().unwrap();
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back.scenes, p.scenes);
    let Kind::Image(i) = &back.scenes[0].layers[0].kind else { unreachable!() };
    assert_eq!(i.wipe.as_ref().unwrap().kind, WipeKind::Shade);
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    old["scenes"][0]["layers"][0]["kind"]["Image"].as_object_mut().unwrap().remove("wipe").unwrap();
    let old = Project::from_json(&old.to_string()).unwrap();
    let Kind::Image(i) = &old.scenes[0].layers[0].kind else { unreachable!() };
    assert!(i.wipe.is_none());
}

/// Le même trait donne deux fois la même image, au point près, quel que soit l'ordre où les cœurs finissent.
#[test]
fn the_same_stroke_always_gives_the_same_picture() {
    let once = |file: &str, n: usize| {
        let v = open(file);
        ready(&v, &wipe(n), None);
        let a = v.picture_cut(n as f64 / 30.0, 1.0, &Cut::default(), Some(&wipe(n))).unwrap();
        a.image.data().to_vec()
    };
    for file in ["objet.mp4", "ombre.mp4"] {
        let first = once(file, 20);
        assert!((0..2).all(|_| once(file, 20) == first), "{file}");
    }
}
