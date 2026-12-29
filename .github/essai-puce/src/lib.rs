//! L'encodeur du système, seul : avant et après la correction.
#![cfg(all(test, target_os = "macos"))]
use std::time::Instant;
mod avant;
#[path = "../../../crates/motion-core/src/export/hard/mac.rs"]
mod apres;

type Out<'a> = &'a mut dyn FnMut(&[u8]) -> Result<(), String>;
#[derive(Clone, Copy)]
struct Shape { w: u32, h: u32, fps: u32, bps: u32 }
struct Yuv { y: Vec<u8>, u: Vec<u8>, v: Vec<u8> }
fn weave(f: &Yuv, out: &mut [u8]) {
    for ((o, u), v) in out.chunks_exact_mut(2).zip(&f.u).zip(&f.v) { o.copy_from_slice(&[*u, *v]); }
}
macro_rules! run {
    ($m:ident, $w:expr, $h:expr, $n:expr) => {{
        let (w, h) = ($w as usize, $h as usize);
        let go = || -> Result<u32, String> {
            let mut c = $m::Chip::new(Shape { w: $w, h: $h, fps: 30, bps: 4_000_000 }, "x".as_ref())?;
            let mut got = 0;
            for i in 0..$n {
                let t = Instant::now();
                let f = Yuv { y: (0..w * h).map(|k| ((k + i * 6) % w / 4) as u8).collect(), u: vec![90; w * h / 4], v: vec![160; w * h / 4] };
                c.push(&f, &mut |_| { got += 1; Ok(()) })?;
                if t.elapsed().as_millis() > 300 || i < 9 { println!("  image {i} : {got} rendues, {:?}", t.elapsed()); }
            }
            c.finish(&mut |_| { got += 1; Ok(()) })?;
            Ok(got)
        };
        let t = Instant::now();
        let r = go();
        println!("{} {w} x {h} : {r:?} en {:?}", stringify!($m), t.elapsed());
        r
    }};
}
#[test]
fn a_avant() { let _ = run!(avant, 640, 360, 14); }
#[test]
fn b_apres() {
    for (w, h) in [(640, 360), (1920, 1080), (1080, 1920)] { assert_eq!(run!(apres, w, h, 60), Ok(60)); }
}
