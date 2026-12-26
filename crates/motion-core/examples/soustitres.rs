//! Outil de contrôle : une voix écoutée, puis ses sous-titres dans les cinq styles, sur de vraies photos.
//!
//!     cargo run --release --example soustitres -- voix.m4a tall planche.png 5 300
//!     cargo run --release --example soustitres -- voix.m4a wide video.mp4 1
//!     cargo run --release --example soustitres -- voix.m4a tall essai.motion

use motion_core::captions::Source;
use motion_core::export::{Progress, Settings, run};
use motion_core::listen::{Job, listen};
use motion_core::render::{Options, render};
use motion_core::*;
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize, d: u32| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let sound = Arc::new(Audio::decode("voix", std::fs::read(&a[0]).unwrap()).unwrap());
    let words = listen(&sound, (0.0, sound.duration()), &Job::default()).unwrap();
    let aspect = if a[1] == "wide" { Aspect::Wide } else { Aspect::Tall };
    let mut p = Project::blank(aspect);
    p.scenes[0].duration = sound.duration() + 0.5;
    p.scenes[0].background = Fill::solid(Color::WHITE);
    let id = p.keep_audio(sound.clone());
    let sid = p.new_id();
    p.sounds.push(Sound { fade_out: 0.0, start: 0.0, ..Sound::new(sid, id, &sound, 0.0) });
    p.caption_words(Source::Sound(id), &words);
    let (w, h) = (p.width as f32, p.height as f32);
    let photos = ["visage1.jpg", "rizieres.jpg", "", "etudiants.jpg", "sport.jpg"];
    let dress = |p: &mut Project, i: usize| {
        p.scenes[0].layers.clear();
        let name = photos[i % photos.len()];
        if name.is_empty() {
            return;
        }
        let bytes = std::fs::read(format!("{}/assets/pictures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let pic = Asset::decode(name, bytes).unwrap();
        let k = (w / pic.image.width() as f32).max(h / pic.image.height() as f32);
        let size = vec2(pic.image.width() as f32 * k, pic.image.height() as f32 * k).into();
        let asset = p.keep_asset(Arc::new(pic));
        let kind = Kind::Image(ImageProps {
            asset,
            size,
            radius: 0.0,
            look: PhotoLook::default(),
            video: None,
            cut: Default::default(),
            mount: None,
        });
        let id = p.new_id();
        let mut l = Layer::new(id, name, kind, 0.0, 3600.0);
        l.pos = vec2(w / 2.0, h / 2.0).into();
        p.scenes[0].layers.push(l);
    };
    // Un projet à ouvrir dans l'application, sans ses sous-titres : c'est elle qui écoute.
    if a[2].ends_with(".motion") {
        dress(&mut p, 0);
        p.captions = None;
        p.save(a[2].as_ref()).unwrap();
        return;
    }
    if a[2].ends_with(".mp4") {
        dress(&mut p, 0);
        p.restyle(Look::new(Style::ALL[num(3, 0) as usize], p.width, p.height));
        run(&p, &Settings { side: 1080, fps: 30, ..Default::default() }, a[2].as_ref(), &Progress::default()).unwrap();
        return;
    }
    let cols = num(3, 5);
    let o = Options::fit(&p, num(4, 300));
    let (tw, th) = (o.width + 6, o.height + 6);
    let mut sheet = tiny_skia::Pixmap::new(tw * cols, th * 5).unwrap();
    sheet.fill(tiny_skia::Color::from_rgba8(90, 90, 100, 255));
    for (r, style) in Style::ALL.into_iter().enumerate() {
        p.restyle(Look::new(style, p.width, p.height));
        let all = p.subtitles();
        println!("{}", style.label());
        all.iter().for_each(|s| println!("   {:5.2} {:5.2}  {}", s.start, s.end, s.text));
        for c in 0..cols as usize {
            dress(&mut p, c);
            let s = &all[(c * all.len()) / cols as usize];
            let t = s.start + (s.end - s.start) * 0.62;
            let pm = render(&p, t, &o);
            let at = ((c as u32 * tw) as i32 + 3, (r as u32 * th) as i32 + 3);
            sheet.draw_pixmap(at.0, at.1, pm.as_ref(), &Default::default(), Default::default(), None);
        }
    }
    sheet.save_png(&a[2]).unwrap();
    // Ce que coûtent les sous-titres d'une longue vidéo, en 4K.
    let many: Vec<_> = (0..200).flat_map(|k| words.iter().map(move |w| listen::Heard { from: w.from + k as f64 * 14.0, to: w.to + k as f64 * 14.0, ..w.clone() })).collect();
    for style in Style::ALL {
        p.restyle(Look::new(style, p.width, p.height));
        let t = std::time::Instant::now();
        p.caption_words(Source::Sound(id), &many);
        let cut = t.elapsed().as_secs_f32();
        p.scenes[0].layers.clear();
        let o = Options::fit(&p, p.width * 2);
        let time = |p: &Project| {
            let t = std::time::Instant::now();
            (0..8).for_each(|i| drop(render(p, 5.2 + 0.03 * i as f64, &o)));
            t.elapsed().as_secs_f32() / 8.0 * 1000.0
        };
        let (with, without) = (time(&p), time(&Project { captions: None, ..p.clone() }));
        println!("{:18} {} sous-titres rangés en {cut:.2} s, {:.1} ms par image 4K", style.label(), p.captions.as_ref().unwrap().items.len(), with - without);
    }
}
