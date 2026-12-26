//! Université Adventiste Zurcher. Les filières, dates, lieux et noms sont des textes à remplir.

use super::*;

/// Couleurs mesurées sur le logo.
const NAVY: Color = Color::hex(0x232E65);
const GOLD: Color = Color::hex(0x88734A);
/// L'or du logo, éclairci : il se lit en petit sur le bleu.
const SUN: Color = Color::hex(0xE2C98F);
const NIGHT: Color = Color::hex(0x121839);
const PAPER: Color = Color::hex(0xF7F3E9);
const WHITE: Color = Color::WHITE;

const TITLE: &str = "Montserrat";
const ROMAN: &str = "Cinzel";
const BODY: &str = "Inter Tight";

fn blue() -> Fill {
    Fill::radial(Color::hex(0x35448F), NIGHT)
}

fn golden(l: &mut Layer) {
    l.fill = Fill::linear(Color::hex(0xF3E3BB), Color::hex(0xB89A5E), 90.0);
}

/// Bouton doré, avec son texte.
fn button(b: &mut Build, s: &str, w: f32, h: f32, x: f32, y: f32, at: f32) {
    let l = b.shape("Bouton", ShapeKind::Rect, w, h, SUN, x, y);
    round(l, h / 2.0);
    l.enter = enter(Preset::Pop, 0.5, at);
    l.shine = Some(Shine { delay: at + 0.7, sweep: 0.7, every: 2.0, ..Default::default() });
    let l = b.text(s, TITLE, 700, h * 0.42, NIGHT, x, y);
    tune(l, Align::Center, -5.0, w - h * 0.9);
    l.enter = enter(Preset::Fade, 0.3, at + 0.2);
}

/// Photo posée en haut (ou à droite en 16:9), qui se fond dans la couleur du reste sur une part `soft`.
fn banner(b: &mut Build, p: Picture, m: Mount, (w, h, x, y): (f32, f32, f32, f32), back: Color, soft: f32) {
    let wide = b.a == Aspect::Wide;
    let l = b.print(p, m, w, h, x, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.7).dir(if wide { Dir::Left } else { Dir::Down }));
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    // Deux pixels de plus, pour ne pas laisser voir le bord de la photo.
    let (fw, fh) = if wide { (w * soft + 2.0, h) } else { (w, h * soft + 2.0) };
    let l = b.shape("Fondu de la photo", ShapeKind::Rect, fw, fh, back, 0.0, 0.0);
    l.fill = if wide { Fill::linear(back, back.alpha(0), 0.0) } else { Fill::linear(back.alpha(0), back, 90.0) };
    l.pos = if wide { vec2(x - w / 2.0 + fw / 2.0 - 2.0, y) } else { vec2(x, y + h / 2.0 - fh / 2.0 + 2.0) }.into();
}

// ---------------------------------------------------------------- logo animé

pub fn logo(b: &mut Build, _: u32) {
    b.scene("Logo", 4.5, blue(), TransitionKind::Fade, Dir::Up);
    b.s.drift = 0.03;
    let (x, y, size) = b.by((540.0, 740.0, 660.0), (560.0, 540.0, 660.0), (540.0, 390.0, 500.0));
    let l = b.decor(DecorStyle::Rays, 16, Fill::radial(SUN.alpha(60), SUN.alpha(0)));
    l.pos = vec2(x, y).into();
    l.enter = enter(Preset::Fade, 1.2, 0.3);
    let l = b.decor(DecorStyle::Particles, 34, Fill::linear(SUN.alpha(170), WHITE.alpha(110), 0.0));
    l.enter = enter(Preset::Fade, 1.0, 0.4);
    // Un cercle d'or qui se referme autour du logo.
    for (k, r) in [1.13, 1.22].into_iter().enumerate() {
        let d = size * r;
        let l = b.shape("Cercle", ShapeKind::Ring, d, d, SUN.alpha(if k == 0 { 200 } else { 90 }), x, y);
        if let Kind::Shape(s) = &mut l.kind {
            s.inner = 1.0 - 7.0 / d;
            let t = 0.35 + 0.15 * k as f64;
            s.sweep.keys = vec![key(t, 0.0, Ease::Smooth), key(t + 1.1, 1.0, Ease::Linear)];
        }
        l.rot = if k == 0 { -90.0 } else { 90.0 }.into();
    }
    let l = b.logo(size, x, y);
    l.enter = enter(Preset::Spin, 1.1, 0.0);
    l.shadow = soft(120, 20.0, 50.0);
    l.shine = Some(Shine { delay: 1.6, sweep: 0.9, every: 6.0, ..Default::default() });
    b.hit(Sfx::Whoosh, 0.6, 0.0);
    let left = b.a == Aspect::Wide;
    let (align, tx) = if left { (Align::Left, 985.0) } else { (Align::Center, 540.0) };
    let (fit, ys) = b.by((920.0, [1250.0, 1385.0, 1490.0, 1560.0]), (800.0, [420.0, 560.0, 670.0, 740.0]), (900.0, [738.0, 838.0, 915.0, 968.0]));
    let k = b.by(1.0, 0.95, 0.74);
    let l = b.text("Université Adventiste", ROMAN, 700, 78.0 * k, WHITE, tx, ys[0]);
    tune(l, align, 20.0, fit);
    l.enter = Some(Motion::new(Preset::Blur, 0.9).by(Unit::Letter, 0.7).delay(0.8));
    let l = b.text("Zurcher", ROMAN, 700, 176.0 * k, SUN, tx, ys[1]);
    tune(l, align, 30.0, fit);
    golden(l);
    l.enter = Some(Motion::new(Preset::Reveal, 0.8).by(Unit::Letter, 0.5).delay(1.1));
    l.shine = Some(Shine { delay: 2.3, sweep: 0.8, every: 6.0, ..Default::default() });
    b.hit(Sfx::Ding, 0.35, 0.1);
    let lw = 220.0 * k;
    let l = b.shape("Trait", ShapeKind::Rect, lw, 5.0, GOLD, if left { tx + lw / 2.0 } else { tx }, ys[2]);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(1.7));
    let l = b.text("Spiritus  •  Mens  •  Manus  •  Service", BODY, 500, 42.0 * k, WHITE.alpha(220), tx, ys[3]);
    tune(l, align, 40.0, fit);
    l.enter = enter(Preset::Tracking, 0.9, 1.9);
}

// ---------------------------------------------------------------- inscriptions

pub fn open(b: &mut Build, _: u32) {
    b.scene("Annonce", 3.0, Fill::solid(NAVY), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.45;
    let wide = b.a == Aspect::Wide;
    let place = b.by((1080.0, 1040.0, 540.0, 520.0), (1060.0, 1080.0, 1390.0, 540.0), (1080.0, 600.0, 540.0, 300.0));
    banner(b, Picture::Gate, Mount { y: 1.0, ..Mount::new(MountStyle::Full) }, place, NAVY, 0.16);
    let (x, fit, size) = b.by((540.0, 930.0, 150.0), (120.0, 900.0, 150.0), (540.0, 940.0, 142.0));
    let align = if wide { Align::Left } else { Align::Center };
    let [y0, y1, y2] = b.by([1130.0, 1275.0, 1450.0], [440.0, 590.0, 765.0], [610.0, 738.0, 900.0]);
    let (lw, lh) = (470.0, 70.0);
    let l = b.shape("Étiquette", ShapeKind::Rect, lw, lh, SUN, if wide { x + lw / 2.0 } else { x }, y0);
    l.fill = Fill::none();
    l.stroke = Some(Stroke { color: SUN, width: 3.0 });
    round(l, lh / 2.0);
    l.enter = enter(Preset::Draw, 0.6, 0.15);
    let l = b.text("Année 20XX – 20XX", TITLE, 700, 36.0, SUN, if wide { x + lw / 2.0 } else { x }, y0);
    tune(l, Align::Center, 60.0, lw - 60.0);
    l.enter = enter(Preset::Fade, 0.4, 0.35);
    let l = b.text("INSCRIPTIONS", TITLE, 900, size, WHITE, x, y1);
    tune(l, align, -15.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Letter, 0.5).delay(0.25));
    let (bw, bh) = (size * 4.9, size * 1.16);
    let bx = if wide { x + bw / 2.0 } else { x };
    let l = b.shape("Bande dorée", ShapeKind::Rect, bw, bh, SUN, bx, y2);
    if let Kind::Shape(s) = &mut l.kind {
        s.slant = 40.0;
    }
    golden(l);
    l.enter = Some(Motion::new(Preset::Wipe, 0.45).dir(Dir::Right).delay(0.65));
    l.shine = Some(Shine { delay: 1.4, sweep: 0.7, every: 5.0, ..Default::default() });
    let l = b.text("OUVERTES", TITLE, 900, size * 0.86, NIGHT, bx, y2);
    tune(l, Align::Center, 10.0, bw - 110.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.45).by(Unit::Letter, 0.4).delay(0.85));
    b.hit(Sfx::Impact, 0.6, 0.0);
    let (lx, ly, ls) = b.by((540.0, 400.0, 250.0), (1700.0, 190.0, 220.0), (540.0, 190.0, 230.0));
    let l = b.logo(ls, lx, ly);
    l.enter = enter(Preset::Pop, 0.6, 0.4);
    l.shadow = soft(130, 10.0, 28.0);
    b.cut(Sfx::Whip, 0.5);
}

pub fn fields(b: &mut Build, _: u32) {
    b.scene("Filières", 3.8, Fill::solid(PAPER), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.45;
    let wide = b.a == Aspect::Wide;
    let (tx, ty, ts, tw) = b.by((90.0, 440.0, 150.0, 900.0), (120.0, 430.0, 132.0, 640.0), (70.0, 165.0, 104.0, 940.0));
    let l = b.text(if b.a == Aspect::Square { "Choisis ta filière" } else { "Choisis\nta filière" }, TITLE, 900, ts, NAVY, tx, ty);
    tune(l, Align::Left, -35.0, tw);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.02;
    }
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Word, 0.5).delay(0.1));
    let ly = ty + b.by(200.0, 190.0, 95.0);
    let l = b.shape("Trait", ShapeKind::Rect, 170.0, 12.0, GOLD, tx + 85.0, ly);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.5));
    let (cw, ch) = b.by((900.0, 172.0), (980.0, 190.0), (455.0, 330.0));
    for i in 0..4u32 {
        let (cx, cy) = match b.a {
            Aspect::Tall => (540.0, 810.0 + 202.0 * i as f32),
            Aspect::Wide => (1310.0, 208.0 + 221.0 * i as f32),
            Aspect::Square => (297.5 + 485.0 * (i % 2) as f32, 490.0 + 360.0 * (i / 2) as f32),
        };
        let at = 0.45 + 0.16 * i as f32;
        let dir = if b.a == Aspect::Square { Dir::Up } else { Dir::Left };
        let go = Some(Motion::new(Preset::Whip, 0.7).dir(dir).delay(at));
        let l = b.shape("Carte", ShapeKind::Rect, cw, ch, NAVY, cx, cy);
        round(l, 34.0);
        l.fill = Fill::linear(Color::hex(0x2E3C80), NAVY, 0.0);
        l.shadow = Some(Shadow { color: NIGHT.alpha(70), offset: vec2(0.0, 14.0), blur: 30.0 });
        l.enter = go;
        b.hit(Sfx::Whip, 0.3, 0.0);
        let r = b.by(104.0, 112.0, 100.0);
        let (nx, ny) = if b.a == Aspect::Square { (cx, cy - 62.0) } else { (cx - cw / 2.0 + ch / 2.0, cy) };
        let l = b.shape("Pastille", ShapeKind::Ellipse, r, r, SUN, nx, ny);
        l.enter = go;
        let l = b.text(&format!("{}", i + 1), TITLE, 900, r * 0.5, NAVY, nx, ny);
        l.enter = go;
        let label = format!("Filière {}", i + 1);
        let square = b.a == Aspect::Square;
        let (x, y) = if square { (cx, cy + 72.0) } else { (cx - cw / 2.0 + ch + 14.0, cy) };
        let l = b.text(&label, TITLE, 700, if wide { 66.0 } else { 62.0 }, WHITE, x, y);
        tune(l, if square { Align::Center } else { Align::Left }, -15.0, if square { cw - 60.0 } else { cw - ch - 70.0 });
        l.enter = go;
    }
    b.cut(Sfx::Whip, 0.5);
}

pub fn contact(b: &mut Build, _: u32) {
    b.scene("Contact", 3.6, blue(), TransitionKind::Fade, Dir::Up);
    let l = b.decor(DecorStyle::Particles, 26, Fill::linear(SUN.alpha(150), WHITE.alpha(90), 0.0));
    l.enter = enter(Preset::Fade, 0.8, 0.2);
    let (lx, ly, ls) = b.by((540.0, 560.0, 470.0), (480.0, 540.0, 620.0), (540.0, 265.0, 370.0));
    let l = b.logo(ls, lx, ly);
    l.enter = enter(Preset::Pop, 0.7, 0.1);
    l.shadow = soft(130, 16.0, 40.0);
    b.hit(Sfx::Pop, 0.5, 0.0);
    let (x, fit, k) = b.by((540.0, 920.0, 1.0), (1330.0, 860.0, 0.95), (540.0, 920.0, 0.8));
    let ys = b.by([960.0, 1095.0, 1260.0, 1405.0], [330.0, 460.0, 625.0, 770.0], [545.0, 652.0, 800.0, 930.0]);
    let l = b.text("Inscris-toi", TITLE, 900, 150.0 * k, WHITE, x, ys[0]);
    tune(l, Align::Center, -30.0, fit);
    l.enter = Some(Motion::new(Preset::Blur, 0.6).by(Unit::Letter, 0.5).delay(0.4));
    let l = b.text("avant le 00 mois 20XX", BODY, 500, 62.0 * k, SUN, x, ys[1]);
    tune(l, Align::Center, 0.0, fit);
    l.enter = enter(Preset::Blur, 0.5, 0.8);
    button(b, "zurcher.edu.mg", 640.0 * k, 126.0 * k, x, ys[2], 1.1);
    let l = b.text("Sambaina, Antsirabe – Madagascar", BODY, 500, 44.0 * k, WHITE.alpha(220), x, ys[3]);
    tune(l, Align::Center, 0.0, fit);
    l.enter = enter(Preset::Fade, 0.6, 1.6);
}

// ---------------------------------------------------------------- événement

pub fn event(b: &mut Build, _: u32) {
    b.scene("Événement", 5.0, Fill::solid(NAVY), TransitionKind::Whip, Dir::Up);
    let place = b.by((1080.0, 1010.0, 540.0, 505.0), (1000.0, 1080.0, 1420.0, 540.0), (1080.0, 560.0, 540.0, 280.0));
    let x = b.by(-0.8, 0.0, 0.0);
    banner(b, Picture::Sport, Mount { x, ..Mount::new(MountStyle::Full) }, place, NAVY, 0.45);
    let (dx, dy, ds) = b.by((235.0, 920.0, 330.0), (285.0, 260.0, 300.0), (180.0, 520.0, 230.0));
    let l = b.shape("Date", ShapeKind::Rect, ds, ds, SUN, dx, dy);
    round(l, ds * 0.1);
    golden(l);
    l.shadow = soft(110, 18.0, 40.0);
    l.enter = Some(Motion::new(Preset::Flip, 0.7).delay(0.5));
    b.hit(Sfx::Punch, 0.6, 0.0);
    let l = b.text("00", TITLE, 900, ds * 0.54, NIGHT, dx, dy - ds * 0.12);
    tune(l, Align::Center, -20.0, ds * 0.86);
    l.enter = enter(Preset::Fade, 0.25, 0.75);
    let l = b.text("MOIS", TITLE, 700, ds * 0.2, NIGHT, dx, dy + ds * 0.28);
    tune(l, Align::Center, 60.0, ds * 0.8);
    l.enter = enter(Preset::Fade, 0.25, 0.85);
    let (x, fit) = b.by((70.0, 940.0), (135.0, 780.0), (65.0, 950.0));
    let (ty, ts) = b.by((1250.0, 136.0), (590.0, 124.0), (765.0, 104.0));
    let l = b.text(if b.a == Aspect::Square { "Nom de l'événement" } else { "Nom de\nl'événement" }, TITLE, 900, ts, WHITE, x, ty);
    tune(l, Align::Left, -30.0, fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.04;
    }
    l.enter = Some(Motion::new(Preset::Reveal, 0.7).by(Unit::Word, 0.5).delay(0.85));
    let [r0, r1] = b.by([1455.0, 1560.0], [800.0, 895.0], [875.0, 965.0]);
    for (i, (y, s)) in [(r0, "à 00 h 00"), (r1, "Lieu de l'événement")].into_iter().enumerate() {
        let at = 1.3 + 0.2 * i as f32;
        let l = b.shape("Pastille", ShapeKind::Ellipse, 62.0, 62.0, SUN, x + 31.0, y);
        l.enter = enter(Preset::Pop, 0.4, at);
        // Une horloge, un repère de carte.
        if i == 0 {
            for (w, h, dx, dy) in [(5.0, 20.0, 0.0, -8.0), (16.0, 5.0, 6.0, 0.0)] {
                let l = b.shape("Aiguille", ShapeKind::Rect, w, h, NAVY, x + 31.0 + dx, y + dy);
                l.enter = enter(Preset::Fade, 0.3, at + 0.15);
            }
        } else {
            let l = b.shape("Repère", ShapeKind::Ellipse, 22.0, 22.0, NAVY, x + 31.0, y);
            l.enter = enter(Preset::Fade, 0.3, at + 0.15);
        }
        let l = b.text(s, BODY, 600, 58.0, WHITE, x + 90.0, y);
        tune(l, Align::Left, -10.0, fit - 110.0);
        l.enter = enter(Preset::Blur, 0.5, at + 0.1);
    }
    let (lx, ly, ls) = b.by((925.0, 330.0, 200.0), (1790.0, 130.0, 190.0), (965.0, 115.0, 160.0));
    let l = b.logo(ls, lx, ly);
    l.enter = enter(Preset::Pop, 0.6, 1.0);
    l.shadow = soft(130, 8.0, 24.0);
}

// ---------------------------------------------------------------- portrait

pub fn portrait(b: &mut Build, _: u32) {
    b.scene("Portrait", 5.0, Fill::solid(PAPER), TransitionKind::Whip, Dir::Left);
    b.s.drift = 0.02;
    let (dx, dy, dr) = b.by((540.0, 1410.0, 460.0), (1400.0, 600.0, 440.0), (775.0, 710.0, 320.0));
    let l = b.shape("Disque", ShapeKind::Ellipse, dr * 2.0, dr * 2.0, NAVY, dx, dy);
    l.fill = Fill::linear(Color::hex(0x3B4B9A), NAVY, 90.0);
    l.enter = enter(Preset::Pop, 0.6, 0.0);
    b.hit(Sfx::Pop, 0.5, 0.0);
    let d = dr * 2.16;
    let l = b.shape("Cercle", ShapeKind::Ring, d, d, GOLD, dx, dy);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 1.0 - 14.0 / d;
        s.sweep.keys = vec![key(0.3, 0.0, Ease::Smooth), key(1.4, 0.8, Ease::Linear)];
    }
    l.rot = 160.0.into();
    let size = dr * 2.3;
    let l = b.print(Picture::Portrait, Mount::new(MountStyle::Full), size, size, dx, b.h - size / 2.0 + 4.0);
    l.enter = Some(Motion::new(Preset::Whip, 0.8).amount(0.5).delay(0.2));
    l.shadow = soft(70, 0.0, 40.0);
    b.hit(Sfx::Whoosh, 0.45, 0.0);
    let (qx, qy, qs, fit) = b.by((90.0, 500.0, 120.0, 900.0), (130.0, 450.0, 116.0, 760.0), (65.0, 285.0, 84.0, 950.0));
    let l = b.text("“", "Playfair Display", 700, qs * 3.0, GOLD, qx + qs * 0.62, qy - qs * 1.8);
    l.enter = enter(Preset::Pop, 0.5, 0.4);
    let l = b.text("Écris ici\nsa phrase\nla plus forte.", "Playfair Display", 700, qs, NAVY, qx, qy);
    tune(l, Align::Left, -10.0, fit);
    l.enter = Some(Motion::new(Preset::Blur, 1.1).by(Unit::Word, 0.7).delay(0.5));
    let (nx, ny, nw) = b.by((90.0, 775.0, 700.0), (130.0, 790.0, 640.0), (65.0, 860.0, 600.0));
    let l = b.shape("Fond du nom", ShapeKind::Rect, nw, 124.0, SUN, nx + nw / 2.0, ny);
    golden(l);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(1.2));
    let l = b.text("Prénom Nom", TITLE, 900, 78.0, NIGHT, nx + 34.0, ny);
    tune(l, Align::Left, -20.0, nw - 68.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.5).by(Unit::Letter, 0.5).delay(1.4));
    let rw = nw * 0.72;
    let l = b.shape("Fond de la filière", ShapeKind::Rect, rw, 76.0, NIGHT, nx + rw / 2.0, ny + 100.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.45).dir(Dir::Right).delay(1.4));
    let l = b.text("Filière, année", BODY, 600, 44.0, WHITE, nx + 34.0, ny + 100.0);
    tune(l, Align::Left, 0.0, rw - 68.0);
    l.enter = enter(Preset::Fade, 0.4, 1.7);
    let (lx, ly, ls) = b.by((920.0, 340.0, 200.0), (1780.0, 140.0, 180.0), (965.0, 115.0, 160.0));
    b.logo(ls, lx, ly).enter = enter(Preset::Pop, 0.6, 1.0);
}

// ---------------------------------------------------------------- pensée

pub fn thought(b: &mut Build, _: u32) {
    b.scene("Pensée", 7.0, Fill::solid(NIGHT), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.8;
    b.backdrop(Picture::Church, 1.02, 1.12);
    b.veil(Fill::linear(NIGHT.alpha(95), NIGHT.alpha(240), 90.0));
    let l = b.decor(DecorStyle::Particles, 22, Fill::linear(SUN.alpha(150), WHITE.alpha(80), 0.0));
    l.enter = enter(Preset::Fade, 1.4, 0.3);
    let (w, h, m) = (b.w, b.h, 54.0);
    let l = b.shape("Cadre", ShapeKind::Rect, w - 2.0 * m, h - 2.0 * m, SUN, w / 2.0, h / 2.0);
    l.fill = Fill::none();
    l.stroke = Some(Stroke { color: SUN.alpha(200), width: 4.0 });
    l.enter = enter(Preset::Draw, 2.0, 0.1);
    let x = w / 2.0;
    let ys = b.by([470.0, 860.0, 1200.0, 1500.0], [215.0, 500.0, 745.0, 900.0], [170.0, 435.0, 735.0, 895.0]);
    let (size, verse) = b.by(
        (108.0, "L'Éternel\nest mon berger :\nje ne manquerai\nde rien."),
        (104.0, "L'Éternel est mon berger :\nje ne manquerai de rien."),
        (84.0, "L'Éternel\nest mon berger :\nje ne manquerai\nde rien."),
    );
    let l = b.text("Pensée de la semaine", ROMAN, 700, 46.0, SUN, x, ys[0]);
    tune(l, Align::Center, 120.0, w * 0.74);
    l.enter = enter(Preset::Tracking, 1.2, 0.5);
    let l = b.text(verse, "Playfair Display", 700, size, WHITE, x, ys[1]);
    tune(l, Align::Center, -5.0, w * 0.8);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.2;
    }
    l.enter = Some(Motion::new(Preset::Blur, 2.2).by(Unit::Word, 0.8).delay(1.0));
    let l = b.shape("Trait", ShapeKind::Rect, 130.0, 4.0, SUN, x, ys[2] - 62.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(2.9));
    let l = b.text("Psaume 23, 1", BODY, 500, 52.0, SUN, x, ys[2]);
    tune(l, Align::Center, 20.0, w * 0.7);
    l.enter = enter(Preset::Fade, 0.9, 3.0);
    b.hit(Sfx::Ding, 0.2, 0.0);
    let l = b.logo(b.by(210.0, 160.0, 160.0), x, ys[3]);
    l.enter = enter(Preset::Fade, 1.0, 3.4);
}

// ---------------------------------------------------------------- félicitations

fn confetti(b: &mut Build, n: u32, a: Color, c: Color) {
    let l = b.decor(DecorStyle::Confetti, n, Fill::linear(a, c, 0.0));
    l.name = "Confettis".into();
    l.enter = enter(Preset::Fade, 0.4, 0.3);
}

pub fn congrats(b: &mut Build, _: u32) {
    b.scene("Félicitations", 4.0, blue(), TransitionKind::Zoom, Dir::Up);
    b.s.drift = 0.03;
    let (px, py, d) = b.by((540.0, 640.0, 740.0), (1390.0, 540.0, 800.0), (540.0, 370.0, 540.0));
    let l = b.decor(DecorStyle::Rays, 18, Fill::radial(SUN.alpha(80), SUN.alpha(0)));
    l.pos = vec2(px, py).into();
    let l = b.print(Picture::Graduate, Mount { y: 0.6, zoom: 1.3, ..Mount::new(MountStyle::Full) }, d, d, px, py);
    round(l, d / 2.0);
    l.enter = enter(Preset::Pop, 0.7, 0.05);
    let o = d * 1.09;
    let l = b.shape("Cercle", ShapeKind::Ring, o, o, SUN, px, py);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 1.0 - 16.0 / o;
        s.sweep.keys = vec![key(0.3, 0.0, Ease::Smooth), key(1.3, 1.0, Ease::Linear)];
    }
    golden(l);
    confetti(b, 90, SUN, WHITE);
    let (x, fit, k) = b.by((540.0, 960.0, 1.0), (520.0, 860.0, 0.92), (540.0, 960.0, 0.8));
    let ys = b.by([1180.0, 1330.0, 1480.0], [400.0, 555.0, 710.0], [742.0, 862.0, 980.0]);
    let l = b.text("Félicitations", ROMAN, 700, 138.0 * k, SUN, x, ys[0]);
    tune(l, Align::Center, 0.0, fit);
    golden(l);
    l.shadow = soft(120, 8.0, 20.0);
    l.enter = Some(Motion::new(Preset::Blur, 0.9).by(Unit::Letter, 0.6).delay(0.4));
    l.shine = Some(Shine { delay: 1.7, sweep: 0.8, every: 5.0, ..Default::default() });
    b.hit(Sfx::Impact, 0.45, 0.0);
    let l = b.text("à nos diplômés !", "Caveat", 700, 170.0 * k, WHITE, x, ys[1]);
    tune(l, Align::Center, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Wipe, 0.8).dir(Dir::Right).delay(1.0));
    let l = b.text("Promotion 20XX", TITLE, 700, 52.0 * k, WHITE.alpha(230), x, ys[2]);
    tune(l, Align::Center, 120.0, fit);
    l.enter = enter(Preset::Fade, 0.6, 1.7);
    b.cut(Sfx::Whoosh, 0.5);
}

/// À copier autant de fois qu'il y a de diplômés.
pub fn graduate(b: &mut Build, _: u32) {
    b.scene("Un diplômé", 2.8, Fill::solid(PAPER), TransitionKind::Whip, Dir::Left);
    let (px, py, pw) = b.by((540.0, 740.0, 720.0), (560.0, 530.0, 680.0), (540.0, 370.0, 480.0));
    let m = Mount { y: -0.7, tape: true, ..Mount::new(MountStyle::Polaroid) };
    let back = b.shape("Fond de la photo", ShapeKind::Ellipse, pw * 1.5, pw * 1.5, SUN.alpha(120), px, py);
    back.enter = enter(Preset::Pop, 0.6, 0.0);
    confetti(b, 60, GOLD, NAVY);
    let l = b.print(Picture::FaceA, m, pw, pw * 1.2, px, py);
    l.rot = (-3.0).into();
    l.shadow = soft(90, 20.0, 40.0);
    l.enter = Some(Motion::new(Preset::Bounce, 0.7).amount(1.0).delay(0.1));
    b.hit(Sfx::Pop, 0.5, 0.0);
    let (x, fit, k) = b.by((540.0, 940.0, 1.0), (1370.0, 860.0, 1.0), (540.0, 940.0, 0.72));
    let ys = b.by([1290.0, 1430.0, 1560.0], [400.0, 545.0, 680.0], [748.0, 853.0, 950.0]);
    let l = b.text("Bravo !", "Caveat", 700, 170.0 * k, GOLD, x, ys[0]);
    l.rot = (-4.0).into();
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(0.4));
    let l = b.text("Prénom Nom", TITLE, 900, 124.0 * k, NAVY, x, ys[1]);
    tune(l, Align::Center, -30.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.5).by(Unit::Word, 0.5).delay(0.6));
    let l = b.text("Filière", BODY, 600, 62.0 * k, NAVY.alpha(210), x, ys[2]);
    tune(l, Align::Center, 0.0, fit);
    l.enter = enter(Preset::Fade, 0.5, 0.9);
}
