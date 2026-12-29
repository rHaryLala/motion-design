//! Le style publicité : de grands panneaux inclinés aux arêtes de lumière, un sujet qui flotte, des chiffres qui
//! montent et une flèche qui grandit. Les chiffres sont des exemples à remplacer : rien n'est affirmé sur l'université.

use super::school::{DEEP, slide};
use super::*;

const BOLD: &str = "Poppins";
const SERIF: &str = "Playfair Display";
const SOFT: Color = Color::hex(0xDCE4FF);
const NIGHT: Color = Color::hex(0x03050F);
const EDGE: Color = Color::hex(0x3E66FF);
const LEAN: f32 = -27.0;

/// Fond bleu profond, et deux grands panneaux sombres dont les arêtes brillent.
fn stage(b: &mut Build, arrive: bool) {
    let (w, h, end) = (b.w, b.h, b.s.duration);
    let l = b.shape("Lumière", ShapeKind::Rect, w * 2.6, h * 2.6, BLUE, w * 0.55, h * 0.42);
    l.fill = Fill::radial(BLUE.alpha(150), BLUE.alpha(0));
    b.plane(1.6);
    let long = w.hypot(h) * 1.5;
    let tall = h > w * 1.2;
    let wide = if tall { w * 0.36 } else { w * 0.17 };
    let (one, two) = b.by((w * 0.02, w * 1.0), (w * 0.17, w * 0.72), (w * 0.05, w * 0.93));
    for (i, x) in [one, two].into_iter().enumerate() {
        let (s, c) = LEAN.to_radians().sin_cos();
        let way = if i == 0 { 1.0 } else { -1.0 };
        let lay = |b: &mut Build, name: &str, pw: f32, off: f32, fill: Fill| {
            let l = b.shape(name, ShapeKind::Rect, pw, long, NIGHT, x + off * c, h / 2.0 + off * s);
            l.fill = fill;
            l.rot = LEAN.into();
            // Les panneaux glissent l'un vers l'autre, tout doucement.
            let p = l.pos.v;
            l.pos.keys = vec![key(0.0, vec2(p.x - way * w * 0.018, p.y), Ease::Out), key(end, vec2(p.x + way * w * 0.018, p.y), Ease::Linear)];
            if arrive {
                l.enter = slide(Preset::Slide, 0.9, if i == 0 { Dir::Left } else { Dir::Right }, 0.06 * i as f32);
            }
        };
        lay(b, "Panneau", wide, 0.0, Fill::linear(NIGHT, Color::hex(0x060B24), 0.0));
        let e = w.min(h) * 0.02;
        lay(b, "Arête", e, (wide + e) / 2.0, Fill::linear(EDGE, BLUE.shade(0.55), 90.0));
        if i == 0 {
            b.hit(Sfx::Whoosh, 0.45, 0.0);
        }
        b.plane([1.0, 0.7][i]);
    }
}

/// Un socle rond, vu légèrement de dessus. `y` : son dessus.
fn column(b: &mut Build, wide: f32, x: f32, y: f32, at: f32) {
    let foot = b.h * 1.08;
    let side = Fill::linear(EDGE, BLUE.shade(0.3), 0.0);
    let up = |l: &mut Layer| l.enter = Some(Motion::new(Preset::Slide, 0.9).dir(Dir::Up).amount(2.0).delay(at));
    let l = b.shape("Socle", ShapeKind::Rect, wide, foot - y, BLUE, x, (y + foot) / 2.0);
    l.fill = side;
    up(l);
    let l = b.shape("Dessus du socle", ShapeKind::Ellipse, wide, wide * 0.2, BLUE.shade(0.5), x, y);
    l.fill = Fill::linear(BLUE.shade(0.75), BLUE.shade(0.35), 0.0);
    up(l);
}

/// Le titre de la marque, en haut à gauche.
fn brand(b: &mut Build, s: &str, line: &str, x: f32, y: f32, size: f32, fit: f32) {
    let l = b.text(s, BOLD, 800, size, Color::WHITE, x, y);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Letter, 0.4).delay(0.2));
    b.hit(Sfx::Impact, 0.4, 0.0);
    let l = b.text(line, BOLD, 400, size * 0.34, SOFT, x + size * 0.05, y + size * 0.72);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Fade, 0.6).by(Unit::Word, 0.5).delay(0.55));
}

/// Un nombre qui monte, et sa légende, mot après mot. `x` : le bord où ils s'alignent.
fn figure(b: &mut Build, n: &str, about: &str, (x, y): (f32, f32), size: f32, align: Align, at: f32) {
    let l = b.text(n, SERIF, 700, size, Color::WHITE, x, y);
    tune(l, align, 0.0, 0.0);
    if let Kind::Text(t) = &mut l.kind {
        t.tally = Some(Tally { at, dur: 1.3 });
    }
    l.shadow = soft(110, 3.0, 22.0);
    l.enter = enter(Preset::Fade, 0.5, at);
    b.hit(Sfx::Click, 0.25, 0.0);
    let fit = b.w * 0.42;
    let l = b.text(about, BOLD, 400, size * 0.31, SOFT, x, y + size * 0.82);
    tune(l, align, 0.0, fit);
    l.shadow = soft(110, 2.0, 14.0);
    l.enter = Some(Motion::new(Preset::Slide, 0.9).by(Unit::Word, 0.6).dir(Dir::Up).amount(0.4).delay(at + 0.25));
}

/// Une personne ou un objet, deux chiffres, une flèche et une phrase.
pub fn product(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Le sujet", 5.0, Fill::linear(Color::hex(0x0A1A66), DEEP, 70.0), TransitionKind::Burn, Dir::Up);
    b.s.transition.dur = 0.7;
    let end = b.s.duration;
    stage(b, true);
    let (x, tall) = b.by((690.0, 1050.0), (w * 0.47, 930.0), (560.0, 640.0));
    let l = b.cutout(Picture::Laureate, tall, x, h - tall / 2.0 + 8.0);
    l.name = "Ton sujet".into();
    l.shadow = Some(Shadow { color: Color::BLACK.alpha(150), offset: vec2(-14.0, 10.0), blur: 60.0 });
    l.glow = Some(Glow { color: EDGE, radius: 46.0, strength: 0.55 });
    l.enter = Some(Motion::new(Preset::Whip, 0.7).dir(Dir::Up).amount(0.6).delay(0.1));
    l.scale.keys = vec![key(0.0, vec2(1.0, 1.0), Ease::Linear), key(end, vec2(1.05, 1.05), Ease::Linear)];
    b.plane(0.12);
    let (bx, by, bs) = b.by((70.0, 190.0, 140.0), (100.0, 110.0, 116.0), (64.0, 100.0, 104.0));
    let fit = b.by(w * 0.8, w * 0.36, w * 0.56);
    brand(b, "TON TITRE", "Une promesse, en une ligne.", bx, by, bs, fit);
    b.plane(-0.04);
    // La flèche naît d'un point et grandit d'un trait.
    let (ax, ay, a) = b.by((150.0, 1290.0, 160.0), (190.0, 750.0, 170.0), (128.0, 780.0, 128.0));
    let l = b.shape("Flèche d'angle", ShapeKind::Corner, a, a, Color::WHITE, ax, ay);
    l.start = 0.6;
    l.scale.keys = vec![key(0.0, vec2(0.02, 0.02), Ease::Glide), key(1.4, vec2(1.0, 1.0), Ease::Linear)];
    l.pos.keys = vec![key(0.0, vec2(ax - a * 0.5, ay - a * 0.5), Ease::Glide), key(1.4, vec2(ax, ay), Ease::Linear)];
    b.hit(Sfx::Whip, 0.4, 0.1);
    let s = b.by("Explique ton idée\nen une phrase\ncourte et simple.", "Explique ton idée en une\nphrase courte, simple\net facile à retenir.", "Explique ton\nidée en une\nphrase courte.");
    let (fit, size, low) = b.by((330.0, 36.0, 110.0), (460.0, 27.0, 82.0), (400.0, 27.0, 74.0));
    let l = b.text(s, BOLD, 400, size, SOFT, ax - a / 2.0, ay + a * 0.5 + low);
    tune(l, Align::Left, 0.0, fit);
    l.shadow = soft(140, 2.0, 18.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.9).by(Unit::Line, 0.45).delay(1.1));
    b.plane(-0.1);
    let (x, y, step, size) = b.by((1010.0, 430.0, 280.0, 130.0), (w - 100.0, 110.0, 250.0, 116.0), (w - 64.0, 110.0, 200.0, 96.0));
    figure(b, "3X", "Ton premier chiffre clé", (x, y), size, Align::Right, 1.5);
    figure(b, "95 %", "Ton deuxième chiffre clé", (x, y + step), size, Align::Right, 2.0);
    b.plane(-0.08);
    b.film(Make { force: b.by(0.1, 0.16, 0.12), ..Make::new(Move::Orbit) }, 0.0, &[]);
    b.cut(Sfx::LongWhoosh, 0.45);
}

/// Le logo flotte au-dessus d'un socle, entre des colonnes.
pub fn podium(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Le logo", 3.8, Fill::linear(Color::hex(0x0A1A66), DEEP, 70.0), TransitionKind::Fade, Dir::Up);
    stage(b, false);
    let c = w / 2.0;
    let u = w.min(h);
    let top = b.by(1220.0, 760.0, 720.0);
    for (i, k) in [2.6f32, 1.9, 1.35].into_iter().enumerate() {
        for side in [-1.0f32, 1.0] {
            column(b, u * 0.075, c + side * k * u * b.by(0.17, 0.32, 0.17), top + u * (0.16 - 0.05 * i as f32), 0.3 + 0.08 * i as f32);
        }
    }
    b.plane(0.5);
    let wide = u * 0.42;
    column(b, wide, c, top, 0.1);
    b.plane(0.12);
    let size = b.by(430.0, 400.0, 360.0);
    let l = b.shape("Ombre du logo", ShapeKind::Ellipse, wide * 0.6, wide * 0.09, NIGHT, c, top);
    l.blur = 10.0.into();
    l.enter = enter(Preset::Fade, 0.6, 0.7);
    let l = b.logo(size, c, top - size * 0.62);
    l.glow = Some(Glow { color: EDGE, radius: 70.0, strength: 0.6 });
    l.enter = Some(Motion::new(Preset::Slide, 1.0).dir(Dir::Up).amount(1.2).delay(0.3));
    let end = b.s.duration;
    let l = b.s.layers.last_mut().unwrap();
    let p = l.pos.v;
    l.pos.keys = vec![key(0.0, vec2(p.x, p.y + 10.0), Ease::Smooth), key(end * 0.55, vec2(p.x, p.y - 12.0), Ease::Smooth), key(end, vec2(p.x, p.y + 4.0), Ease::Linear)];
    b.hit(Sfx::Impact, 0.5, 0.2);
    b.plane(0.0);
    let (x, y, s) = b.by((70.0, 190.0, 120.0), (100.0, 110.0, 104.0), (64.0, 96.0, 88.0));
    brand(b, "ZURCHER", "Université Adventiste", x, y, s, w * 0.8);
    b.plane(-0.06);
    b.film(Make { force: b.by(0.12, 0.2, 0.14), ..Make::new(Move::Orbit) }, 0.0, &[]);
}

/// Deux chiffres à côté de la personne qui parle.
pub fn figures(b: &mut Build, _: u32) {
    onfilm::numbers(b, |b, i, x, y, size, align| {
        let (n, about) = [("3X", "Ton premier chiffre clé"), ("95 %", "Ton deuxième chiffre clé")][i];
        figure(b, n, about, (x, y), size, align, 0.6 + 0.9 * i as f32);
    });
}
