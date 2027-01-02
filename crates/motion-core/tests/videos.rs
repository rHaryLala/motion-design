//! Lecture de vraies vidéos. Chaque image d'essai porte son numéro en bandes claires et sombres
//! (voir `tools/videos.py`), et son coin haut gauche est rouge.

use motion_core::audio::Mix;
use motion_core::export::{self, Settings};
use motion_core::render::{Options, render};
use motion_core::{
    Asset, Color, Fill, ImageProps, Kind, Layer, Neat, Project, Ramp, RampKind, Scene, Shot, Take, Transition, TransitionKind, Video, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
}

fn open(name: &str) -> Video {
    Video::open(&file(name)).unwrap()
}

/// Numéro lu dans l'image, et vrai si le coin rouge est en haut à gauche.
fn number(a: &Asset) -> (u32, bool) {
    let (w, h) = (a.image.width(), a.image.height());
    let bit = |i: u32| a.image.pixel((2 * i + 1) * w / 16, h * 3 / 4).unwrap();
    let n = (0..8).fold(0, |n, i| n << 1 | (bit(i).green() > 128) as u32);
    let red = a.image.pixel(w / 16, h / 8).unwrap();
    (n, red.red() > 170 && red.green() < 90)
}

fn shown(v: &Video, t: f64) -> u32 {
    let a = v.picture(t, 1.0).unwrap();
    let (n, upright) = number(&a);
    assert!(upright, "image de travers à {t}");
    n
}

const GOOD: [&str; 4] = ["images-b.mp4", "fragments.mp4", "ecran.mkv", "iphone.mov"];

#[test]
fn every_picture_shows_at_its_time() {
    for name in GOOD {
        let v = open(name);
        assert_eq!((v.width, v.height), (160, 96), "{name}");
        assert!((v.duration - 2.0).abs() < 0.01, "{name} : {}", v.duration);
        for i in 0..60 {
            assert_eq!(shown(&v, i as f64 / 30.0), i, "{name}");
            assert_eq!(shown(&v, (i as f64 + 0.6) / 30.0), i, "{name}");
        }
        // Lecture d'une traite : un seul départ.
        assert_eq!(v.jumps(), 1, "{name}");
        // Après la fin, la dernière image reste.
        assert_eq!(shown(&v, 9.0), 59, "{name}");
        assert_eq!(v.fault(), None);
    }
}

#[test]
fn going_anywhere_gives_the_same_picture_as_reading_in_order() {
    for name in GOOD {
        let v = open(name);
        for k in 0..60 {
            let i = k * 37 % 60;
            assert_eq!(shown(&v, i as f64 / 30.0), i, "{name}");
        }
    }
}

#[test]
fn a_phone_held_upright_gives_an_upright_picture_at_an_uneven_pace() {
    let v = open("telephone.mp4");
    assert_eq!((v.width, v.height), (96, 160));
    for i in 0..40u32 {
        let t = (i as f64 + 0.35 * (i * 7 % 3) as f64 / 2.0) / 20.0;
        assert_eq!(shown(&v, t), i);
        assert_eq!(shown(&v, t + 0.02), i);
    }
}

#[test]
fn small_on_screen_means_a_smaller_picture() {
    let v = open("images-b.mp4");
    let size = |scale| v.picture(0.5, scale).map(|a| (a.image.width(), a.image.height(), number(&a).0)).unwrap();
    assert_eq!(size(1.0), (160, 96, 15));
    assert_eq!(size(0.6), (160, 96, 15));
    assert_eq!(size(0.5), (80, 48, 15));
    assert_eq!(size(0.2), (40, 24, 15));
}

#[test]
fn an_unknown_format_is_refused_by_name() {
    let refused = |name: &str| Video::open(&file(name)).unwrap_err();
    assert!(refused("vp9.webm").contains("VP9"), "{}", refused("vp9.webm"));
    assert!(refused("prores.mov").contains("ProRes"), "{}", refused("prores.mov"));
    let dir = temp("refus");
    let text = dir.join("notes.mp4");
    std::fs::write(&text, "ceci n'est pas une vidéo").unwrap();
    assert!(Video::open(&text).unwrap_err().contains("pris en charge"));
    std::fs::write(&text, "").unwrap();
    assert!(Video::open(&text).unwrap_err().contains("vide"));
    assert!(Video::open(&dir.join("absente.mp4")).is_err());
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("motion-videos-{}-{name}", std::process::id()));
    _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_damaged_file_never_stops_the_program() {
    let dir = temp("abime");
    for name in GOOD {
        let whole = std::fs::read(file(name)).unwrap();
        let path = dir.join(name);
        for cut in 1..12 {
            std::fs::write(&path, &whole[..whole.len() * cut / 12]).unwrap();
            if let Ok(v) = Video::open(&path) {
                assert!(v.picture(0.0, 1.0).is_some() && v.duration <= 2.1, "{name} {cut}");
                v.picture(v.duration, 1.0);
                v.sound();
            }
        }
        let mut seed = 7u32;
        for _ in 0..40 {
            let mut b = whole.clone();
            for _ in 0..6 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let i = (seed >> 8) as usize % b.len();
                b[i] = seed as u8;
            }
            std::fs::write(&path, &b).unwrap();
            if let Ok(v) = Video::open(&path) {
                (0..8).for_each(|i| _ = v.picture(i as f64 * 0.25, 1.0));
                v.sound();
            }
        }
    }
    // Enregistrement interrompu : le début reste lisible.
    for name in ["ecran.mkv", "fragments.mp4"] {
        let whole = std::fs::read(file(name)).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, &whole[..whole.len() * 3 / 4]).unwrap();
        let v = Video::open(&path).unwrap();
        assert!(v.duration > 0.7 && v.duration < 1.9, "{name} : {}", v.duration);
        assert_eq!(shown(&v, 0.5), 15, "{name}");
    }
}

#[test]
fn a_file_that_disappears_is_reported() {
    let dir = temp("disparue");
    let path = dir.join("v.mp4");
    std::fs::copy(file("images-b.mp4"), &path).unwrap();
    let v = Video::open(&path).unwrap();
    std::fs::File::create(&path).unwrap();
    assert!(v.picture(1.5, 1.0).is_none());
    assert!(v.fault().unwrap().contains("v.mp4"));
}

#[test]
fn the_sound_matches_the_picture() {
    for name in GOOD {
        let v = open(name);
        let a = v.sound().unwrap_or_else(|| panic!("{name} : {:?}", v.sound_error()));
        assert!((a.duration() - v.duration).abs() < 0.001, "{name}");
        // Le claquement retentit à une seconde pile.
        let loud = |from: f64, to: f64| a.peak(from, to) > 0.3;
        let start = (0..400).map(|i| i as f64 * 0.005).find(|t| loud(*t, *t)).unwrap();
        assert!((start - 1.0).abs() < 0.011, "{name} : {start}");
    }
    let v = open("telephone.mp4");
    assert!(!v.has_sound() && v.sound().is_none());
}

fn wait(v: &Video) {
    let start = Instant::now();
    while v.progress().is_some() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_light_copy_shows_the_same_pictures_and_serves_again() {
    let dir = temp("copie");
    let kept = || std::fs::read_dir(&dir).map_or(0, |d| d.filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "apercu")).count());
    for (i, name) in ["iphone.mov", "telephone.mp4"].into_iter().enumerate() {
        let v = Arc::new(open(name));
        v.prepare(&dir);
        // Rien à refaire une fois la copie prête.
        v.sketch(1.9, 1.0).unwrap();
        let missing = motion_core::want::wanted();
        wait(&v);
        assert!(missing.iter().all(|w| w.ready()));
        for i in 0..19 {
            let t = i as f64 / 10.0 + 0.001;
            let (light, exact) = (v.sketch(t, 1.0).unwrap(), v.picture(t, 1.0).unwrap());
            assert_eq!(number(&light), number(&exact), "{name} à {t}");
        }
        assert!(motion_core::want::wanted().is_empty());
        let again = Arc::new(open(name));
        // La préparation range le fichier juste après avoir annoncé la dernière image.
        let start = Instant::now();
        while kept() <= i {
            assert!(start.elapsed() < Duration::from_secs(20), "copie jamais rangée");
            std::thread::sleep(Duration::from_millis(5));
        }
        again.prepare(&dir);
        assert_eq!(again.progress(), None);
        assert_eq!(number(&again.sketch(1.0, 1.0).unwrap()), number(&v.picture(1.0, 1.0).unwrap()));
    }
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(names.len() == 2 && names.iter().all(|p| p.extension().unwrap() == "apercu"), "{names:?}");
}

#[test]
fn a_replaced_file_gets_a_new_copy_and_a_full_disk_is_no_drama() {
    let dir = temp("remplacee");
    let path = dir.join("v.mp4");
    std::fs::copy(file("images-b.mp4"), &path).unwrap();
    let a = Arc::new(Video::open(&path).unwrap());
    a.prepare(&dir.join("copies"));
    wait(&a);
    std::fs::copy(file("telephone.mp4"), &path).unwrap();
    let b = Arc::new(Video::open(&path).unwrap());
    b.prepare(&dir.join("copies"));
    wait(&b);
    let pic = b.sketch(0.0, 1.0).unwrap();
    assert_eq!((pic.image.width(), pic.image.height()), (96, 160));
    // Dossier impossible à créer : l'aperçu se contente de l'original.
    let c = Arc::new(Video::open(&path).unwrap());
    c.prepare(&path.join("impossible"));
    wait(&c);
    assert_eq!(number(&c.sketch(0.52, 1.0).unwrap()), (10, true));
}

/// Les huit cases du numéro, de 0 à 1.
fn cells(a: &Asset) -> [f32; 8] {
    let (w, h) = (a.image.width(), a.image.height());
    std::array::from_fn(|i| {
        let green = a.image.pixel((2 * i as u32 + 1) * w / 16, h * 3 / 4).unwrap().green();
        ((green as f32 - 16.0) / 219.0).clamp(0.0, 1.0)
    })
}

/// Part de l'image impaire dans un mélange : la dernière case change à chaque image.
fn odd(a: &Asset) -> f32 {
    cells(a)[7]
}

#[test]
fn a_slow_motion_short_of_pictures_melts_them_together() {
    let slow = |t: f64, speed: f64| Shot { t, soft: Some(speed) };
    let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() < 0.07, "{what} : {a} au lieu de {b}");
    for name in GOOD {
        let v = open(name);
        for i in [0, 1, 14, 15, 31, 57] {
            for x in [0.0, 0.25, 0.5, 0.75] {
                let a = v.picture(slow((i as f64 + x) / 30.0, 0.5), 1.0).unwrap();
                let want = if i % 2 == 0 { x } else { 1.0 - x };
                near(odd(&a), want as f32, &format!("{name}, image {i} + {x}"));
            }
            // Sans adoucir, ou assez fluide : une seule image, entière.
            let t = (i as f64 + 0.5) / 30.0;
            for a in [v.picture(t, 1.0), v.picture(slow(t, 0.8), 1.0)] {
                assert_eq!(number(&a.unwrap()).0, i as u32, "{name}");
            }
        }
        // Rien après la dernière image.
        assert_eq!(number(&v.picture(slow(1.99, 0.5), 1.0).unwrap()).0, 59, "{name}");
        assert_eq!(v.fault(), None);
    }

    // Filmée à 120 images par seconde, elle reste nette à un quart de sa vitesse.
    let v = Arc::new(open("rapide.mp4"));
    assert!((v.rate() - 120.0).abs() < 1.0, "{}", v.rate());
    for i in [3, 40, 101] {
        let t = (i as f64 + 0.5) / 120.0;
        assert_eq!(number(&v.picture(slow(t, 0.25), 1.0).unwrap()).0, i);
        near(odd(&v.picture(slow(t, 0.1), 1.0).unwrap()), 0.5, "à un dixième");
    }
    // La copie légère a moins d'images : elle les fond, pour montrer un mouvement aussi régulier.
    v.prepare(&temp("copie-rapide"));
    wait(&v);
    let (mut last, mut mixed) = ([0.0; 8], 0);
    for i in 0..200 {
        let a = v.sketch(slow(0.1 + i as f64 * 0.001, 0.25), 1.0).unwrap();
        let now = cells(&a);
        mixed += now.iter().any(|c| (0.1..0.9).contains(c)) as u32;
        let step = now.iter().zip(last).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(i == 0 || step < 0.12, "{i} : {last:?} puis {now:?}");
        last = now;
    }
    assert!(mixed > 150, "{mixed}");

    // Écran immobile pendant une seconde : l'image reste nette, le fondu attend le dernier moment.
    let v = open("pause.mp4");
    assert!((v.rate() - 30.0).abs() < 0.5, "{}", v.rate());
    for t in [0.48, 0.9, 1.4] {
        assert_eq!(number(&v.picture(slow(t, 0.5), 1.0).unwrap()).0, 14, "{t}");
    }
    near(odd(&v.picture(slow(1.5 - 0.5 / 30.0, 0.5), 1.0).unwrap()), 0.5, "fin de pause");
    assert_eq!(number(&v.picture(slow(1.5, 0.5), 1.0).unwrap()).0, 15);
}

// ---------------------------------------------------------------- dans un projet

fn clip(id: u64, video: u64, start: f64, end: f64, take: Take) -> Layer {
    let size = vec2(160.0, 96.0);
    let kind = Kind::Image(ImageProps { video: Some(take), ..ImageProps::new(video, size) });
    let mut l = Layer::new(id, "vidéo", kind, start, end);
    l.pos = vec2(80.0, 48.0).into();
    (l.enter, l.exit) = (None, None);
    l
}

/// Une scène aux dimensions des vidéos d'essai, avec `path` prête sous le numéro 50.
fn project(path: &Path, seconds: f64) -> Project {
    let mut p = Project::empty("essai", 160, 96);
    let mut s = Scene::new(1, "scène", seconds, Fill::solid(Color::hex(0x000000)));
    s.transition.kind = TransitionKind::Cut;
    p.scenes.push(s);
    p.next_id = 100;
    p.videos.insert(50, Arc::new(Video::open(path).unwrap()));
    p
}

fn seen(p: &Project, t: f64) -> u32 {
    let pm = render(p, t, &Options::fit(p, 160));
    number(&Asset::plain(pm)).0
}

#[test]
fn trimming_splitting_and_looping_keep_every_picture_in_place() {
    let mut p = project(&file("images-b.mp4"), 6.0);
    p.scenes[0].layers.push(clip(2, 50, 1.0, 5.0, Take { from: 0.5, ..Take::default() }));
    let before: Vec<u32> = (0..48).map(|i| seen(&p, 1.0 + i as f64 / 12.0)).collect();
    assert_eq!((before[0], before[12], before[18]), (15, 45, 59));
    // Trop courte, elle reste sur sa dernière image.
    assert_eq!(before[47], 59);
    let same = |p: &Project, from: usize| {
        (from..48).for_each(|i| assert_eq!(seen(p, 1.0 + i as f64 / 12.0), before[i], "image {i}"));
    };
    p.scenes[0].layers[0].trim_start(1.5);
    same(&p, 6);
    // On retrouve ce qu'on avait rogné, sans remonter avant le début du fichier.
    p.scenes[0].layers[0].trim_start(0.0);
    assert!((p.scenes[0].layers[0].start - 0.5).abs() < 1e-9);
    same(&p, 0);
    p.scenes[0].layers[0].trim_start(1.0);
    let b = p.scenes[0].layers[0].split(2.0, 3).unwrap();
    p.scenes[0].layers.push(b);
    same(&p, 0);

    // En boucle, le passage reprend à son début, même une fois coupé.
    let looped = Take { from: 1.0, looped: true, ..Take::default() };
    p.scenes[0].layers = vec![clip(2, 50, 0.0, 6.0, looped)];
    let at = |p: &Project| (0..60).map(|i| seen(p, i as f64 / 10.0)).collect::<Vec<_>>();
    let all = at(&p);
    assert_eq!((all[0], all[9], all[10], all[25]), (30, 57, 30, 45));
    let b = p.scenes[0].layers[0].split(2.3, 3).unwrap();
    p.scenes[0].layers.push(b);
    assert_eq!(at(&p), all);
    // Sans boucle, l'image du début ne change pas.
    let l = &mut p.scenes[0].layers[1];
    let first = l.take().unwrap().source(0.0, 2.0);
    l.take_mut().unwrap().set_loop(false, 2.0);
    assert!((l.take().unwrap().source(0.0, 2.0) - first).abs() < 1e-9);
}

#[test]
fn a_clip_keeps_its_passage_at_any_speed() {
    let raw = Take { smooth: false, ..Take::default() };
    let mut p = project(&file("images-b.mp4"), 8.0);
    p.scenes[0].layers.push(clip(2, 50, 1.0, 2.5, Take { from: 0.5, ..raw.clone() }));
    let bar = |p: &Project, i: usize| {
        let l = &p.scenes[0].layers[i];
        (l.start, l.end, l.take().unwrap().speed)
    };
    let near = |a: (f64, f64, f64), b: (f64, f64, f64)| {
        let d = (a.0 - b.0).abs().max((a.1 - b.1).abs()).max((a.2 - b.2).abs());
        assert!(d < 1e-6, "{a:?} au lieu de {b:?}");
    };
    // 1,5 s de vidéo à demi-vitesse durent 3 s, et chaque image reste deux fois plus longtemps.
    p.scenes[0].set_speed(2, 0.5, 2.0);
    near(bar(&p, 0), (1.0, 4.0, 0.5));
    let slow: Vec<u32> = (0..36).map(|i| seen(&p, 1.0 + i as f64 / 12.0)).collect();
    assert_eq!((slow[0], slow[12], slow[24], slow[35]), (15, 30, 45, 58));
    // Tirer le début puis couper ne déplace aucune image.
    let same = |p: &Project, from: usize| {
        (from..36).for_each(|i| assert_eq!(seen(p, 1.0 + i as f64 / 12.0), slow[i], "image {i}"));
    };
    p.scenes[0].layers[0].trim_start(1.5);
    same(&p, 6);
    p.scenes[0].layers[0].trim_start(-3.0);
    near(bar(&p, 0), (0.0, 4.0, 0.5));
    same(&p, 0);
    p.scenes[0].layers[0].trim_start(1.0);
    let b = p.scenes[0].layers[0].split(2.0, 3).unwrap();
    p.scenes[0].layers.push(b);
    same(&p, 0);

    // Chaque morceau a sa vitesse, et le suivant reste collé.
    p.scenes[0].set_speed(2, 0.25, 2.0);
    near(bar(&p, 0), (1.0, 3.0, 0.25));
    near(bar(&p, 1), (3.0, 5.0, 0.5));
    assert_eq!((seen(&p, 2.9), seen(&p, 3.0)), (29, 30));
    // Un morceau verrouillé ne bouge pas.
    p.scenes[0].layers[1].locked = true;
    p.scenes[0].set_speed(2, 0.5, 2.0);
    near(bar(&p, 0), (1.0, 2.0, 0.5));
    near(bar(&p, 1), (3.0, 5.0, 0.5));

    // Poussé trop loin puis ramené, le passage est intact : la barre s'arrête à un dixième de seconde.
    p.scenes[0].layers.truncate(1);
    p.scenes[0].set_speed(2, 10.0, 2.0);
    near(bar(&p, 0), (1.0, 1.1, 5.0));
    p.scenes[0].set_speed(2, 1.0, 2.0);
    near(bar(&p, 0), (1.0, 1.5, 1.0));

    // Une boucle garde sa place, elle tourne plus vite.
    let looped = Take { from: 1.0, looped: true, ..raw.clone() };
    p.scenes[0].layers = vec![clip(2, 50, 0.0, 6.0, looped)];
    p.scenes[0].set_speed(2, 2.0, 2.0);
    near(bar(&p, 0), (0.0, 6.0, 2.0));
    let at = |p: &Project| (0..60).map(|i| seen(p, i as f64 / 10.0)).collect::<Vec<_>>();
    let all = at(&p);
    assert_eq!((all[0], all[2], all[4], all[5], all[7]), (30, 42, 54, 30, 42));
    let b = p.scenes[0].layers[0].split(2.3, 3).unwrap();
    p.scenes[0].layers.push(b);
    assert_eq!(at(&p), all);
}

#[test]
fn a_changing_speed_survives_trimming_splitting_and_looping() {
    let raw = Take { smooth: false, ..Take::default() };
    for (kind, name) in RampKind::ALL {
        let mut p = project(&file("images-b.mp4"), 12.0);
        p.scenes[0].layers.push(clip(2, 50, 1.0, 2.5, Take { from: 0.25, ..raw.clone() }));
        let ramp = Ramp::new(kind, 0.25, 1.75, None);
        p.scenes[0].set_ramp(2, Some(ramp), 2.0);
        let l = &p.scenes[0].layers[0];
        let (end, t) = (l.end, l.take().unwrap().clone());
        // Le passage n'a pas changé, seulement le temps qu'il prend.
        let (a, b) = t.passage(end - 1.0, 2.0);
        assert!((a - 0.25).abs() < 1e-9 && (b - 1.75).abs() < 1e-9 && end > 2.6, "{name} : {a} à {b}, fin {end}");
        let n = ((end - 1.0) * 24.0) as usize;
        let at = |i: usize| 1.0 + (i as f64 + 0.3) / 24.0;
        let all: Vec<u32> = (0..n).map(|i| seen(&p, at(i))).collect();
        assert!(all.is_sorted() && (7..=9).contains(&all[0]) && (47..=52).contains(&all[n - 1]), "{name} : {all:?}");
        // Le ralenti montre la même image plusieurs fois, le reste en saute.
        let most = (0..60).map(|k| all.iter().filter(|x| **x == k).count()).max().unwrap();
        assert!(most >= 3 && all.windows(2).any(|w| w[1] - w[0] >= 2), "{name} : {all:?}");
        let same = |p: &Project, from: usize| {
            (from..n).for_each(|i| assert_eq!(seen(p, at(i)), all[i], "{name}, image {i}"));
        };
        // Tirer le début, le remettre, couper : chaque image reste à sa place.
        let l = &mut p.scenes[0].layers[0];
        l.trim_start(1.5);
        same(&p, 12);
        p.scenes[0].layers[0].trim_start(-9.0);
        assert!(p.scenes[0].layers[0].take().unwrap().from.abs() < 1e-9, "{name}");
        same(&p, 0);
        p.scenes[0].layers[0].trim_start(1.0);
        let b = p.scenes[0].layers[0].split(1.8, 3).unwrap();
        p.scenes[0].layers.push(b);
        same(&p, 0);
        // Sans mouvement, chaque morceau retrouve sa durée et reste collé au suivant.
        p.scenes[0].set_ramp(3, None, 2.0);
        p.scenes[0].set_ramp(2, None, 2.0);
        let ls = &p.scenes[0].layers;
        assert!((ls[1].end - 2.5).abs() < 1e-9 && (ls[0].end - ls[1].start).abs() < 1e-9, "{name}");

        // En boucle : chaque tour est pareil, même coupé.
        let mut p = project(&file("images-b.mp4"), 12.0);
        p.scenes[0].layers.push(clip(2, 50, 0.0, 12.0, Take { from: 0.5, looped: true, ..raw.clone() }));
        p.scenes[0].set_ramp(2, Some(Ramp::new(kind, 0.5, 2.0, None)), 2.0);
        assert_eq!(p.scenes[0].layers[0].end, 12.0);
        let turn = p.scenes[0].layers[0].take().unwrap().left(2.0);
        let all: Vec<u32> = (0..150).map(|i| seen(&p, i as f64 * 0.079)).collect();
        for i in 0..20 {
            let t = i as f64 * 0.079 + 0.003;
            assert!(seen(&p, t).abs_diff(seen(&p, t + turn)) <= 1, "{name} : tour de {turn} s");
        }
        let b = p.scenes[0].layers[0].split(turn * 1.4, 3).unwrap();
        p.scenes[0].layers.push(b);
        (0..150).for_each(|i| assert_eq!(seen(&p, i as f64 * 0.079), all[i], "{name}, boucle, image {i}"));
        // Changer de mouvement ne change pas l'image du début du morceau.
        let first = p.scenes[0].layers[1].take().unwrap().source(0.0, 2.0);
        p.scenes[0].set_ramp(3, None, 2.0);
        assert!((p.scenes[0].layers[1].take().unwrap().source(0.0, 2.0) - first).abs() < 1e-6, "{name}");
    }

    // Un passage très court ou une action tout au bord : la barre reste utilisable et ne recule pas.
    let mut p = project(&file("images-b.mp4"), 12.0);
    for (from, to, at) in [(0.0, 0.12, 0.0), (0.0, 2.0, 0.0), (0.0, 2.0, 2.0), (1.9, 2.0, 1.95)] {
        for (kind, name) in RampKind::ALL {
            p.scenes[0].layers = vec![clip(2, 50, 1.0, 1.0 + to - from, Take { from, ..raw.clone() })];
            p.scenes[0].set_ramp(2, Some(Ramp { at, force: 1.0, ..Ramp::new(kind, from, to, None) }), 2.0);
            p.scenes[0].set_speed(2, 10.0, 2.0);
            let l = &p.scenes[0].layers[0];
            let (a, b) = l.take().unwrap().passage(l.len(), 2.0);
            assert!(l.len() > 0.0999 && (a - from).abs() < 1e-6 && (b - to).abs() < 1e-6, "{name} {from}..{to}: {a}..{b} en {}", l.len());
        }
    }
    // Choisir un autre passage emmène le mouvement.
    let mut t = Take { from: 0.5, ramp: Some(Ramp::new(RampKind::Action, 0.5, 1.5, None)), ..raw.clone() };
    let before = (t.between(0.5, 1.5), t.source(0.4, 9.0) - 0.5);
    t.move_to(3.0, 9.0);
    assert!((t.between(3.0, 4.0) - before.0).abs() < 1e-9 && (t.source(0.4, 9.0) - 3.0 - before.1).abs() < 1e-9);
    assert!((t.when(3.7, 9.0) - t.between(3.0, 3.7)).abs() < 1e-9);
    // Dans une boucle, il reste entre le début du passage et la fin de la vidéo.
    let mut t = Take { from: 0.0, looped: true, ramp: Some(Ramp::new(RampKind::SlowEnd, 0.0, 9.0, None)), ..raw.clone() };
    for from in [6.0, 8.5, 1.0] {
        t.move_to(from, 9.0);
        let at = t.ramp.unwrap().at;
        assert!((from + 0.8 * (9.0 - from)..9.0).contains(&at), "{from} : {at}");
        assert!((t.source(t.when(at, 9.0), 9.0) - at).abs() < 1e-6);
    }
}

#[test]
fn the_still_end_follows_the_speed() {
    let raw = Take { smooth: false, ..Take::default() };
    let mut p = project(&file("images-b.mp4"), 3.0);
    // 2 s de vidéo dans une barre de 3 s : la seconde d'image fixe reste une seconde.
    p.scenes[0].layers.push(clip(2, 50, 0.0, 3.0, raw.clone()));
    p.scenes[0].set_speed(2, 0.5, 2.0);
    assert_eq!((p.scenes[0].layers[0].end, p.scenes[0].duration), (5.0, 3.0));
    assert_eq!((seen(&p, 2.0), seen(&p, 2.9)), (30, 43));
    p.scenes[0].set_speed(2, 1.0, 2.0);
    assert_eq!(p.scenes[0].layers[0].end, 3.0);
}

#[test]
fn the_project_remembers_where_the_video_is() {
    let dir = temp("projet");
    let media = dir.join("a/rushes");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::copy(file("iphone.mov"), media.join("été 1.mov")).unwrap();
    let mut p = project(&media.join("été 1.mov"), 2.0);
    p.scenes[0].layers.push(clip(2, 50, 0.0, 2.0, Take { from: 0.25, volume: 0.5.into(), ..Take::default() }));
    p.save(&dir.join("a/film.motion")).unwrap();
    let text = std::fs::read_to_string(dir.join("a/film.motion")).unwrap();
    assert!(text.len() < 4000, "la vidéo ne doit pas être copiée dans le projet");
    assert_eq!(Project::load(&dir.join("a/film.motion")).unwrap(), p);

    // Déplacé avec ses vidéos, tout se retrouve.
    std::fs::rename(dir.join("a"), dir.join("b")).unwrap();
    let q = Project::load(&dir.join("b/film.motion")).unwrap();
    assert!(q.lost_videos().is_empty());
    assert_eq!(seen(&q, 0.0), seen(&p, 0.0));
    assert_eq!(q.videos[&50].path, dir.join("b/rushes/été 1.mov"));

    // Sans la vidéo, le projet s'ouvre quand même et garde l'emplacement.
    std::fs::remove_file(dir.join("b/rushes/été 1.mov")).unwrap();
    // Un autre fichier du même nom n'est pas pris pour elle.
    std::fs::copy(file("telephone.mp4"), dir.join("b/été 1.mov")).unwrap();
    let mut q = Project::load(&dir.join("b/film.motion")).unwrap();
    let lost = q.lost_videos();
    assert_eq!((lost.len(), lost[0].1.name.as_str(), lost[0].1.width), (1, "été 1.mov", 160));
    render(&q, 0.5, &Options::fit(&q, 160));
    assert_eq!(Project::from_json(&q.to_json().unwrap()).unwrap(), q);
    let set = Settings { side: 96, ..Default::default() };
    let e = export::run(&q, &set, &dir.join("x.mp4"), &Default::default()).unwrap_err();
    assert!(e.contains("été 1.mov") && !dir.join("x.mp4").exists());
    // Calque masqué : elle ne manque à personne.
    q.scenes[0].layers[0].visible = false;
    assert!(q.lost_videos().is_empty());
}

#[test]
fn projects_of_the_previous_version_still_open() {
    let p = Project::blank(motion_core::Aspect::Tall);
    let s = p.to_json().unwrap().replace(&format!("\"version\":{}", motion_core::FORMAT_VERSION), "\"version\":2").replace("\"videos\":{},", "");
    assert!(s.contains("\"version\":2") && !s.contains("videos"));
    assert_eq!(Project::from_json(&s).unwrap(), p.unrolled());

    // Avant les vitesses, une vidéo tournait à la sienne. Une vitesse absurde ne passe pas.
    let mut p = project(&file("images-b.mp4"), 2.0);
    p.scenes[0].layers.push(clip(2, 50, 0.0, 2.0, Take::default()));
    let s = p.to_json().unwrap();
    let old = s.replace(&format!("\"version\":{}", motion_core::FORMAT_VERSION), "\"version\":3").replace("\"speed\":1.0,", "").replace(",\"smooth\":true", "");
    assert!(old.len() < s.len() - 20 && !old.contains("speed\":1.0") && !old.contains("smooth"), "{s}");
    assert_eq!(Project::from_json(&old).unwrap(), p);
    for (v, want) in [("0.0", 0.1), ("-3.0", 0.1), ("1e300", 10.0)] {
        let q = Project::from_json(&s.replace("\"speed\":1.0", &format!("\"speed\":{v}"))).unwrap();
        assert_eq!(q.scenes[0].layers[0].take().unwrap().speed, want, "{v}");
    }
}

/// Exporte, puis relit le numéro porté par chaque image.
fn exported(p: &Project, name: &str) -> (Video, Vec<u32>) {
    let path = temp(name).join("film.mp4");
    let set = Settings { side: 96, level: export::Level::Max, ..Default::default() };
    export::run(p, &set, &path, &Default::default()).unwrap();
    let v = Video::open(&path).unwrap();
    let n = p.frame_count(30);
    assert!((v.duration - n as f64 / 30.0).abs() < 0.02, "{}", v.duration);
    let all = (0..n).map(|i| number(&v.picture(i as f64 / 30.0, 1.0).unwrap()).0).collect();
    (v, all)
}

#[test]
fn the_export_shows_every_original_picture_once_and_in_order() {
    for name in GOOD {
        let mut p = project(&file(name), 2.0);
        p.scenes[0].layers.push(clip(2, 50, 0.0, 2.0, Take::default()));
        let (film, all) = exported(&p, &format!("export-{name}"));
        assert_eq!(all, (0..60).collect::<Vec<u32>>(), "{name}");
        assert_eq!(p.videos[&50].jumps(), 1, "{name}");
        // Son et image partent ensemble.
        let a = film.sound().unwrap();
        let start = (0..400).map(|i| i as f64 * 0.005).find(|t| a.peak(*t, *t) > 0.3).unwrap();
        assert!((start - 1.0).abs() < 0.025, "{name} : {start}");
    }
}

/// Chaque image a son propre numéro : si une voisine déteignait sur elle, il ne se lirait plus.
#[test]
fn without_its_grain_every_picture_is_still_itself() {
    let neat = Neat { force: 1.0, detail: 1.0 };
    for name in ["ecran.mkv", "telephone.mp4"] {
        let v = open(name);
        for i in [0, 1, 7, 20, 38, 39] {
            let t = i as f64 / 20.0 + 0.001;
            let (plain, clean) = (v.picture(t, 1.0).unwrap(), v.picture_neat(t, 1.0, neat).unwrap());
            assert_eq!(number(&clean), number(&plain), "{name} à {t}");
            assert_eq!((clean.image.width(), clean.image.height()), (v.width, v.height));
            v.picture_neat(t, 0.3, neat).unwrap();
        }
        // Éteint, rien ne change.
        assert_eq!(v.picture_neat(0.5, 1.0, Neat { force: 0.0, detail: 0.0 }).unwrap().image.data(), v.picture(0.5, 1.0).unwrap().image.data());
    }
    for name in ["images-b.mp4", "iphone.mov"] {
        let mut p = project(&file(name), 2.0);
        let mut l = clip(2, 50, 0.0, 2.0, Take::default());
        if let Kind::Image(i) = &mut l.kind {
            (i.neat, i.look.fine) = (Some(Neat::default()), 0.5);
        }
        p.scenes[0].layers.push(l);
        let (_, all) = exported(&p, &format!("export-net-{name}"));
        assert_eq!(all, (0..60).collect::<Vec<u32>>(), "{name}");
        // Les voisines ne font pas relire le fichier.
        assert_eq!(p.videos[&50].jumps(), 1, "{name}");
    }
}

#[test]
fn the_light_copy_loses_its_grain_too() {
    let v = Arc::new(open("ecran.mkv"));
    v.prepare(&temp("copie-nette"));
    v.sketch(1.9, 1.0).unwrap();
    wait(&v);
    let mut p = project(&file("ecran.mkv"), 2.0);
    let mut l = clip(2, 50, 0.0, 2.0, Take::default());
    if let Kind::Image(i) = &mut l.kind {
        i.neat = Some(Neat { force: 1.0, detail: 0.0 });
    }
    p.scenes[0].layers.push(l);
    p.videos.insert(50, v.clone());
    let o = Options { quality: motion_core::render::Quality::Draft, ..Options::fit(&p, 160) };
    for i in [0, 13, 40, 59] {
        let shown = Asset::plain(render(&p, i as f64 / 30.0 + 0.001, &o));
        assert_eq!(number(&shown).0, i, "image {i}");
    }
}

#[test]
fn a_slow_or_fast_export_reads_the_video_once() {
    let take = Take { smooth: false, ..Take::default() };
    let mut p = project(&file("images-b.mp4"), 4.0);
    p.scenes[0].layers.push(clip(2, 50, 0.0, 4.0, Take { speed: 0.5, ..take.clone() }));
    let (_, all) = exported(&p, "export-lent");
    assert_eq!(all, (0..120).map(|i| i / 2).collect::<Vec<u32>>());
    assert_eq!(p.videos[&50].jumps(), 1);
    // Fondues, une image sur deux est un mélange, et on ne lit toujours la vidéo qu'une fois.
    let mut p = project(&file("images-b.mp4"), 4.0);
    p.scenes[0].layers.push(clip(2, 50, 0.0, 4.0, Take { speed: 0.5, ..Take::default() }));
    let (film, _) = exported(&p, "export-adouci");
    for i in 0..118 {
        let want = [0.0, 0.5, 1.0, 0.5][i % 4];
        let got = odd(&film.picture(i as f64 / 30.0, 1.0).unwrap());
        assert!((got - want).abs() < 0.08, "image {i} : {got}");
    }
    assert_eq!(p.videos[&50].jumps(), 1);

    p.scenes[0].duration = 1.0;
    p.scenes[0].layers = vec![clip(2, 50, 0.0, 1.0, Take { speed: 2.0, ..take.clone() })];
    let (film, all) = exported(&p, "export-rapide");
    assert_eq!(all, (0..30).map(|i| i * 2).collect::<Vec<u32>>());
    // Le claquement à 1 s s'entend à 0,5 s.
    let a = film.sound().unwrap();
    let start = (0..200).map(|i| i as f64 * 0.005).find(|t| a.peak(*t, *t) > 0.3).unwrap();
    assert!((start - 0.5).abs() < 0.035, "{start}");
}

#[test]
fn an_export_at_a_changing_speed_shows_the_right_pictures() {
    let v = open("images-b.mp4");
    std::thread::scope(|s| {
        for (k, (kind, name)) in RampKind::ALL.into_iter().enumerate() {
            let v = &v;
            s.spawn(move || {
                let t = Take { ramp: Some(Ramp { force: 0.8, ..Ramp::new(kind, 0.0, 2.0, None) }), ..Take::default() };
                let long = (t.left(2.0) * 30.0).floor() / 30.0;
                let mut p = project(&file("images-b.mp4"), long);
                p.scenes[0].layers.push(clip(2, 50, 0.0, long, Take { smooth: false, ..t.clone() }));
                let (_, all) = exported(&p, &format!("export-varie-{k}"));
                let want: Vec<u32> = (0..all.len()).map(|i| shown(v, t.source(i as f64 / 30.0, 2.0))).collect();
                assert_eq!(all, want, "{name}");
                assert_eq!(p.videos[&50].jumps(), 1, "{name}");
                // Adouci : fondu dans les passages lents, une seule image dans les rapides.
                p.scenes[0].layers[0] = clip(2, 50, 0.0, long, t.clone());
                let (film, _) = exported(&p, &format!("export-varie-doux-{k}"));
                let (mut melted, mut whole) = (0, 0);
                for i in 0..all.len() {
                    let at = t.source(i as f64 / 30.0, 2.0);
                    let speed = t.pace().course().speed(at);
                    let n = odd(&film.picture(i as f64 / 30.0, 1.0).unwrap());
                    if speed >= 1.0 {
                        assert!((n - (want[i] % 2) as f32).abs() < 0.1, "{name}, image {i} à {speed}× : {n}");
                        whole += 1;
                    } else if (0.15..0.85).contains(&n) {
                        melted += 1;
                    }
                }
                assert!(melted > 10 && whole > 5, "{name} : {melted} fondues, {whole} entières");
            });
        }
    });
}

#[test]
fn an_export_reads_a_video_cut_in_pieces_without_starting_over() {
    let mut p = project(&file("images-b.mp4"), 1.0);
    // Deux moments de la même vidéo d'une scène à l'autre, avec un fondu entre les deux, puis une boucle.
    p.scenes[0].layers.push(clip(2, 50, 0.0, 1.0, Take { from: 1.0, ..Take::default() }));
    p.scenes[0].transition = Transition { kind: TransitionKind::Panel, dir: motion_core::Dir::Up, dur: 0.3, color: None, late: false };
    let mut b = Scene::new(3, "b", 2.0, Fill::solid(Color::hex(0x000000)));
    let looped = Take { from: 1.5, looped: true, muted: true, ..Take::default() };
    b.layers.push(clip(4, 50, 0.0, 2.0, looped));
    p.scenes.push(b);
    let (film, all) = exported(&p, "export-morceaux");
    assert_eq!(all[..21], (30..51).collect::<Vec<u32>>());
    let wanted: Vec<u32> = (0..60).map(|i| 45 + i % 15).collect();
    assert_eq!(all[30..], wanted);
    // Deux scènes et trois reprises de boucle : pas une par image.
    assert!(p.videos[&50].jumps() <= 6, "{}", p.videos[&50].jumps());
    // Le claquement est au début du passage de la première scène ; la seconde est muette.
    let a = film.sound().unwrap();
    assert!(a.peak(0.0, 0.05) > 0.3 && a.peak(0.1, 3.0) < 0.05);
}

#[test]
fn a_video_that_vanishes_during_the_export_stops_it() {
    let dir = temp("coupure");
    let path = dir.join("v.mp4");
    std::fs::copy(file("images-b.mp4"), &path).unwrap();
    let mut p = project(&path, 2.0);
    p.scenes[0].layers.push(clip(2, 50, 0.0, 2.0, Take::default()));
    std::fs::File::create(&path).unwrap();
    let e = export::run(&p, &Settings { side: 96, ..Default::default() }, &dir.join("x.mp4"), &Default::default());
    assert!(e.unwrap_err().contains("v.mp4"));
    assert!(std::fs::read_dir(&dir).unwrap().count() == 1, "aucun fichier incomplet");
}

#[test]
fn the_mix_follows_the_layers() {
    let mut p = project(&file("images-b.mp4"), 4.0);
    p.scenes[0].layers.push(clip(2, 50, 0.5, 3.5, Take { from: 0.25, volume: 0.5.into(), ..Take::default() }));
    let loud = |p: &Project| {
        let mix = Mix::new(p);
        let mut out = vec![[0.0f32; 2]; 48_000 * 4];
        mix.read(0, &mut out);
        let hits: Vec<usize> = (0..out.len()).filter(|i| out[*i][0].abs() > 0.1).collect();
        let first = hits.first().map(|i| *i as f64 / 48_000.0);
        (first, hits.len(), out.iter().fold(0f32, |m, f| m.max(f[0].abs())))
    };
    // Claquement à 1 s du fichier, soit 0,75 s après le début du calque.
    let (at, n, peak) = loud(&p);
    assert!((at.unwrap() - 1.25).abs() < 0.011 && peak < 0.5, "{at:?} {peak}");
    // En boucle, il revient toutes les 1,75 s.
    *p.scenes[0].layers[0].take_mut().unwrap() = Take { from: 0.25, looped: true, volume: 0.5.into(), ..Take::default() };
    assert!(loud(&p).1 > n * 3 / 2);
    // Avant que le son soit lu, la lecture se fait sans lui.
    assert!(Mix::ready(&project(&file("images-b.mp4"), 4.0)).is_silent());
    p.scenes[0].layers[0].take_mut().unwrap().muted = true;
    assert_eq!(loud(&p).0, None);
    assert!(Mix::new(&p).is_silent());
}

#[test]
fn the_sound_follows_the_speed() {
    let hits = |p: &Project| {
        let mut out = vec![[0.0f32; 2]; 48_000 * 8];
        Mix::new(p).read(0, &mut out);
        // Instants où un claquement commence après un silence.
        let loud = |i: usize| out[i][0].abs() > 0.1;
        let mut found: Vec<f64> = Vec::new();
        for i in (0..out.len()).filter(|i| loud(*i)) {
            let t = i as f64 / 48_000.0;
            if found.last().is_none_or(|l| t - l > 0.4) {
                found.push(t);
            }
        }
        found
    };
    let near = |a: Vec<f64>, b: &[f64]| {
        assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.045), "{a:?} au lieu de {b:?}");
    };
    // Claquement à 1 s du fichier ; le calque montre la suite de 0,25 s, à partir de 0,5 s.
    let mut p = project(&file("images-b.mp4"), 8.0);
    let take = Take { from: 0.25, ..Take::default() };
    for (speed, at) in [(1.0, 1.25), (0.5, 2.0), (2.0, 0.875), (0.25, 3.5)] {
        p.scenes[0].layers = vec![clip(2, 50, 0.5, 8.0, Take { speed, ..take.clone() })];
        near(hits(&p), &[at]);
    }
    // En boucle à double vitesse, il revient toutes les 0,875 s. Coupé, il ne bouge pas.
    p.scenes[0].layers = vec![clip(2, 50, 0.5, 4.5, Take { speed: 2.0, looped: true, ..take.clone() })];
    let want = [0.875, 1.75, 2.625, 3.5, 4.375];
    near(hits(&p), &want);
    let b = p.scenes[0].layers[0].split(2.1, 3).unwrap();
    p.scenes[0].layers.push(b);
    near(hits(&p), &want);

    // Quand la vitesse varie, il s'entend au moment où son image passe, en boucle et coupé aussi.
    for (kind, name) in RampKind::ALL {
        let t = Take { speed: 0.8, ramp: Some(Ramp::new(kind, 0.25, 2.0, None)), ..take.clone() };
        let first = 0.5 + t.between(0.25, 1.0);
        let mut q = p.clone();
        q.scenes[0].layers = vec![clip(2, 50, 0.5, 8.0, t.clone())];
        // Un son étiré l'est aussi en son début : au plus fort du ralenti, on compte en temps de vidéo.
        let most = 0.045f64.max(0.02 / t.pace().course().speed(1.0));
        let near = |a: Vec<f64>, b: &[f64]| {
            let ok = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < most);
            assert!(ok, "{name} : {a:?} au lieu de {b:?}");
        };
        near(hits(&q), &[first]);
        assert!((t.source(first - 0.5, 2.0) - 1.0).abs() < 1e-6, "{name}");
        let turn = t.left(2.0);
        let want: Vec<f64> = (0..9).map(|k| first + k as f64 * turn).filter(|x| *x < 7.7).collect();
        q.scenes[0].layers = vec![clip(2, 50, 0.5, 7.75, Take { looped: true, ..t.clone() })];
        near(hits(&q), &want);
        let cut = first + turn * 0.4;
        let b = q.scenes[0].layers[0].split(cut, 3).unwrap();
        q.scenes[0].layers.push(b);
        near(hits(&q), &want);
    }

    // La lecture attend que le son soit prêt, puis garde le même : il ne repart pas à chaque image.
    let v = p.videos[&50].clone();
    v.tune(&[], None);
    assert!(Mix::ready(&p).is_silent());
    v.tune(&[2.0.into(), 1.0.into()], None);
    let end = Instant::now() + Duration::from_secs(5);
    while v.paced_ready(2.0.into()).is_none() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mix = Mix::ready(&p);
    assert!(mix == Mix::new(&p) && !mix.is_silent());
    v.tune(&[2.0.into()], None);
    assert!(mix == Mix::ready(&p));

    // La voix améliorée prend le relais une fois prête à cette vitesse ; d'ici là, l'original continue.
    let care = motion_core::Care::default();
    let mut q = p.clone();
    q.care.insert(50, care);
    let heard = |m: &Mix| {
        let mut out = vec![[0.0; 2]; 96_000];
        m.read(0, &mut out);
        assert!(!m.is_silent());
        out
    };
    while heard(&Mix::ready(&q)) == heard(&mix) {
        assert!(Instant::now() < end);
        v.tune(&[2.0.into()], q.care_of(50));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(Mix::ready(&q) == Mix::new(&q) && Mix::ready(&q) != mix);
    assert!(Mix::preview(&q, Some(50)) == mix);
}

#[test]
fn a_part_of_a_long_recording_is_a_video_of_its_own() {
    for name in GOOD {
        let all = open(name);
        // Au milieu d'un groupe d'images, là où rien n'est complet.
        let (a, b) = (0.7, 1.5);
        let v = Video::part(&file(name), a, b).unwrap();
        assert!((v.duration - 0.8).abs() < 1e-6 && v.from == Some(a) && v != all, "{name} : {}", v.duration);
        for i in 21..45 {
            assert_eq!(shown(&v, i as f64 / 30.0 - a + 0.01), i, "{name}");
        }
        assert_eq!(shown(&v, 0.0), 21, "{name}");
        // Le son part au même instant.
        if let (Some(x), Some(y)) = (all.sound(), v.sound()) {
            assert!((y.duration() - 0.8).abs() < 1e-3, "{name}");
            for k in 0..8 {
                // À un centième près : un son peut commencer juste à la limite.
                let (t, u) = (k as f64 * 0.1, k as f64 * 0.1 + 0.1);
                let near = |p: &motion_core::Audio, o: f64, q: &motion_core::Audio, r: f64| p.peak(o + t + 0.01, o + u - 0.01) < q.peak((r + t - 0.01).max(0.0), r + u + 0.01) + 0.03;
                assert!(near(x, a, y, 0.0) && near(y, 0.0, x, a), "{name} à {t}");
            }
        }
        // Un projet s'en souvient, et la retrouve.
        let mut p = Project::fresh(motion_core::Aspect::Wide);
        let id = p.keep_video(Arc::new(v));
        let f = std::env::temp_dir().join(format!("hetsika-essai-partie-{}-{name}.motion", std::process::id()));
        p.save(&f).unwrap();
        let q = Project::load(&f).unwrap();
        let found = q.videos[&id].find(None).unwrap();
        assert!(found == *p.videos[&id] && shown(&found, 0.0) == 21, "{name}");
        _ = std::fs::remove_file(&f);
    }
    assert!(Video::part(&file("images-b.mp4"), 1.0, 1.0).is_err() && Video::part(&file("images-b.mp4"), 9.0, 12.0).is_err());
    assert!(Video::whole(&file("images-b.mp4")).is_ok_and(|v| v.from.is_none()));
}
