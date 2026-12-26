//! Outil de contrôle : planche d'images d'un template, ou export complet.
//!
//!     cargo run --release --example shot -- sheet "Reel affiches" tall planche.png 24
//!     cargo run --release --example shot -- scenes "Affiches animées" tall planche.png 6 3 300
//!     cargo run --release --example shot -- export "Breaking news" wide video.mp4 2160 60

use motion_core::export::{Progress, Settings, run};
use motion_core::render::{Options, render};
use motion_core::{Aspect, templates};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let aspect = match a[2].as_str() {
        "wide" => Aspect::Wide,
        "square" => Aspect::Square,
        _ => Aspect::Tall,
    };
    let t = templates::ALL.iter().find(|t| t.name == a[1]).expect("template inconnu");
    let p = (t.build)(aspect);
    let num = |i: usize, d: u32| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    match a[0].as_str() {
        // Une image par scène, juste avant son passage à la suivante, ou une planche à intervalles réguliers.
        "sheet" | "scenes" => {
            let whole = a[0] == "scenes";
            let n = if whole { p.scenes.len() as u32 } else { num(4, 24) };
            let cols = num(5, 8);
            let o = Options::fit(&p, num(6, if aspect == Aspect::Wide { 480 } else { 260 }));
            let (w, h) = (o.width + 6, o.height + 6);
            let mut sheet = tiny_skia::Pixmap::new(w * cols, h * n.div_ceil(cols)).unwrap();
            sheet.fill(tiny_skia::Color::from_rgba8(90, 90, 100, 255));
            for i in 0..n {
                let at = if whole {
                    let s = &p.scenes[i as usize];
                    p.scene_start(i as usize) + s.duration - s.transition.dur as f64 - 0.02
                } else {
                    p.duration() * (i as f64 + 0.5) / n as f64
                };
                let s = render(&p, at, &o);
                sheet.draw_pixmap(
                    (i % cols * w) as i32 + 3,
                    (i / cols * h) as i32 + 3,
                    s.as_ref(),
                    &Default::default(),
                    Default::default(),
                    None,
                );
            }
            sheet.save_png(&a[3]).unwrap();
        }
        "export" => {
            let s = Settings { side: num(4, 2160), fps: num(5, 30), ..Default::default() };
            let start = Instant::now();
            run(&p, &s, a[3].as_ref(), &Progress::default()).unwrap();
            let (n, d) = (p.frame_count(s.fps), start.elapsed().as_secs_f32());
            println!("{:?} : {n} images en {d:.1} s ({:.1} images/s)", s.size(&p), n as f32 / d);
        }
        _ => panic!("sheet, scenes ou export"),
    }
}
