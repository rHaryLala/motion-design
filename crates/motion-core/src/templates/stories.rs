//! Raconter une histoire avec ses photos.

use super::*;

const INK: Color = Color::hex(0x231C17);
const PAPER: Color = Color::hex(0xF4ECDC);
const WHITE: Color = Color::WHITE;
const HAND: &str = "Caveat";
const SERIF: &str = "Playfair Display";
const FONT: &str = "Inter Tight";

/// Position d'un point du cadre d'une photo inclinée de `rot` degrés.
fn turned(x: f32, y: f32, dx: f32, dy: f32, rot: f32) -> (f32, f32) {
    let (s, c) = rot.to_radians().sin_cos();
    (x + dx * c - dy * s, y + dx * s + dy * c)
}

// ---------------------------------------------------------------- album photo

pub fn album(b: &mut Build, _: u32) {
    let table = Fill::radial(Color::hex(0xC79A6B), Color::hex(0x7F5534));
    b.scene("Album photo", 6.5, table, TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.05;
    // Les veines d'une table en bois.
    let l = b.decor(DecorStyle::Stripes, 9, Fill::solid(Color::hex(0x5E3A20).alpha(26)));
    l.name = "Bois".into();
    if let Kind::Decor(d) = &mut l.kind {
        (d.speed, d.angle) = (0.0, 90.0);
    }
    let (x, y, size) = b.by((540.0, 330.0, 190.0), (960.0, 130.0, 170.0), (540.0, 120.0, 150.0));
    let fit = b.by(960.0, 1500.0, 960.0);
    let l = b.text("Nos plus beaux souvenirs", HAND, 700, size, Color::hex(0xFFF4DE), x, y);
    tune(l, Align::Center, 0.0, fit);
    l.shadow = soft(120, 4.0, 12.0);
    l.enter = Some(Motion::new(Preset::Wipe, 1.0).dir(Dir::Right).delay(0.15));
    b.hit(Sfx::Whoosh, 0.35, 0.0);
    let w = b.by(470.0, 430.0, 350.0);
    let h = w * 1.2;
    let spots = b.by(
        [(290.0, 735.0, -6.0), (780.0, 800.0, 5.0), (300.0, 1310.0, 5.0), (785.0, 1375.0, -4.0)],
        [(300.0, 600.0, -7.0), (740.0, 660.0, 5.0), (1175.0, 590.0, -4.0), (1610.0, 655.0, 7.0)],
        [(290.0, 410.0, -6.0), (780.0, 425.0, 5.0), (310.0, 835.0, 5.0), (790.0, 845.0, -4.0)],
    );
    let shots = [(Picture::Fields, "le voyage"), (Picture::Sport, "les copains"), (Picture::Baobabs, "ce soir-là"), (Picture::Campus, "le retour")];
    for (i, ((x, y, rot), (pic, words))) in spots.into_iter().zip(shots).enumerate() {
        let at = 0.7 + 0.75 * i as f32;
        let m = Mount { tape: i % 2 == 0, ..Mount::new(MountStyle::Polaroid) };
        let l = b.print(pic, m, w, h, x, y);
        l.rot = rot.into();
        l.enter = enter(Preset::ZoomOut, 0.45, at);
        l.motion_blur = true;
        l.shadow = soft(130, 14.0, 30.0);
        b.hit(Sfx::Pop, 0.55, 0.0);
        let (tx, ty) = turned(x, y, 0.0, h * 0.395, rot);
        let l = b.text(words, HAND, 700, w * 0.17, INK, tx, ty);
        tune(l, Align::Center, 0.0, w * 0.84);
        l.rot = rot.into();
        l.enter = Some(Motion::new(Preset::Wipe, 0.4).dir(Dir::Right).delay(at + 0.35));
    }
}

// ---------------------------------------------------------------- papier déchiré

/// Petites secousses, dix fois par seconde au plus : l'animation image par image.
fn jerky(l: &mut Layer, rot: f32, seed: u32, end: f64) {
    let n = (end / 0.24) as u32;
    let r = |i: u32, j: u32| crate::scene::rnd(seed, i, j) - 0.5;
    let (at, base) = (l.pos.at(0.0), rot);
    l.rot.keys = (0..=n).map(|i| key(i as f64 * 0.24, base + r(i, 0) * 1.6, Ease::Hold)).collect();
    l.pos.keys = (0..=n).map(|i| key(i as f64 * 0.24, vec2(at.x + r(i, 1) * 5.0, at.y + r(i, 2) * 5.0), Ease::Hold)).collect();
}

/// Bande de papier de couleur avec un texte écrit dessus.
#[allow(clippy::too_many_arguments)]
fn strip(b: &mut Build, s: &str, font: &str, size: f32, back: Color, ink: Color, x: f32, y: f32, w: f32, rot: f32, at: f32, seed: u32) {
    let end = b.s.duration;
    let l = b.shape("Papier", ShapeKind::Paper, w, size * 1.62, back, x, y);
    if let Kind::Shape(p) = &mut l.kind {
        (p.sides, p.inner) = (seed, 0.55);
    }
    l.shadow = soft(90, 8.0, 14.0);
    l.enter = Some(Motion::new(Preset::Whip, 0.4).dir(if seed % 2 == 0 { Dir::Left } else { Dir::Right }).delay(at));
    jerky(l, rot, seed, end);
    b.hit(Sfx::Whip, 0.35, 0.0);
    let l = b.text(s, font, 700, size, ink, x, y);
    tune(l, Align::Center, if font == HAND { 0.0 } else { -10.0 }, w - size);
    l.enter = Some(Motion::new(Preset::Whip, 0.4).dir(if seed % 2 == 0 { Dir::Left } else { Dir::Right }).delay(at));
    jerky(l, rot, seed, end);
}

const RED: Color = Color::hex(0xD8412F);
const TEAL: Color = Color::hex(0x1F6F78);
const MUSTARD: Color = Color::hex(0xF0B53A);

fn sheet(b: &mut Build, name: &str, dur: f64, back: Color) {
    b.scene(name, dur, Fill::solid(back), TransitionKind::Panel, Dir::Left);
    b.p.grain = 0.55;
    b.s.transition.dur = 0.35;
}

fn torn(b: &mut Build, p: Picture, w: f32, h: f32, x: f32, y: f32, rot: f32, at: f32, seed: u32) {
    let end = b.s.duration;
    let m = Mount { border: 0.05, ..Mount::new(MountStyle::Torn) };
    let l = b.print(p, m, w, h, x, y);
    l.shadow = soft(110, 14.0, 26.0);
    l.enter = enter(Preset::ZoomOut, 0.4, at);
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { contrast: 0.12, halftone: 0.16, dot: 6.0, ..PhotoLook::default() };
    }
    jerky(l, rot, seed, end);
    b.hit(Sfx::Punch, 0.5, 0.0);
}

/// Grand rond de papier derrière la photo.
fn moon(b: &mut Build, c: Color, d: f32, x: f32, y: f32) {
    let end = b.s.duration;
    let l = b.shape("Rond de papier", ShapeKind::Ellipse, d, d, c, x, y);
    l.enter = enter(Preset::Pop, 0.45, 0.0);
    jerky(l, 0.0, 40, end);
}

pub fn collage(b: &mut Build, _: u32) {
    sheet(b, "Il était une fois", 3.0, PAPER);
    let (x, y, w, h) = b.by((540.0, 1090.0, 860.0, 880.0), (1330.0, 540.0, 880.0, 860.0), (540.0, 655.0, 760.0, 540.0));
    moon(b, MUSTARD, w * 1.12, x, y);
    torn(b, Picture::Baobabs, w, h, x, y, 2.5, 0.2, 3);
    let (tx, ty, s) = b.by((540.0, 440.0, 128.0), (500.0, 420.0, 128.0), (540.0, 175.0, 108.0));
    strip(b, "Il était", SERIF, s, RED, WHITE, tx - s * 1.15, ty, s * 5.0, -4.0, 0.55, 5);
    strip(b, "une fois…", SERIF, s, INK, PAPER, tx + s * 0.85, ty + s * 1.55, s * 5.9, 2.0, 0.8, 8);
    let (nx, ny) = b.by((560.0, 1625.0), (500.0, 830.0), (600.0, 1000.0));
    let l = b.text("une histoire vraie", HAND, 700, s * 0.72, TEAL, nx, ny);
    tune(l, Align::Center, 0.0, 700.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(1.2));
    l.rot = (-3.0).into();
    b.cut(Sfx::Whoosh, 0.5);
}

pub fn scrap(b: &mut Build, _: u32) {
    sheet(b, "Ce qui s'est passé", 3.2, Color::hex(0xDCE6E1));
    let (x, y, w, h) = b.by((470.0, 700.0, 800.0, 800.0), (560.0, 510.0, 860.0, 800.0), (420.0, 400.0, 680.0, 600.0));
    let (x2, y2, w2) = b.by((740.0, 1290.0, 560.0), (1450.0, 330.0, 520.0), (815.0, 760.0, 430.0));
    moon(b, RED, w2 * 1.2, x2, y2);
    torn(b, Picture::Campus, w, h, x, y, -3.0, 0.15, 4);
    torn(b, Picture::Library, w2, w2, x2, y2, 5.0, 0.6, 9);
    let (tx, ty, s, tw) = b.by((440.0, 1560.0, 88.0, 800.0), (1390.0, 780.0, 92.0, 860.0), (400.0, 950.0, 72.0, 690.0));
    strip(b, "Raconte la suite ici", HAND, s * 1.15, WHITE, INK, tx, ty, tw, -2.0, 1.0, 6);
    b.cut(Sfx::Whoosh, 0.5);
}

pub fn ending(b: &mut Build, _: u32) {
    sheet(b, "La morale", 3.0, TEAL);
    let (x, y, w, h) = b.by((540.0, 1180.0, 820.0, 780.0), (1350.0, 560.0, 820.0, 800.0), (540.0, 720.0, 720.0, 560.0));
    moon(b, MUSTARD, w * 1.05, x, y);
    torn(b, Picture::Graduate, w, h, x, y, -2.5, 0.2, 7);
    if let Some(Layer { kind: Kind::Image(ImageProps { mount: Some(m), .. }), .. }) = b.s.layers.last_mut() {
        (m.zoom, m.y) = (1.25, 0.5);
    }
    let (tx, ty, s) = b.by((540.0, 480.0, 124.0), (500.0, 430.0, 124.0), (540.0, 180.0, 100.0));
    strip(b, "Et depuis,", SERIF, s, PAPER, INK, tx - s * 0.9, ty, s * 5.8, -3.0, 0.5, 11);
    strip(b, "tout a changé.", SERIF, s, RED, WHITE, tx, ty + s * 1.55, s * 7.3, 2.0, 0.8, 12);
}

// ---------------------------------------------------------------- parcours

pub fn journey(b: &mut Build, _: u32) {
    const NIGHT: Color = Color::hex(0x101B2D);
    const CORAL: Color = Color::hex(0xFF7F5C);
    b.scene("Parcours", 7.0, Fill::linear(NIGHT, Color::hex(0x24405F), 90.0), TransitionKind::Fade, Dir::Up);
    let l = b.decor(DecorStyle::Particles, 30, Fill::solid(WHITE.alpha(70)));
    l.enter = enter(Preset::Fade, 1.0, 0.0);
    let (tx, ty, ts) = b.by((90.0, 330.0, 140.0), (130.0, 150.0, 120.0), (70.0, 120.0, 100.0));
    let l = b.text("Mon parcours", SERIF, 700, ts, WHITE, tx, ty);
    tune(l, Align::Left, -10.0, 900.0);
    l.enter = Some(Motion::new(Preset::Blur, 0.7).by(Unit::Word, 0.5));
    let wide = b.a == Aspect::Wide;
    let steps = [
        (Picture::Fields, "20XX", "Le départ"),
        (Picture::Library, "20XX", "Les études"),
        (Picture::Sport, "20XX", "Les rencontres"),
        (Picture::Graduate, "Aujourd'hui", "Et maintenant…"),
    ];
    let (from, end) = (0.5, 4.7);
    // La ligne avance, et chaque étape apparaît quand elle l'atteint.
    let (x0, y0, gap, d) = b.by((250.0, 590.0, 300.0, 230.0), (300.0, 520.0, 440.0, 300.0), (200.0, 305.0, 205.0, 165.0));
    let long = gap * 3.0;
    let (lw, lh, lx, ly) = if wide { (long, 8.0, x0 + long / 2.0, y0) } else { (8.0, long, x0, y0 + long / 2.0) };
    let l = b.shape("Ligne à venir", ShapeKind::Rect, lw, lh, WHITE.alpha(50), lx, ly);
    l.enter = enter(Preset::Fade, 0.5, 0.2);
    let l = b.shape("Ligne", ShapeKind::Rect, lw, lh, CORAL, lx, ly);
    l.enter = Some(Motion::new(Preset::Wipe, end - from).dir(if wide { Dir::Right } else { Dir::Down }).delay(from));
    for (i, (pic, year, words)) in steps.into_iter().enumerate() {
        // Instant où le trait, qui part et s'arrête en douceur, atteint l'étape.
        let part = (i as f32 * gap - d * 0.5) / long;
        let mut p = 0.0;
        while Ease::Smooth.apply(p) < part && p < 1.0 {
            p += 0.005;
        }
        let at = (from + (end - from) * p).max(0.35);
        let (x, y) = if wide { (x0 + gap * i as f32, y0) } else { (x0, y0 + gap * i as f32) };
        let l = b.shape("Contour", ShapeKind::Ellipse, d + 18.0, d + 18.0, CORAL, x, y);
        l.enter = enter(Preset::Pop, 0.5, at);
        b.hit(Sfx::Pop, 0.5, 0.0);
        // Dans un petit rond, on se rapproche du visage.
        let (zoom, up) = if i == 3 { (2.3, -0.14) } else { (1.0, 0.0) };
        let l = b.print(pic, Mount { zoom, y: up, ..Mount::new(MountStyle::Full) }, d, d, x, y);
        round(l, d / 2.0);
        l.enter = enter(Preset::Pop, 0.5, at + 0.05);
        let (ax, y1, y2, align, fit) = if wide {
            (x, y + d * 0.5 + 85.0, y + d * 0.5 + 160.0, Align::Center, gap - 70.0)
        } else {
            (x + d * 0.5 + 60.0, y - d * 0.17, y + d * 0.2, Align::Left, b.w - x - d * 0.5 - 100.0)
        };
        let k = b.by(1.0, 1.0, 0.8);
        let l = b.text(year, FONT, 700, 50.0 * k, CORAL, ax, y1);
        tune(l, align, 40.0, fit);
        l.enter = enter(Preset::Fade, 0.4, at + 0.2);
        let l = b.text(words, SERIF, 700, 78.0 * k, WHITE, ax, y2);
        tune(l, align, -5.0, fit);
        l.enter = Some(Motion::new(Preset::Blur, 0.5).by(Unit::Word, 0.4).delay(at + 0.25));
    }
}

// ---------------------------------------------------------------- chapitres

const SAND: Color = Color::hex(0xE8D5AE);

/// Une photo qui avance lentement, entre deux bandes noires.
fn film(b: &mut Build, name: &str, dur: f64, p: Picture, from: f32, to: f32, dark: u8) {
    let first = b.p.scenes.is_empty();
    b.scene(name, dur, Fill::solid(Color::BLACK), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.6;
    b.p.grain = 0.5;
    let l = b.backdrop(p, from, to);
    if let Kind::Image(i) = &mut l.kind {
        i.look.contrast = 0.12;
    }
    b.veil(Fill::linear(Color::hex(0x0A0D16).alpha(dark / 3), Color::hex(0x0A0D16).alpha(dark), 90.0));
    let (w, h) = (b.w, b.h);
    let bar = b.by(150.0, 110.0, 90.0);
    for (y, dir) in [(bar / 2.0, Dir::Down), (h - bar / 2.0, Dir::Up)] {
        let l = b.shape("Bande noire", ShapeKind::Rect, w * 1.01, bar + 2.0, Color::BLACK, w / 2.0, y);
        l.enter = first.then(|| Motion::new(Preset::Wipe, 0.7).dir(dir));
    }
}

pub fn chapter(b: &mut Build, _: u32) {
    film(b, "Titre du chapitre", 4.2, Picture::Baobabs, 1.02, 1.16, 185);
    let (x, y, k) = (b.w / 2.0, b.h * b.by(0.39, 0.46, 0.42), b.by(1.0, 1.05, 0.88));
    let w = b.w;
    let l = b.text("CHAPITRE 1", FONT, 600, 46.0 * k, SAND, x, y - 160.0 * k);
    tune(l, Align::Center, 420.0, w * 0.8);
    l.enter = enter(Preset::Tracking, 1.4, 0.4);
    b.hit(Sfx::Drop, 0.6, 0.0);
    let l = b.text("Le départ", SERIF, 700, 190.0 * k, WHITE, x, y);
    l.shadow = soft(150, 4.0, 30.0);
    tune(l, Align::Center, -10.0, w * 0.86);
    l.enter = Some(Motion::new(Preset::Blur, 1.3).by(Unit::Letter, 0.7).delay(0.8));
    let l = b.shape("Trait", ShapeKind::Rect, 150.0 * k, 4.0, SAND, x, y + 140.0 * k);
    l.enter = Some(Motion::new(Preset::Wipe, 0.7).dir(Dir::Right).delay(1.8));
    let l = b.text("Lieu, date", FONT, 500, 52.0 * k, WHITE.alpha(225), x, y + 210.0 * k);
    tune(l, Align::Center, 20.0, w * 0.8);
    l.shadow = soft(230, 0.0, 18.0);
    l.enter = enter(Preset::Fade, 0.8, 2.0);
}

pub fn scene_one(b: &mut Build, _: u32) {
    film(b, "Le récit", 4.6, Picture::Fields, 1.18, 1.03, 215);
    let (x, y, size, fit) = b.by((90.0, 1340.0, 88.0, 900.0), (150.0, 780.0, 80.0, 1300.0), (75.0, 780.0, 76.0, 930.0));
    let text = b.by("Raconte ici\nce qui s'est passé,\nen une ou deux phrases.", "Raconte ici ce qui s'est passé,\nen une ou deux phrases.", "Raconte ici\nce qui s'est passé,\nen une ou deux phrases.");
    let l = b.shape("Trait", ShapeKind::Rect, 7.0, size * b.by(3.7, 2.4, 3.7), SAND, x, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Down).delay(0.5));
    let l = b.text(text, SERIF, 700, size, WHITE, x + 45.0, y);
    tune(l, Align::Left, -5.0, fit - 45.0);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.22;
    }
    l.shadow = soft(160, 4.0, 20.0);
    l.enter = Some(Motion::new(Preset::Blur, 2.0).by(Unit::Word, 0.8).delay(0.7));
}

pub fn next(b: &mut Build, _: u32) {
    film(b, "À suivre", 3.2, Picture::Road, 1.02, 1.12, 225);
    let (x, y, w) = (b.w / 2.0, b.h * b.by(0.46, 0.5, 0.5), b.w);
    let size = b.by(190.0, 200.0, 170.0);
    let l = b.text("À suivre…", SERIF, 700, size, WHITE, x, y);
    tune(l, Align::Center, -10.0, w * 0.86);
    l.enter = Some(Motion::new(Preset::Blur, 1.2).by(Unit::Letter, 0.7).delay(0.4));
    b.hit(Sfx::Drop, 0.5, 0.0);
    let l = b.text("CHAPITRE 2, BIENTÔT", FONT, 600, 44.0, SAND, x, y + size * 0.95);
    tune(l, Align::Center, 300.0, w * 0.8);
    l.enter = enter(Preset::Tracking, 1.1, 1.2);
}
