//! La vie d'une université en images : programme, conférence, témoignage, chiffres de l'année, soirée, écran de fin.
//! Noms, dates et chiffres sont des exemples à remplacer : rien n'est affirmé sur l'université.

use super::school::{BIG, BLACK, BOLD, DEEP, PAPER, boxed, duo, glide, hatch, hollow, letters, mono, slide};
use super::*;
use crate::camera::{Make, Move, Pose};

const SERIF: &str = "Playfair Display";
const GOLD: Color = Color::hex(0xE4BE66);
const SOFT: Color = Color::hex(0xDCE4FF);
const NIGHT: Color = Color::hex(0x05070F);

/// Photo de fond en deux tons de bleu nuit, puis une ombre : on lit tout ce qui est posé dessus.
fn night_photo(b: &mut Build, p: Picture, light: Color, veil: Fill) -> u64 {
    let (w, h) = (b.w, b.h);
    let l = b.print(p, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
    l.name = "Photo de fond".into();
    duo(l, NIGHT, light, 0.2);
    let id = l.id;
    b.veil(veil);
    b.plane(1.8);
    id
}

/// La signature : le logo, le nom et l'adresse du site.
pub fn sign(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Signature", 3.2, Fill::linear(BLUE, BLUE.shade(0.62), 60.0), TransitionKind::Fade, Dir::Up);
    let (x, y, hw, hh) = b.by((820.0, 380.0, 620.0, 620.0), (1600.0, 300.0, 700.0, 560.0), (860.0, 230.0, 480.0, 440.0));
    hatch(b, BLACK.alpha(80), x, y, hw, hh, 96, 12, 0.1);
    b.plane(0.9);
    let (ly, size, ty, ts, k) = b.by((730.0, 400.0, 1070.0, 132.0, 1.0), (370.0, 330.0, 660.0, 138.0, 0.95), (370.0, 300.0, 635.0, 124.0, 0.86));
    let l = b.logo(size, w / 2.0, ly);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.8).delay(0.1));
    l.shadow = soft(80, 16.0, 40.0);
    b.hit(Sfx::Impact, 0.45, 0.0);
    b.plane(-0.06);
    let l = b.text("ZURCHER", "Inter Tight", 900, ts, Color::WHITE, w / 2.0, ty);
    tune(l, Align::Center, -30.0, w * 0.86);
    l.enter = letters(Preset::Reveal, 0.7, 0.4);
    let l = b.text("UNIVERSITÉ ADVENTISTE", BOLD, 700, 36.0 * k, SOFT, w / 2.0, ty + ts * 0.82);
    tune(l, Align::Center, 220.0, w * 0.86);
    l.enter = letters(Preset::Fade, 0.8, 0.7);
    b.plane(0.12);
    let (bw, bh) = (520.0 * k, 92.0 * k);
    boxed(b, "zurcher.edu.mg", BOLD, 700, 42.0 * k, (BLUE, Color::WHITE), w / 2.0 - bw / 2.0, ty + ts * 0.82 + h.min(1100.0) * 0.12, bw, bh, 1.0);
    b.hit(Sfx::Whip, 0.3, 0.0);
    b.plane(-0.1);
    b.film(Make { force: b.by(0.1, 0.16, 0.12), ..Make::new(Move::Forward) }, 0.0, &[]);
}

// ---------------------------------------------------------------- programme

/// Le déroulé d'une journée : les heures s'allument une à une le long d'un fil.
pub fn program(b: &mut Build, _: u32) {
    let w = b.w;
    b.scene("Le programme", 6.2, Fill::solid(BLACK), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.4;
    let (x, y, hw, hh) = b.by((860.0, 360.0, 560.0, 640.0), (330.0, 800.0, 640.0, 480.0), (900.0, 200.0, 420.0, 420.0));
    hatch(b, Color::hex(0x55555C), x, y, hw, hh, 92, 6, 0.0);
    b.plane(1.0);
    let (x, y, size, fit) = b.by((62.0, 340.0, 270.0, 950.0), (110.0, 330.0, 236.0, 740.0), (58.0, 170.0, 210.0, 960.0));
    let l = b.text("PROGRAMME", BIG, 400, size, PAPER, x, y);
    tune(l, Align::Left, 0.0, fit);
    l.enter = letters(Preset::Reveal, 0.7, 0.1);
    b.hit(Sfx::Impact, 0.5, 0.0);
    b.plane(0.25);
    let (y, k) = b.by((530.0, 1.0), (515.0, 1.0), (310.0, 0.72));
    boxed(b, "SAMEDI 00 MOIS", BOLD, 900, 50.0 * k, (PAPER, BLUE), x + 4.0, y, 560.0 * k, 104.0 * k, 0.5);
    b.plane(0.0);
    let (x, top, step, k) = b.by((92.0, 780.0, 215.0, 1.12), (960.0, 200.0, 170.0, 1.05), (86.0, 450.0, 128.0, 0.8));
    let long = step * 4.0;
    // Le fil descend d'une heure à la suivante.
    let l = b.shape("Fil", ShapeKind::Rect, 6.0 * k, long, BLUE, x, top + long / 2.0);
    l.enter = Some(Motion::new(Preset::Wipe, 2.6).dir(Dir::Down).delay(0.7));
    let list = ["Accueil", "Ouverture et prière", "Conférence", "Repas partagé", "Concert de clôture"];
    for (i, s) in list.into_iter().enumerate() {
        let (at, y) = (0.75 + 0.5 * i as f32, top + step * i as f32);
        let l = b.shape("Repère", ShapeKind::Ellipse, 34.0 * k, 34.0 * k, BLUE, x, y);
        l.stroke = Some(Stroke { color: PAPER, width: 5.0 * k });
        l.enter = enter(Preset::Pop, 0.45, at);
        b.hit(Sfx::Click, 0.3, 0.0);
        let l = b.text("00 H 00", BIG, 400, 88.0 * k, PAPER, x + 62.0 * k, y + 2.0);
        tune(l, Align::Left, 10.0, 260.0 * k);
        l.enter = slide(Preset::Reveal, 0.6, Dir::Up, at + 0.05);
        let l = b.text(s, BOLD, 700, 46.0 * k, PAPER.alpha(225), x + 325.0 * k, y);
        tune(l, Align::Left, -10.0, w - x - 325.0 * k - w * 0.055);
        l.enter = Some(Motion::new(Preset::Slide, 0.8).dir(Dir::Left).amount(0.35).delay(at + 0.12));
    }
    b.plane(0.04);
    b.film(Make { force: b.by(0.1, 0.16, 0.12), ..Make::new(Move::Rise) }, 0.0, &[]);
}

// ---------------------------------------------------------------- conférence

/// L'intervenant, son sujet et son nom.
pub fn speaker(b: &mut Build, _: u32) {
    let h = b.h;
    b.scene("L'intervenant", 5.0, Fill::solid(PAPER), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    let (x, y, pw, ph) = b.by((540.0, 1330.0, 860.0, 1180.0), (1430.0, 540.0, 700.0, 1080.0), (770.0, 540.0, 620.0, 1080.0));
    let dir = b.by(Dir::Up, Dir::Left, Dir::Left);
    let l = b.shape("Panneau", ShapeKind::Rect, pw, ph, BLUE, x, y);
    l.enter = slide(Preset::Wipe, 0.7, dir, 0.0);
    b.hit(Sfx::Whoosh, 0.45, 0.0);
    b.plane(1.2);
    hatch(b, BLACK.alpha(100), x + pw * 0.22, y - ph * 0.22, pw * 0.7, ph * 0.5, 90, 18, 0.4);
    b.plane(1.0);
    let (tall, px) = b.by((1230.0, 660.0), (1040.0, 1440.0), (830.0, 800.0));
    // Le bas de la photo passe sous l'image.
    let l = b.cutout(Picture::Student, tall, px, h - tall * 0.43);
    l.name = "Ton intervenant".into();
    mono(l, 0.18);
    l.shadow = Some(Shadow { color: Color::BLACK.alpha(100), offset: vec2(-14.0, 8.0), blur: 46.0 });
    l.enter = Some(Motion::new(Preset::Whip, 1.0).dir(Dir::Up).amount(0.6).delay(0.2));
    let who = l.id;
    b.plane(0.1);
    let (x, y, size, fit, k) = b.by((62.0, 420.0, 176.0, 960.0, 1.0), (110.0, 420.0, 176.0, 960.0, 1.0), (56.0, 270.0, 100.0, 385.0, 0.7));
    let l = b.text("CONFÉRENCE", BOLD, 800, 38.0 * k, BLUE, x + 4.0, y - size * 1.42);
    tune(l, Align::Left, 220.0, fit);
    l.enter = letters(Preset::Fade, 0.7, 0.25);
    b.plane(0.3);
    let l = b.text("Le titre\ndu sujet", "Inter Tight", 900, size, BLACK, x, y);
    tune(l, Align::Left, -45.0, fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.0;
    }
    l.enter = Some(Motion::new(Preset::Reveal, 0.9).by(Unit::Line, 0.35).delay(0.4));
    b.hit(Sfx::Impact, 0.5, 0.0);
    b.plane(0.2);
    let (x, y, k) = b.by((62.0, 1560.0, 1.0), (110.0, 800.0, 1.0), (56.0, 860.0, 0.76));
    boxed(b, "PRÉNOM NOM", BOLD, 900, 62.0 * k, (PAPER, BLACK), x, y, 580.0 * k, 124.0 * k, 1.2);
    b.hit(Sfx::Whip, 0.35, 0.0);
    boxed(b, "Fonction ou domaine", BOLD, 700, 36.0 * k, (BLACK, Color::WHITE), x, y + 104.0 * k, 480.0 * k, 78.0 * k, 1.45);
    b.plane(-0.12);
    b.film(Make { force: b.by(0.15, 0.24, 0.18), ..Make::new(Move::Orbit) }, 0.12, &[(0.0, who)]);
    b.cut(Sfx::Whip, 0.45);
}

pub fn talk_day(b: &mut Build, _: u32) {
    super::school::day(b, Picture::Laureate);
}

// ---------------------------------------------------------------- compte à rebours

/// Trois, deux, un : un cercle se referme autour de chaque chiffre.
pub fn count(b: &mut Build, i: u32) {
    let (w, h) = (b.w, b.h);
    let (back, ink, ring) = [(BLACK, PAPER, BLUE), (BLUE, Color::WHITE, BLACK), (PAPER, BLACK, BLUE)][i as usize % 3];
    let n = 3 - (i % 3);
    b.scene(&format!("Dans {n}"), 1.25, Fill::solid(back), TransitionKind::Zoom, Dir::Up);
    b.s.transition.dur = 0.3;
    let end = b.s.duration;
    let u = w.min(h);
    let (x, y) = (w / 2.0, h * b.by(0.46, 0.5, 0.5));
    hatch(b, ring.alpha(110), x + u * [0.3, -0.32, 0.28][i as usize % 3], y - u * 0.3, u * 0.7, u * 0.55, 90, 3 + i, 0.0);
    let d = u * b.by(0.86, 0.84, 0.82);
    let l = b.shape("Cercle", ShapeKind::Ring, d, d, ink.alpha(36), x, y);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 0.94;
    }
    let l = b.shape("Cercle qui se ferme", ShapeKind::Ring, d, d, ring, x, y);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 0.94;
        s.sweep.keys = vec![key(0.0, 0.0, Ease::Glide), key(end, 1.0, Ease::Linear)];
    }
    let l = b.text(&n.to_string(), BIG, 400, u * 0.86, ink, x, y + u * 0.02);
    l.enter = enter(Preset::ZoomOut, 0.5, 0.0);
    l.scale.keys = vec![key(0.0, vec2(1.0, 1.0), Ease::Linear), key(end, vec2(1.07, 1.07), Ease::Linear)];
    b.hit(Sfx::Impact, 0.45, 0.0);
    if b.a != Aspect::Square {
        let l = b.text("ÇA COMMENCE DANS", BOLD, 800, 40.0, ink, x, b.by(h * 0.13, h * 0.055, 0.0));
        tune(l, Align::Center, 220.0, w * 0.86);
    }
}

/// L'annonce que le compte à rebours préparait.
pub fn reveal(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("L'annonce", 4.0, Fill::solid(DEEP), TransitionKind::Fade, Dir::Up);
    let back = night_photo(b, Picture::Campus, Color::hex(0xA9BEFF), Fill::linear(BLUE.alpha(30), DEEP.alpha(215), 90.0));
    let (y, size) = b.by((850.0, 330.0), (440.0, 400.0), (430.0, 310.0));
    let l = b.text("C'EST PARTI", BIG, 400, size, Color::WHITE, w / 2.0, y);
    tune(l, Align::Center, 0.0, w * 0.84);
    l.enter = letters(Preset::Reveal, 0.8, 0.05);
    let title = l.id;
    b.hit(Sfx::Drop, 0.5, 0.0);
    b.plane(0.2);
    let (y, k) = b.by((1090.0, 1.0), (720.0, 1.0), (650.0, 0.85));
    boxed(b, "NOM DE L'ÉVÉNEMENT", BOLD, 900, 56.0 * k, (Color::WHITE, BLUE), w / 2.0 - 400.0 * k, y, 800.0 * k, 122.0 * k, 0.7);
    b.hit(Sfx::Whip, 0.35, 0.0);
    b.plane(-0.08);
    let size = b.by(150.0, 130.0, 120.0);
    let l = b.logo(size, w / 2.0, h - size * b.by(1.7, 0.85, 0.95));
    l.enter = enter(Preset::Fade, 0.8, 1.2);
    b.plane(0.1);
    b.film(Make { force: b.by(0.14, 0.24, 0.18), ..Make::new(Move::Back) }, 0.2, &[(0.0, back), (0.4, title)]);
}

// ---------------------------------------------------------------- témoignage

/// Une phrase dite par quelqu'un, son portrait et son nom.
pub fn testimony(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Témoignage", 6.4, Fill::solid(DEEP), TransitionKind::Fade, Dir::Up);
    let end = b.s.duration;
    night_photo(b, Picture::Library, Color::hex(0x7E96DA), Fill::linear(DEEP.alpha(120), DEEP.alpha(225), 90.0));
    let (tall, px) = b.by((1150.0, 715.0), (1000.0, 1430.0), (640.0, 790.0));
    let l = b.shape("Halo", ShapeKind::Ellipse, tall * 1.1, tall * 1.1, BLUE, px, h - tall * 0.52);
    l.fill = Fill::radial(BLUE.alpha(230), BLUE.alpha(0));
    l.enter = enter(Preset::Fade, 1.0, 0.0);
    b.plane(0.7);
    let l = b.cutout(Picture::Student, tall, px, h - tall * 0.43);
    l.name = "La personne".into();
    l.shadow = Some(Shadow { color: Color::BLACK.alpha(130), offset: vec2(-12.0, 8.0), blur: 50.0 });
    l.enter = Some(Motion::new(Preset::Slide, 1.1).dir(Dir::Up).amount(0.12));
    l.scale.keys = vec![key(0.0, vec2(1.0, 1.0), Ease::Linear), key(end, vec2(1.04, 1.04), Ease::Linear)];
    b.hit(Sfx::LongWhoosh, 0.3, 0.0);
    b.plane(0.15);
    if b.a != Aspect::Wide {
        // En hauteur, le nom est posé sur le buste : une ombre monte du bas.
        let l = b.shape("Ombre", ShapeKind::Rect, w * 1.1, h * 0.46, DEEP, w / 2.0, h * 0.8);
        l.fill = Fill::linear(DEEP.alpha(0), DEEP, 90.0);
        l.still = true;
        b.plane(0.0);
    }
    let (x, y, size, fit) = b.by((80.0, 520.0, 82.0, 920.0), (130.0, 455.0, 78.0, 900.0), (64.0, 300.0, 60.0, 960.0));
    let l = b.text("“", SERIF, 700, size * 3.2, GOLD, x - size * 0.1, y - size * b.by(2.2, 2.5, 1.75));
    tune(l, Align::Left, 0.0, 400.0);
    l.enter = enter(Preset::Fade, 0.8, 0.2);
    b.plane(0.3);
    let s = b.by(
        "Ici, j'ai appris un métier,\net trouvé des amis\npour la vie.",
        "Ici, j'ai appris\nun métier, et trouvé\ndes amis pour la vie.",
        "Ici, j'ai appris un métier,\net trouvé des amis\npour la vie.",
    );
    let l = b.text(s, SERIF, 700, size, Color::WHITE, x, y);
    tune(l, Align::Left, 0.0, fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.26;
    }
    l.shadow = soft(130, 3.0, 24.0);
    l.enter = Some(Motion::new(Preset::Fade, 2.4).by(Unit::Word, 0.85).delay(0.5));
    b.plane(-0.06);
    let (y, k) = b.by((1700.0, 1.1), (745.0, 0.95), (925.0, 0.85));
    let l = b.shape("Filet", ShapeKind::Rect, 120.0 * k, 5.0, GOLD, x + 60.0 * k, y - 66.0 * k);
    l.enter = slide(Preset::Wipe, 0.8, Dir::Right, 2.2);
    let l = b.text("Prénom Nom", BOLD, 800, 54.0 * k, Color::WHITE, x, y);
    tune(l, Align::Left, -10.0, fit);
    l.shadow = soft(140, 2.0, 18.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.8).delay(2.3));
    let l = b.text("Ta filière, promotion 20XX", BOLD, 500, 32.0 * k, SOFT, x, y + 62.0 * k);
    tune(l, Align::Left, 0.0, fit);
    l.shadow = soft(140, 2.0, 18.0);
    l.enter = enter(Preset::Fade, 0.8, 2.5);
    b.plane(-0.1);
    b.film(Make { force: b.by(0.1, 0.18, 0.12), ..Make::new(Move::Slide) }, 0.0, &[]);
}

// ---------------------------------------------------------------- vie de campus

const LIFE: [(&str, Picture); 4] = [("ÉTUDIER", Picture::Library), ("CROIRE", Picture::Church), ("BOUGER", Picture::Sport), ("GRANDIR", Picture::Graduate)];

/// Un verbe par photo : les lignes vides glissent en sens contraires, la ligne pleine tient le milieu.
pub fn life(b: &mut Build, i: u32) {
    let (w, h) = (b.w, b.h);
    let (word, photo) = LIFE[i as usize % LIFE.len()];
    b.scene(word, 2.6, Fill::solid(DEEP), TransitionKind::Glide, if i % 2 == 0 { Dir::Up } else { Dir::Down });
    b.s.transition.dur = 0.5;
    let end = b.s.duration;
    let l = b.backdrop(photo, 1.12, 1.02);
    duo(l, NIGHT, if i % 2 == 0 { Color::hex(0x8FA9FF) } else { Color::hex(0xE9EDF7) }, 0.25);
    b.veil(Fill::linear(DEEP.alpha(90), DEEP.alpha(170), 90.0));
    let size = b.by(360.0, 430.0, 330.0);
    let rows = b.by(2i32, 1, 1);
    for r in -rows..=rows {
        let y = h / 2.0 + r as f32 * size * 0.92;
        let l = b.text(word, BIG, 400, size, Color::WHITE, w / 2.0, y);
        tune(l, Align::Center, 0.0, w * 0.86);
        if r == 0 {
            l.shadow = soft(120, 6.0, 40.0);
            l.enter = letters(Preset::Reveal, 0.6, 0.0);
            b.hit(Sfx::Impact, 0.4, 0.0);
        } else {
            hollow(l, Color::WHITE.alpha(120), 3.0);
            glide(l, end, if r % 2 == 0 { 60.0 } else { -60.0 }, 0.0);
            l.enter = enter(Preset::Fade, 0.7, 0.1 + 0.1 * r.unsigned_abs() as f32);
        }
    }
    let (x, y, k) = b.by((62.0, 1800.0, 1.0), (100.0, 990.0, 0.9), (54.0, 1010.0, 0.8));
    let l = b.shape("Trait", ShapeKind::Rect, 110.0 * k, 8.0, BLUE, x + 55.0 * k, y);
    l.enter = slide(Preset::Wipe, 0.5, Dir::Right, 0.2);
    let l = b.text(&format!("{:02} / {:02}", i + 1, LIFE.len()), BOLD, 800, 34.0 * k, Color::WHITE, x + 138.0 * k, y);
    tune(l, Align::Left, 60.0, 400.0);
    l.enter = enter(Preset::Fade, 0.5, 0.3);
    b.cut(Sfx::Whoosh, 0.4);
}

// ---------------------------------------------------------------- l'année en chiffres

/// Trois nombres montent, chacun avec sa barre.
pub fn tally(b: &mut Build, _: u32) {
    let (w, _) = (b.w, b.h);
    b.scene("L'année en chiffres", 6.0, Fill::solid(DEEP), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.5;
    night_photo(b, Picture::Gate, Color::hex(0x8DA4F0), Fill::linear(DEEP.alpha(110), DEEP.alpha(220), 90.0));
    let (x, y, size, fit) = b.by((80.0, 330.0, 124.0, 920.0), (130.0, 220.0, 108.0, 1600.0), (64.0, 170.0, 92.0, 950.0));
    let l = b.text(b.by("L'année\nen chiffres", "L'année en chiffres", "L'année en chiffres"), SERIF, 700, size, Color::WHITE, x, y);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.9).by(Unit::Line, 0.35).delay(0.1));
    b.hit(Sfx::LongWhoosh, 0.3, 0.0);
    let gap = b.by(size * 1.65, size, size);
    let l = b.shape("Filet", ShapeKind::Rect, 130.0, 6.0, GOLD, x + 65.0, y + gap);
    l.enter = slide(Preset::Wipe, 0.8, Dir::Right, 0.5);
    b.plane(0.25);
    let list = [("1 200", "Ton premier chiffre clé", 0.92), ("95 %", "Ton deuxième chiffre clé", 0.78), ("40", "Ton troisième chiffre clé", 0.55)];
    let wide = b.a == Aspect::Wide;
    let (top, step, size) = b.by((780.0, 370.0, 180.0), (610.0, 580.0, 184.0), (400.0, 232.0, 108.0));
    for (i, (n, about, part)) in list.into_iter().enumerate() {
        let at = 0.8 + 0.45 * i as f32;
        let (x, y) = if wide { (x + step * i as f32, top) } else { (x, top + step * i as f32) };
        let long = if wide { 480.0 } else { w - 2.0 * x };
        let l = b.text(n, SERIF, 700, size, Color::WHITE, x, y);
        tune(l, Align::Left, 0.0, long);
        if let Kind::Text(t) = &mut l.kind {
            t.tally = Some(Tally { at, dur: 1.5 });
        }
        l.enter = enter(Preset::Fade, 0.6, at);
        b.hit(Sfx::Click, 0.25, 0.0);
        let by = y + size * 0.72;
        for (name, c, k, d) in [("Fond de barre", Color::WHITE.alpha(40), 1.0, 0.0), ("Barre", BLUE.shade(1.25), part, 0.15)] {
            let l = b.shape(name, ShapeKind::Rect, long * k, 10.0, c, x + long * k / 2.0, by);
            round(l, 5.0);
            l.enter = slide(Preset::Wipe, 1.3, Dir::Right, at + d);
        }
        let l = b.text(about, BOLD, 500, b.by(38.0, 34.0, 29.0), SOFT, x, by + size * b.by(0.27, 0.27, 0.3));
        tune(l, Align::Left, 0.0, long);
        l.enter = Some(Motion::new(Preset::Slide, 0.8).by(Unit::Word, 0.5).dir(Dir::Up).amount(0.4).delay(at + 0.25));
        b.plane([0.05, 0.0, -0.05][i]);
    }
    b.film(Make { force: b.by(0.1, 0.16, 0.1), ..Make::new(Move::Rise) }, 0.0, &[]);
    b.cut(Sfx::Whoosh, 0.35);
}

// ---------------------------------------------------------------- soirée musicale

/// Une affiche de concert : deux projecteurs, de la poussière dorée, un titre qui accroche la lumière.
pub fn concert(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("La soirée", 6.0, Fill::linear(Color::hex(0x120A05), NIGHT, 90.0), TransitionKind::Fade, Dir::Up);
    let end = b.s.duration;
    let l = b.print(Picture::Church, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
    l.name = "Photo de fond".into();
    duo(l, Color::hex(0x080403), Color::hex(0xB98A4A), 0.3);
    b.veil(Fill::linear(NIGHT.alpha(120), NIGHT.alpha(225), 90.0));
    b.plane(2.0);
    // Les projecteurs balaient lentement la scène.
    for (i, s) in [-1.0f32, 1.0].into_iter().enumerate() {
        let (bw, bh) = (w.max(h) * 0.36, h * 1.5);
        let l = b.shape("Projecteur", ShapeKind::Triangle, bw, bh, GOLD, w / 2.0 + s * w * 0.3, h * 0.55);
        l.fill = Fill::linear(Color::hex(0xFFE7B0).alpha(120), GOLD.alpha(0), 90.0);
        l.blur = 34.0.into();
        l.blend = Blend::Screen;
        l.rot.keys = vec![key(0.0, s * 26.0, Ease::Smooth), key(end * 0.55, s * 12.0, Ease::Smooth), key(end, s * 20.0, Ease::Linear)];
        l.enter = enter(Preset::Fade, 1.4, 0.2 * i as f32);
        if i == 0 {
            b.hit(Sfx::LongRiser, 0.25, 0.0);
        }
    }
    b.plane(1.0);
    for (count, away, seed) in [(36, 0.8, 4), (12, -0.3, 19)] {
        let l = b.decor(DecorStyle::Particles, count, Fill::solid(GOLD.alpha(170)));
        if let Kind::Decor(d) = &mut l.kind {
            (d.seed, d.scale, d.speed) = (seed, 0.7, 0.4);
        }
        l.enter = enter(Preset::Fade, 1.2, 0.3);
        b.plane(away);
    }
    let c = w / 2.0;
    let (y, size, k) = b.by((830.0, 184.0, 1.15), (440.0, 186.0, 1.05), (430.0, 150.0, 0.92));
    let l = b.text("L'UNIVERSITÉ TE PRÉSENTE", BOLD, 700, 32.0 * k, Color::hex(0xF3E6C8), c, y - size * 1.65);
    tune(l, Align::Center, 240.0, w * 0.84);
    l.enter = letters(Preset::Fade, 1.0, 0.4);
    b.plane(0.15);
    let l = b.text("Soirée\nmusicale", SERIF, 700, size, GOLD, c, y);
    tune(l, Align::Center, 0.0, w * 0.84);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.08;
    }
    l.shadow = soft(170, 6.0, 40.0);
    l.shine = Some(Shine { color: Color::WHITE.alpha(170), delay: 2.2, sweep: 1.4, every: 30.0, ..Shine::default() });
    l.enter = Some(Motion::new(Preset::Reveal, 1.2).by(Unit::Line, 0.35).delay(0.7));
    b.hit(Sfx::Impact, 0.35, 0.0);
    b.plane(-0.04);
    let y = y + size * 1.6;
    let l = b.shape("Filet", ShapeKind::Rect, 170.0 * k, 4.0, GOLD, c, y);
    l.enter = enter(Preset::Fade, 0.8, 1.5);
    let l = b.text("Samedi 00 mois, 00 h 00", BOLD, 700, 44.0 * k, Color::WHITE, c, y + 74.0 * k);
    tune(l, Align::Center, 0.0, w * 0.84);
    l.enter = Some(Motion::new(Preset::Reveal, 0.9).delay(1.7));
    let l = b.text("Lieu de la soirée, entrée libre", BOLD, 500, 32.0 * k, Color::hex(0xF3E6C8), c, y + 136.0 * k);
    tune(l, Align::Center, 0.0, w * 0.84);
    l.enter = enter(Preset::Fade, 0.9, 2.0);
    b.plane(0.06);
    b.film(Make { force: b.by(0.12, 0.2, 0.14), ..Make::new(Move::Forward) }, 0.0, &[]);
}

// ---------------------------------------------------------------- écran de fin

/// La fin d'une vidéo en ligne : la place de deux vidéos conseillées et du bouton d'abonnement, pendant dix secondes.
pub fn ending(b: &mut Build, _: u32) {
    let w = b.w;
    b.scene("Écran de fin", 10.0, Fill::linear(BLUE.shade(0.7), DEEP, 60.0), TransitionKind::Fade, Dir::Up);
    let end = b.s.duration;
    let (x, y, hw, hh) = b.by((880.0, 260.0, 520.0, 560.0), (300.0, 820.0, 700.0, 460.0), (920.0, 160.0, 380.0, 340.0));
    hatch(b, BLACK.alpha(110), x, y, hw, hh, 96, 8, 0.1);
    glide(b.s.layers.last_mut().unwrap(), end, 40.0, 0.0);
    let (x, y, size, sy, ss) = b.by((110.0, 310.0, 150.0, 470.0, 42.0), (110.0, 290.0, 132.0, 440.0, 36.0), (60.0, 150.0, 104.0, 268.0, 30.0));
    let fit = b.by(w * 0.86, w * 0.42, w * 0.7);
    let l = b.text("Merci !", SERIF, 700, size, Color::WHITE, x, y);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 1.0).delay(0.2));
    b.hit(Sfx::LongWhoosh, 0.3, 0.0);
    let l = b.text("Continue avec nous :", BOLD, 500, ss, SOFT, x, sy);
    tune(l, Align::Left, 0.0, fit);
    l.enter = enter(Preset::Fade, 0.9, 0.6);
    // Les cadres ont la forme d'une vidéo, là où la plateforme posera les siennes.
    let (vx, vy, vw, dy) = b.by((540.0, 795.0, 860.0, 525.0), (1420.0, 300.0, 720.0, 470.0), (540.0, 0.0, 0.0, 0.0));
    let spots: Vec<(f32, f32, f32)> =
        if b.a == Aspect::Square { vec![(w * 0.27, 530.0, 460.0), (w * 0.73, 530.0, 460.0)] } else { vec![(vx, vy, vw), (vx, vy + dy, vw)] };
    for (i, (x, y, vw)) in spots.into_iter().enumerate() {
        let (at, vh) = (0.7 + 0.25 * i as f32, vw * 9.0 / 16.0);
        let l = b.shape("Place d'une vidéo", ShapeKind::Rect, vw, vh, DEEP.alpha(150), x, y);
        round(l, 18.0);
        l.stroke = Some(Stroke { color: Color::WHITE.alpha(210), width: 4.0 });
        l.enter = Some(Motion::new(Preset::Slide, 1.0).dir(Dir::Up).amount(0.18).delay(at));
        b.hit(Sfx::Whip, 0.22, 0.0);
        let l = b.text(["Dernière vidéo", "À voir aussi"][i], BOLD, 700, vw * 0.055, SOFT.alpha(200), x, y);
        l.enter = enter(Preset::Fade, 0.8, at + 0.3);
    }
    let (lx, ly, d, tx) = b.by((200.0, 1715.0, 200.0, 340.0), (225.0, 740.0, 230.0, 380.0), (165.0, 860.0, 190.0, 300.0));
    let l = b.logo(d, lx, ly);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.8).delay(1.2));
    b.hit(Sfx::Ding, 0.2, 0.0);
    let k = b.by(1.0, 0.9, 0.9);
    let l = b.text("Abonne-toi", BOLD, 800, 56.0 * k, Color::WHITE, tx, ly - 24.0 * k);
    tune(l, Align::Left, -10.0, w * 0.6);
    l.enter = Some(Motion::new(Preset::Reveal, 0.8).delay(1.4));
    let fit = w * b.by(0.62, 0.3, 0.62);
    let l = b.text("Université Adventiste Zurcher", BOLD, 500, 30.0 * k, SOFT, tx, ly + 36.0 * k);
    tune(l, Align::Left, 0.0, fit);
    l.enter = enter(Preset::Fade, 0.8, 1.6);
}

// ---------------------------------------------------------------- pellicule

/// Un film de photos qui défile devant la caméra, de biais.
pub fn reel(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("La pellicule", 7.0, Fill::solid(Color::hex(0x0B0A09)), TransitionKind::Fade, Dir::Up);
    let end = b.s.duration;
    let l = b.print(Picture::Fields, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
    l.name = "Photo de fond".into();
    duo(l, Color::hex(0x080605), Color::hex(0x8A7458), 0.1);
    l.blur = 18.0.into();
    b.veil(Fill::solid(Color::hex(0x0B0A09).alpha(130)));
    b.plane(2.2);
    use Picture::*;
    let photos = [Class, Church, FaceB, Campus, Library, Sport, Road, Graduate];
    let (y, pw, ph) = b.by((820.0, 640.0, 480.0), (430.0, 640.0, 440.0), (430.0, 520.0, 380.0));
    let (tilt, gap) = (b.by(-7.0f32, -5.0, -6.0), 26.0);
    let (step, band) = (pw + gap, ph * 1.42);
    let run = step * (photos.len() as f32 - 1.0) - w * 0.55;
    let (s, c) = tilt.to_radians().sin_cos();
    // Tout avance ensemble, le long de la bande : ralenti au départ et à l'arrivée.
    let along = |l: &mut Layer, d: f32, off: f32| {
        let at = |d: f32| vec2(w * 0.3 + d * c - off * s, y + d * s + off * c);
        l.rot = tilt.into();
        l.pos = at(d).into();
        l.pos.keys = vec![key(0.0, at(d), Ease::Smooth), key(end, at(d - run), Ease::Linear)];
    };
    let long = step * (photos.len() as f32 + 5.0);
    let l = b.shape("Bande du film", ShapeKind::Rect, long, band, Color::hex(0x15120F), 0.0, 0.0);
    along(l, long / 2.0 - step * 3.0, 0.0);
    b.hit(Sfx::LongWhoosh, 0.3, 0.0);
    for off in [-1.0f32, 1.0] {
        // Les perforations sont une ligne de petits carrés écrits : un seul calque, facile à déplacer.
        let n = (long / 58.0) as usize;
        let l = b.text(&"■".repeat(n), "Inter", 400, 40.0, Color::hex(0xD9CDB8), 0.0, 0.0);
        tune(l, Align::Center, 300.0, long);
        l.name = "Perforations".into();
        along(l, long / 2.0 - step * 3.0, off * band * 0.42);
    }
    for (i, p) in photos.into_iter().enumerate() {
        let my = if matches!(p, FaceB) { -0.5 } else { 0.0 };
        let l = b.print(p, Mount { y: my, ..Mount::new(MountStyle::Full) }, pw, ph, 0.0, 0.0);
        l.name = format!("Photo {}", i + 1);
        round(l, 10.0);
        along(l, step * i as f32, 0.0);
    }
    b.plane(0.0);
    let (x, ty, size) = b.by((80.0, 1420.0, 150.0), (130.0, 860.0, 132.0), (64.0, 860.0, 112.0));
    let l = b.text("Nos souvenirs", SERIF, 700, size, PAPER, x, ty);
    tune(l, Align::Left, 0.0, w * 0.86);
    l.shadow = soft(160, 4.0, 30.0);
    l.enter = Some(Motion::new(Preset::Reveal, 1.1).delay(0.5));
    b.hit(Sfx::Shutter, 0.3, 0.0);
    let l = b.text("Année 20XX, sur le campus", BOLD, 500, size * 0.29, Color::hex(0xD9CDB8), x + 4.0, ty + size * 0.82);
    tune(l, Align::Left, 20.0, w * 0.86);
    l.enter = enter(Preset::Fade, 0.9, 1.1);
    b.plane(-0.12);
    let path = [(0.0, Pose { zoom: 1.06, ..Pose::default() }, Ease::Smooth), (end, Pose { z: 0.03, roll: 0.8, zoom: 1.0, ..Pose::default() }, Ease::Linear)];
    b.fly(&path, 0.0, &[]);
}
