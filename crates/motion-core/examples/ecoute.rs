//! Outil de contrôle : ce que le moteur d'écoute entend dans des fichiers.
//!
//!     cargo run --release --example ecoute -- voix.wav video.m4a        le texte de chacun
//!     cargo run --release --example ecoute -- -v voix.wav               chaque mot et ses instants
//!     cargo run --release --example ecoute -- -n 2 voix.wav             avec deux cœurs

use motion_core::Audio;
use motion_core::listen::{Ear, Job, cores};
use std::time::Instant;

fn main() {
    let (mut files, mut each, mut n) = (Vec::new(), false, cores());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-v" => each = true,
            "-n" => n = args.next().and_then(|v| v.parse().ok()).expect("nombre de cœurs"),
            _ => files.push(a),
        }
    }
    let t = Instant::now();
    let ear = Ear::load(n).unwrap();
    eprintln!("moteur prêt en {:.2} s", t.elapsed().as_secs_f32());
    let (mut sound, mut spent) = (0.0, 0.0);
    for f in &files {
        let a = Audio::decode(f, std::fs::read(f).unwrap()).unwrap();
        let t = Instant::now();
        let words = ear.listen(&a, (0.0, a.duration()), &Job::default()).unwrap();
        spent += t.elapsed().as_secs_f64();
        sound += a.duration();
        if each {
            words.iter().for_each(|w| println!("{:7.2} {:7.2}  {}", w.from, w.to, w.text));
        } else {
            println!("{f}\t{}", words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        }
    }
    eprintln!("{sound:.0} s de son en {spent:.1} s : {:.1} fois plus vite que la voix, {n} cœurs", sound / spent.max(1e-3));
}
