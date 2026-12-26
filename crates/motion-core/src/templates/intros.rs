//! Intros de logo. Elles s'ouvrent avec le logo de l'université ; déposer une autre image dessus le change partout.
//! Rien n'y suppose donc un logo rond, ni même carré.

use super::school::{glide, slide};
use super::*;
use crate::Relief;

const INK: Color = Color::hex(0x1E1E22);
const PAPER: Color = Color::hex(0xECE7E2);

/// Le logo en volume, avec sa tranche et son ombre. `from`, `to` : trajet de la lumière, en degrés.
fn solid<'b>(b: &'b mut Build, size: f32, x: f32, y: f32, (from, to): (f32, f32), night: bool) -> &'b mut Layer {
    let end = b.s.duration;
    let k = size / 900.0;
    let l = b.logo(size, x, y);
    if let Kind::Image(i) = &mut l.kind {
        let mut r = Relief { height: 1.1, gloss: 1.0, ..Relief::default() };
        if night {
            (r.dim, r.light) = (0.85, Color::hex(0xFFF2DC));
        }
        r.angle.keys = vec![key(0.0, from, Ease::Smooth), key(end, to, Ease::Linear)];
        i.relief = Some(r);
    }
    l.extrude = Some(Extrude { depth: 40.0 * k, color: Color::hex(0x6B5A38) });
    l.shadow = Some(Shadow { color: Color::BLACK.alpha(if night { 170 } else { 110 }), offset: vec2(16.0 * k, 34.0 * k), blur: 40.0 * k });
    l
}

/// Lumière douce, posée sur le fond. Ronde : elle s'éteint pile au bord.
fn glow<'b>(b: &'b mut Build, name: &str, c: Color, x: f32, y: f32, size: f32) -> &'b mut Layer {
    let l = b.shape(name, ShapeKind::Ellipse, size, size, c, x, y);
    l.fill = Fill::radial(c, c.alpha(0));
    l
}

/// L'image sort d'une couleur unie. Un fondu du logo laisserait voir sa tranche au travers.
fn curtain(b: &mut Build, c: Color, dur: f64) {
    let l = b.veil(Fill::solid(c));
    l.name = "Ouverture".into();
    l.end = dur;
    l.opacity.keys = vec![key(0.0, 1.0, Ease::Smooth), key(dur, 0.0, Ease::Linear)];
}

// ---------------------------------------------------------------- en relief

/// Deux gros plans. La lumière rase les bords, la caméra glisse.
pub fn close(b: &mut Build, i: u32) {
    let first = i == 0;
    b.scene(["Gros plan", "Autre gros plan"][i as usize % 2], 1.35, Fill::linear(Color::hex(0xE9E9EE), Color::hex(0x8F8F9A), 60.0), TransitionKind::Fade, Dir::Left);
    b.s.transition.dur = 0.12;
    let (w, h, end) = (b.w, b.h, b.s.duration);
    let size = b.by(2350.0, 2700.0, 1900.0);
    // Le premier regarde le bord en haut à gauche, le second passe par le milieu.
    let (x, y) = if first { (w * 0.5 + size * 0.17, h * 0.5 + size * 0.24) } else { (w * 0.5 - size * 0.12, h * 0.5 - size * 0.1) };
    let l = solid(b, size, x, y, if first { (-100.0, 10.0) } else { (120.0, 10.0) }, false);
    // De si près, l'ombre se resserre : au large, elle ne se verrait pas.
    if let Some(s) = &mut l.shadow {
        s.blur = 42.0;
    }
    glide(l, end, if first { -150.0 } else { 130.0 }, if first { -60.0 } else { 80.0 });
    let turn = if first { (16.0, 7.0) } else { (-15.0, -5.0) };
    l.tilt_y.keys = vec![key(0.0, turn.0, Ease::Linear), key(end, turn.1, Ease::Linear)];
    l.tilt_x = (if first { 14.0 } else { -10.0 }).into();
    if first {
        b.hit(Sfx::LongWhoosh, 0.4, 0.8);
        curtain(b, Color::WHITE, 0.5);
    }
}

/// Le logo entier se redresse, son nom s'écarte dessous.
pub fn whole(b: &mut Build, _: u32) {
    b.scene("Logo", 3.6, Fill::radial(Color::WHITE, Color::hex(0xC9C9D2)), TransitionKind::Fade, Dir::Up);
    b.s.drift = 0.04;
    let (x, y, size) = b.by((540.0, 800.0, 760.0), (960.0, 450.0, 660.0), (540.0, 440.0, 600.0));
    let l = solid(b, size, x, y, (-120.0, 30.0), false);
    // Une ombre large et douce, de la forme du logo.
    l.shadow = Some(Shadow { color: Color::hex(0x24243A).alpha(170), offset: vec2(size * 0.035, size * 0.075), blur: size * 0.085 });
    l.tilt_y.keys = vec![key(0.0, 38.0, Ease::OutExpo), key(1.5, 0.0, Ease::Linear)];
    l.tilt_x.keys = vec![key(0.0, 12.0, Ease::OutExpo), key(1.5, 0.0, Ease::Linear)];
    l.scale.keys = vec![key(0.0, vec2(1.35, 1.35), Ease::OutExpo), key(1.3, vec2(1.0, 1.0), Ease::Linear)];
    b.hit(Sfx::Metal, 0.45, 0.35);
    let (y, size, fit) = b.by((1330.0, 46.0, 860.0), (900.0, 40.0, 1500.0), (880.0, 38.0, 900.0));
    let name = if b.a == Aspect::Wide { "UNIVERSITÉ ADVENTISTE ZURCHER" } else { "UNIVERSITÉ\nADVENTISTE ZURCHER" };
    let l = b.text(name, "Montserrat", 700, size, INK, x, y);
    tune(l, Align::Center, 340.0, fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.6;
    }
    l.enter = enter(Preset::Tracking, 1.0, 0.7);
}

// ---------------------------------------------------------------- dessiné

/// Le trait fait le tour du logo sur un mur de plâtre, puis les couleurs prennent.
pub fn drawn(b: &mut Build, _: u32) {
    b.scene("Dessin", 5.6, Fill::solid(Color::hex(0xF6F4EF)), TransitionKind::Fade, Dir::Up);
    b.s.drift = 0.05;
    let (w, h, end) = (b.w, b.h, b.s.duration);
    b.decor(DecorStyle::Plaster, 1, Fill::solid(Color::hex(0xF6F4EF)));
    // Le soleil passe par la fenêtre, un reflet bleu lui répond.
    let l = glow(b, "Soleil", Color::hex(0xFFE3A6).alpha(150), w * 0.2, h * 0.14, w.max(h) * 1.05);
    glide(l, end, w * 0.12, h * 0.05);
    let l = glow(b, "Reflet", BLUE.alpha(40), w * 0.72, h * 0.74, w.max(h) * 0.4);
    glide(l, end, -w * 0.16, 0.0);
    let l = b.veil(Fill::radial(Color::hex(0x5B564E).alpha(0), Color::hex(0x5B564E).alpha(70)));
    l.name = "Ombre des bords".into();
    let (x, y, size) = b.by((540.0, 800.0, 780.0), (960.0, 450.0, 700.0), (540.0, 440.0, 640.0));
    // Un peu de craie sous le dessin.
    let l = b.decor(DecorStyle::Hatch, 64, Fill::solid(Color::WHITE.alpha(170)));
    if let Kind::Decor(d) = &mut l.kind {
        (d.size, d.speed, d.seed) = (vec2(size * 0.78, size * 0.6), 0.0, 4);
    }
    l.name = "Craie".into();
    l.pos = vec2(x - size * 0.36, y + size * 0.26).into();
    l.enter = slide(Preset::Wipe, 1.2, Dir::Right, 0.1);
    let l = b.logo(size, x, y);
    l.stroke = Some(Stroke { color: Color::hex(0x26262A), width: 2.4 });
    l.enter = enter(Preset::Draw, 3.8, 0.0);
    b.hit(Sfx::LongWhoosh, 0.25, -2.0);
    b.hit(Sfx::Ding, 0.25, -0.5);
    let (y, size, fit) = b.by((1360.0, 96.0, 900.0), (920.0, 84.0, 1500.0), (890.0, 86.0, 920.0));
    let l = b.text("Université Adventiste Zurcher", "Caveat", 700, size, Color::hex(0x26262A), x, y);
    tune(l, Align::Center, 0.0, fit);
    l.enter = slide(Preset::Wipe, 1.5, Dir::Right, 1.9);
}

// ---------------------------------------------------------------- cinéma

/// Une lumière chaude tourne autour du logo dans le noir, la poussière flotte.
pub fn cinema(b: &mut Build, _: u32) {
    b.scene("Cinéma", 5.6, Fill::linear(Color::hex(0x17151A), Color::hex(0x08080A), 90.0), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.6;
    b.s.drift = 0.07;
    let (w, h, end) = (b.w, b.h, b.s.duration);
    let l = glow(b, "Lumière", Color::hex(0x584B3B), w * 0.76, h * 0.06, w.max(h) * 1.15);
    l.opacity.keys = vec![key(0.0, 0.0, Ease::Smooth), key(2.0, 1.0, Ease::Linear)];
    glide(l, end, w * 0.1, 0.0);
    let dust = Color::hex(0xE9CDA6);
    let l = b.decor(DecorStyle::Particles, 46, Fill::solid(dust.alpha(170)));
    l.name = "Poussière".into();
    if let Kind::Decor(d) = &mut l.kind {
        (d.speed, d.scale) = (0.35, 0.5);
    }
    l.enter = enter(Preset::Fade, 1.6, 0.2);
    let (x, y, size) = b.by((540.0, 800.0, 760.0), (960.0, 430.0, 620.0), (540.0, 430.0, 580.0));
    let l = solid(b, size, x, y, (-110.0, 42.0), true);
    l.tilt_y.keys = vec![key(0.0, -16.0, Ease::Smooth), key(end, 5.0, Ease::Linear)];
    b.hit(Sfx::LongRiser, 0.3, 1.3);
    b.hit(Sfx::Impact, 0.45, 1.6);
    // Quelques poussières passent aussi devant, plus grosses et plus floues.
    let l = b.decor(DecorStyle::Particles, 12, Fill::solid(dust.alpha(120)));
    l.name = "Poussière proche".into();
    if let Kind::Decor(d) = &mut l.kind {
        (d.speed, d.scale, d.seed) = (0.6, 1.3, 21);
    }
    l.blur = 5.0.into();
    l.enter = enter(Preset::Fade, 1.6, 0.6);
    let a = b.a;
    let (sy, sz) = b.by((1330.0, 78.0), (890.0, 66.0), (850.0, 64.0));
    // En large, les deux mots se suivent ; ailleurs, l'un sous l'autre.
    let (tx, zx, zy, left, right) = match a {
        Aspect::Wide => (1000.0, 1040.0, sy, Align::Right, Align::Left),
        _ => (x, x, sy + sz * 1.5, Align::Center, Align::Center),
    };
    let l = b.text("UNIVERSITÉ", "Inter Tight", 300, sz, Color::hex(0xF1ECE4), tx, sy);
    tune(l, left, 230.0, 820.0);
    l.enter = Some(Motion::new(Preset::Blur, 1.2).by(Unit::Letter, 0.6).delay(1.5));
    let l = b.text("ZURCHER", "Inter Tight", 900, sz, Color::WHITE, zx, zy);
    tune(l, right, 230.0, 820.0);
    l.enter = Some(Motion::new(Preset::Blur, 1.1).by(Unit::Letter, 0.6).delay(2.0));
    curtain(b, Color::BLACK, 1.4);
}

// ---------------------------------------------------------------- rapide

/// Deux secondes : trois pans de couleur claquent, le logo et le nom arrivent.
pub fn quick(b: &mut Build, _: u32) {
    b.scene("Rapide", 2.0, Fill::solid(Color::hex(0x141416)), TransitionKind::Panel, Dir::Left);
    b.s.drift = 0.04;
    let a = b.a;
    // En large, les bandes montent ; ailleurs, elles coupent l'image en deux étages.
    let tall = a != Aspect::Wide;
    // Bandes en biais, bien plus longues que l'image. `edge` : où commence la couleur, au milieu de l'image.
    let (edge, band, turn) = b.by((890.0, 220.0, -12.0), (790.0, 262.0, 14.0), (560.0, 120.0, -12.0));
    let (w, h) = (b.w, b.h);
    let dir = if tall { Dir::Up } else { Dir::Left };
    for (name, c, from, size, at) in [("Pan clair", PAPER, edge + band - 4.0, 2400.0f32, 0.12f32), ("Pan de couleur", BLUE, edge, band, 0.0)] {
        let mid = from + size / 2.0;
        // Le biais tourne autour du bord : le centre d'un pan large suit la pente.
        let (s, c2) = (turn as f32).to_radians().sin_cos();
        let off = mid - edge;
        let l = if tall {
            b.shape(name, ShapeKind::Rect, 3200.0, size, c, w / 2.0 - off * s, edge + off * c2)
        } else {
            b.shape(name, ShapeKind::Rect, size, 3200.0, c, edge + off * c2, h / 2.0 + off * s)
        };
        l.rot = turn.into();
        l.enter = slide(Preset::Whip, 0.45, dir, at);
        l.motion_blur = true;
    }
    b.hit(Sfx::Whip, 0.5, 0.0);
    let (x, y, size) = b.by((540.0, 480.0, 660.0), (410.0, 540.0, 560.0), (540.0, 262.0, 450.0));
    let l = b.logo(size, x, y);
    l.shadow = soft(120, 18.0, 40.0);
    l.enter = enter(Preset::ZoomOut, 0.42, 0.25);
    b.hit(Sfx::Impact, 0.55, 0.0);
    let (x, y, big, small) = b.by((90.0, 1390.0, 330.0, 54.0), (1130.0, 475.0, 330.0, 44.0), (70.0, 915.0, 250.0, 46.0));
    let fit = b.by(900.0, 700.0, 430.0);
    let l = b.text("UAZ", "Bebas Neue", 400, big, Color::hex(0x141416), x, y);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.45).by(Unit::Letter, 0.4).delay(0.5));
    // En carré, le nom se range à côté du sigle.
    let (nx, ny) = if a == Aspect::Square { (x + 330.0, y - small * 0.4) } else { (x + 4.0, y + big * 0.42 + small * 1.7) };
    let l = b.text("Université\nAdventiste Zurcher", "Montserrat", 700, small, Color::hex(0x141416), nx, ny);
    tune(l, Align::Left, 0.0, w - nx - 50.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.4).by(Unit::Line, 0.4).delay(0.7));
    let l = b.shape("Filet", ShapeKind::Rect, small * 3.0, small * 0.4, BLUE, nx + small * 1.5, ny + small * 1.9);
    l.enter = slide(Preset::Wipe, 0.3, Dir::Right, 0.95);
}
