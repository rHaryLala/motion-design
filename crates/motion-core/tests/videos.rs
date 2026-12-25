//! Lecture de vraies vidéos. Chaque image d'essai porte son numéro en bandes claires et sombres
//! (voir `tools/videos.py`), et son coin haut gauche est rouge.

use motion_core::{Asset, Video};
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
    for name in ["iphone.mov", "telephone.mp4"] {
        let v = Arc::new(open(name));
        v.prepare(&dir);
        // Rien à refaire une fois la copie prête.
        v.sketch(1.9, 1.0).unwrap();
        let missing = motion_core::video::wanted();
        wait(&v);
        assert!(missing.iter().all(|w| w.ready()));
        for i in 0..19 {
            let t = i as f64 / 10.0 + 0.001;
            let (light, exact) = (v.sketch(t, 1.0).unwrap(), v.picture(t, 1.0).unwrap());
            assert_eq!(number(&light), number(&exact), "{name} à {t}");
        }
        assert!(motion_core::video::wanted().is_empty());
        let again = Arc::new(open(name));
        // La préparation range le fichier juste après avoir annoncé la dernière image.
        std::thread::sleep(Duration::from_millis(200));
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
