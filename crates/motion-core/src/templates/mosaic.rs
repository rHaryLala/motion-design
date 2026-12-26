//! Intro en mosaïque : l'image arrive par carreaux, des vignettes s'allument, une lumière chaude passe.

use super::*;

const BLACK: Color = Color::hex(0x050608);
const WHITE: Color = Color::WHITE;
const AMBER: Color = Color::hex(0xF08A24);
const FONT: &str = "Inter Tight";

/// Place d'un carreau : la même grille que la transition « Mosaïque ».
fn cell(b: &Build, col: u32, row: u32) -> (f32, f32, f32, f32) {
    let (cols, rows) = crate::scene::tiles(b.w, b.h, 4.0);
    let (w, h) = (b.w / cols as f32, b.h / rows as f32);
    (w, h, (col as f32 + 0.5) * w, (row as f32 + 0.5) * h)
}

/// Petite photo qui jaillit en blanc sur son carreau, puis s'efface.
fn vignette(b: &mut Build, p: Picture, y: f32, (col, row): (u32, u32), from: f64, to: f64) {
    let (w, h, cx, cy) = cell(b, col, row);
    // Un pixel de plus, pour ne pas laisser de fente entre deux vignettes.
    let l = b.print(p, Mount { y, ..Mount::new(MountStyle::Full) }, w + 1.0, h + 1.0, cx, cy);
    l.name = "Vignette".into();
    (l.start, l.end) = (from, to);
    l.enter = Some(Motion::new(Preset::Flash, 0.6));
    l.exit = Some(Motion::new(Preset::Fade, 0.5));
}

/// La scène de la mosaïque, qui laisse sa place à la suivante carreau par carreau.
fn stage(b: &mut Build, name: &str, dur: f64, swap: f32, dir: Dir) {
    b.scene(name, dur, Fill::solid(BLACK), TransitionKind::Mosaic, dir);
    b.s.transition.dur = swap;
    b.p.grain = 0.45;
}

/// Lumière orange qui se promène, et carreaux qui respirent.
fn light(b: &mut Build, strength: u8, seed: u32) {
    let l = b.decor(DecorStyle::Blobs, 3, Fill::linear(AMBER.alpha(strength), Color::hex(0xB4521A).alpha(strength), 0.0));
    l.name = "Lumière chaude".into();
    l.blend = Blend::Screen;
    if let Kind::Decor(d) = &mut l.kind {
        (d.seed, d.speed) = (seed, 2.2);
    }
    let l = b.decor(DecorStyle::Tiles, 4, Fill::linear(WHITE.alpha(38), AMBER.alpha(46), 0.0));
    l.name = "Carreaux de lumière".into();
    if let Kind::Decor(d) = &mut l.kind {
        (d.seed, d.speed) = (seed + 1, 1.3);
    }
}

/// Bloc de texte fin : une ligne forte, une moyenne, une petite.
fn words(b: &mut Build, lines: [(&str, u16, f32); 3], align: Align, x: f32, y: f32, fit: f32, at: f32) {
    let mut y = y;
    for (i, (s, weight, size)) in lines.into_iter().enumerate() {
        y += if i == 0 { 0.0 } else { size * 0.62 };
        let l = b.text(s, FONT, weight, size, WHITE, x, y);
        tune(l, align, -5.0, fit);
        l.shadow = soft(150, 2.0, 22.0);
        l.enter = Some(Motion::new(Preset::Blur, 0.9).by(Unit::Letter, 0.6).delay(at + 0.22 * i as f32));
        l.exit = Some(Motion::new(Preset::Fade, 0.4));
        y += size * 0.62;
    }
}

/// Du noir, pour que la première image arrive elle aussi par carreaux.
pub fn dark(b: &mut Build, _: u32) {
    stage(b, "Départ", 1.5, 1.4, Dir::Right);
    b.shape("Noir", ShapeKind::Rect, b.w * 1.01, b.h * 1.01, BLACK, b.w / 2.0, b.h / 2.0);
    b.cut(Sfx::LongRiser, 0.35);
}

pub fn program(b: &mut Build, _: u32) {
    stage(b, "Le programme", 4.4, 1.2, Dir::Left);
    b.backdrop(Picture::Fields, 1.0, 1.08);
    b.veil(Fill::linear(BLACK.alpha(20), BLACK.alpha(150), 90.0));
    light(b, 120, 11);
    let spots = b.by([(0, 2), (1, 2), (1, 3), (2, 3)], [(0, 0), (0, 1), (1, 1), (1, 2)], [(0, 0), (0, 1), (1, 1), (1, 2)]);
    let pics = [(Picture::Library, 0.0), (Picture::Church, 0.2), (Picture::Class, 0.4), (Picture::Baobabs, -0.2)];
    for (i, (at, (p, y))) in spots.into_iter().zip(pics).enumerate() {
        vignette(b, p, y, at, 0.05 + 0.22 * i as f64, 2.4 + 0.18 * i as f64);
    }
    let (x, y, k) = b.by((110.0, 1400.0, 1.25), (1080.0, 720.0, 1.15), (560.0, 760.0, 0.88));
    let fit = b.by(860.0, 780.0, 470.0);
    words(b, [("Programme", 300, 120.0 * k), ("du vendredi", 300, 74.0 * k), ("Ouverture du sabbat", 500, 42.0 * k)], Align::Left, x, y, fit, 0.5);
    b.cut(Sfx::LongWhoosh, 0.4);
}

pub fn faces(b: &mut Build, _: u32) {
    stage(b, "Les visages", 4.4, 1.2, Dir::Left);
    b.s.drift = 0.05;
    let (w, h) = (b.w, b.h);
    let row = b.a == Aspect::Wide;
    let (fw, fh) = if row { (w / 4.0, h) } else { (w / 2.0, h / 2.0) };
    for (i, p) in [Picture::FaceA, Picture::FaceB, Picture::FaceC, Picture::FaceD].into_iter().enumerate() {
        let (c, r) = if row { (i, 0) } else { (i % 2, i / 2) };
        let m = Mount { y: -0.85, ..Mount::new(MountStyle::Full) };
        let l = b.print(p, m, fw + 1.0, fh + 1.0, (c as f32 + 0.5) * fw, (r as f32 + 0.5) * fh);
        l.name = format!("Visage {}", i + 1);
    }
    // Le bas seulement s'assombrit, pour porter le texte sans éteindre les visages.
    let vh = h * b.by(0.32, 0.5, 0.42);
    let l = b.shape("Fondu du bas", ShapeKind::Rect, w * 1.1, vh, BLACK, w / 2.0, h - vh / 2.0 + 30.0);
    l.fill = Fill::linear(BLACK.alpha(0), BLACK.alpha(235), 90.0);
    light(b, 95, 23);
    let spots = b.by([(3, 3), (0, 4), (0, 0)], [(5, 2), (6, 1), (1, 3)], [(3, 1), (0, 2), (0, 0)]);
    for (i, (at, (p, y))) in spots.into_iter().zip([(Picture::Campus, 0.0), (Picture::Sport, 0.0), (Picture::Gate, 0.7)]).enumerate() {
        vignette(b, p, y, at, 0.1 + 0.25 * i as f64, 1.7 + 0.2 * i as f64);
    }
    let (x, y, k) = b.by((540.0, 1540.0, 1.2), (960.0, 830.0, 1.0), (540.0, 830.0, 0.85));
    words(b, [("Chaque vendredi", 300, 84.0 * k), ("à 00 h 00", 300, 124.0 * k), ("Tout le monde est invité", 500, 42.0 * k)], Align::Center, x, y - 60.0 * k, w * 0.86, 0.7);
    b.cut(Sfx::LongWhoosh, 0.4);
}

pub fn meeting(b: &mut Build, _: u32) {
    stage(b, "Le rendez-vous", 4.4, 1.3, Dir::Right);
    let l = b.backdrop(Picture::Campus, 1.1, 1.02);
    if let Kind::Image(i) = &mut l.kind {
        i.look.contrast = 0.22;
    }
    b.veil(if b.a == Aspect::Wide { Fill::linear(BLACK.alpha(190), BLACK.alpha(40), 0.0) } else { Fill::linear(BLACK.alpha(30), BLACK.alpha(200), 90.0) });
    light(b, 95, 37);
    let spots = b.by([(3, 1), (2, 2), (3, 3)], [(4, 1), (5, 2), (6, 1)], [(3, 0), (2, 1), (3, 1)]);
    for (i, (at, (p, y))) in spots.into_iter().zip([(Picture::Church, 0.0), (Picture::Road, 0.0), (Picture::FaceA, -1.0)]).enumerate() {
        vignette(b, p, y, at, 0.1 + 0.25 * i as f64, 2.2 + 0.2 * i as f64);
    }
    let (x, y, fit, k) = b.by((970.0, 1340.0, 860.0, 1.2), (880.0, 420.0, 740.0, 1.1), (1000.0, 660.0, 860.0, 0.9));
    words(b, [("00 h 00", 300, 130.0 * k), ("Sabbat de repos", 300, 80.0 * k), ("Le lieu, le chant et la prière", 500, 42.0 * k)], Align::Right, x, y, fit, 0.6);
    // Une ligne du temps, tout en bas.
    let (lx, ly, lw) = b.by((540.0, 1760.0, 860.0), (960.0, 960.0, 1640.0), (540.0, 1005.0, 920.0));
    let l = b.shape("Ligne du temps", ShapeKind::Rect, lw, 2.0, WHITE.alpha(130), lx, ly);
    l.enter = Some(Motion::new(Preset::Wipe, 2.4).dir(Dir::Right).delay(0.8));
    let l = b.shape("Repère", ShapeKind::Ellipse, 16.0, 16.0, WHITE, lx - lw / 2.0, ly);
    l.pos.keys = vec![key(0.8, vec2(lx - lw / 2.0, ly), Ease::Smooth), key(3.2, vec2(lx + lw / 2.0, ly), Ease::Linear)];
    l.enter = enter(Preset::Fade, 0.4, 0.7);
    b.cut(Sfx::Drop, 0.5);
}

pub fn call(b: &mut Build, _: u32) {
    b.scene("L'invitation", 3.4, Fill::solid(BLACK), TransitionKind::Fade, Dir::Up);
    let (x, y, size) = (b.w / 2.0, b.h / 2.0, b.by(104.0, 128.0, 100.0));
    let l = b.text("Venez L'adorer", "Cinzel", 700, size, WHITE, x, y);
    tune(l, Align::Center, 60.0, x * 1.72);
    l.enter = Some(Motion::new(Preset::Tracking, 1.6));
    l.exit = Some(Motion::new(Preset::Fade, 0.7));
    let l = b.logo(b.by(230.0, 200.0, 200.0), x, y + b.by(280.0, 250.0, 240.0));
    l.enter = enter(Preset::Fade, 1.0, 0.9);
    l.exit = Some(Motion::new(Preset::Fade, 0.7));
}
