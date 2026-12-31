//! Université Adventiste Zurcher. Années, filières, dates, lieux et noms sont des textes à remplir :
//! rien n'est affirmé sur l'université.

use super::*;
use crate::camera::Pose;
use crate::{BannerProps, BannerStyle};

pub(super) const BLACK: Color = Color::hex(0x141416);
pub(super) const PAPER: Color = Color::hex(0xECE7E2);
/// Ombres et lumières des photos bleues. Leurs teintes suivent celle du modèle quand on la change.
pub(super) const DEEP: Color = Color::hex(0x060B22);
const SKY: Color = Color::hex(0x4A7BFF);

pub(super) const BIG: &str = "Bebas Neue";
pub(super) const BOLD: &str = "Montserrat";
const TAG: &str = "Oswald";

/// Arrive en clignotant, comme un tube qui s'allume.
fn flick(l: &mut Layer, at: f64) {
    let steps = [(0.0, 1.0), (0.05, 0.15), (0.11, 0.9), (0.16, 0.3), (0.23, 1.0)];
    l.opacity.keys = steps.map(|(t, v)| key(at + t, v, Ease::Hold)).to_vec();
    if at > 0.0 {
        l.opacity.keys.insert(0, key(0.0, 0.0, Ease::Hold));
    }
}

/// Tache de hachures. `count` : lignes sur sa hauteur.
#[allow(clippy::too_many_arguments)]
pub(super) fn hatch(b: &mut Build, c: Color, x: f32, y: f32, w: f32, h: f32, count: u32, seed: u32, at: f64) {
    let l = b.decor(DecorStyle::Hatch, count, Fill::solid(c));
    if let Kind::Decor(d) = &mut l.kind {
        (d.size, d.speed, d.seed) = (vec2(w, h), 0.0, seed);
    }
    l.pos = vec2(x, y).into();
    flick(l, at);
}

/// Grille de points qui apparaît.
fn dots(b: &mut Build, x: f32, y: f32, w: f32, h: f32, count: u32, at: f64) {
    let l = b.decor(DecorStyle::Dots, count, Fill::solid(Color::WHITE.alpha(210)));
    if let Kind::Decor(d) = &mut l.kind {
        (d.size, d.speed, d.scale) = (vec2(w, h), 0.0, 1.0);
    }
    l.pos = vec2(x, y).into();
    flick(l, at);
}

pub(super) fn duo(l: &mut Layer, dark: Color, light: Color, contrast: f32) {
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { tone: PhotoTone::Duo, dark, light, contrast, ..Default::default() };
    }
}

pub(super) fn mono(l: &mut Layer, contrast: f32) {
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { tone: PhotoTone::Mono, contrast, ..Default::default() };
    }
}

fn echo(l: &mut Layer, count: u32, cut: f32) {
    if let Kind::Text(t) = &mut l.kind {
        t.echo = Some(Echo { count, cut });
    }
}

fn leading(l: &mut Layer, h: f32) {
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = h;
    }
}

/// Ne dépasse pas cette largeur.
fn tight(l: &mut Layer, most: f32) {
    if let Kind::Shape(s) = &mut l.kind {
        s.size.v.x = s.size.v.x.min(most);
    }
}

/// Lettres vides, au trait.
pub(super) fn hollow(l: &mut Layer, c: Color, width: f32) {
    l.fill = Fill::none();
    l.stroke = Some(Stroke { color: c, width });
}

pub fn slide(p: Preset, dur: f32, dir: Dir, at: f32) -> Option<Motion> {
    Some(Motion::new(p, dur).dir(dir).delay(at))
}

pub(super) fn letters(p: Preset, dur: f32, at: f32) -> Option<Motion> {
    Some(Motion::new(p, dur).by(Unit::Letter, 0.55).delay(at))
}

/// Valeur selon le format, comme `Build::by`.
fn per<T>(a: Aspect, tall: T, wide: T, square: T) -> T {
    match a {
        Aspect::Tall => tall,
        Aspect::Wide => wide,
        Aspect::Square => square,
    }
}

/// Glisse lentement tout le temps de la scène : rien n'est jamais tout à fait immobile.
pub fn glide(l: &mut Layer, end: f64, dx: f32, dy: f32) {
    let p = l.pos.v;
    l.pos.keys = vec![
        key(0.0, vec2(p.x - dx / 2.0, p.y - dy / 2.0), Ease::Linear),
        key(end, vec2(p.x + dx / 2.0, p.y + dy / 2.0), Ease::Linear),
    ];
}

/// Texte dans une boîte pleine, qui s'ouvre puis le laisse monter. `x` : bord gauche.
#[allow(clippy::too_many_arguments)]
pub(super) fn boxed(b: &mut Build, s: &str, font: &str, weight: u16, size: f32, (ink, back): (Color, Color), x: f32, y: f32, w: f32, h: f32, at: f32) {
    let l = b.shape("Boîte", ShapeKind::Rect, w, h, back, x + w / 2.0, y);
    l.enter = slide(Preset::Wipe, 0.35, Dir::Right, at);
    let l = b.text(s, font, weight, size, ink, x + w / 2.0, y);
    tune(l, Align::Center, 0.0, w - h * 0.5);
    l.enter = slide(Preset::Reveal, 0.4, Dir::Up, at + 0.2);
}

// ---------------------------------------------------------------- inscriptions

pub fn open(b: &mut Build, _: u32) {
    b.scene("Annonce", 2.8, Fill::solid(BLACK), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.4;
    let grey = Color::hex(0x77777C);
    let [p, q] = b.by(
        [(250.0, 420.0, 640.0, 760.0), (800.0, 1420.0, 640.0, 620.0)],
        [(240.0, 370.0, 560.0, 520.0), (1620.0, 860.0, 560.0, 420.0)],
        [(230.0, 260.0, 520.0, 460.0), (850.0, 850.0, 480.0, 420.0)],
    );
    hatch(b, grey, p.0, p.1, p.2, p.3, 92, 4, 0.0);
    hatch(b, grey, q.0, q.1, q.2, q.3, 78, 9, 1.0);
    let (x, y, size, copies, fit) = b.by((58.0, 1130.0, 248.0, 5, 975.0), (380.0, 640.0, 350.0, 2, 1420.0), (58.0, 620.0, 246.0, 3, 975.0));
    let l = b.text("INSCRIPTIONS", BIG, 400, size, BLUE, x, y);
    tune(l, Align::Left, 0.0, fit);
    echo(l, copies, if copies > 3 { 0.78 } else { 0.7 });
    l.enter = Some(Motion::new(Preset::Reveal, 0.75).by(Unit::Letter, 0.35).delay(0.1));
    b.hit(Sfx::Whip, 0.5, 0.0);
    let (x, y, size) = b.by((1030.0, 1222.0, 142.0), (1850.0, 740.0, 152.0), (1030.0, 716.0, 136.0));
    let l = b.text("OUVERTES", BOLD, 900, size, PAPER, x, y);
    tune(l, Align::Right, -50.0, 940.0);
    l.enter = slide(Preset::Whip, 0.5, Dir::Left, 0.95);
    l.motion_blur = true;
    b.hit(Sfx::Impact, 0.65, 0.0);
    let (x, y) = b.by((66.0, 1400.0), (388.0, 880.0), (66.0, 850.0));
    let l = b.text("ANNÉE 20XX – 20XX", BOLD, 700, 36.0, PAPER, x, y);
    tune(l, Align::Left, 180.0, 900.0);
    l.enter = letters(Preset::Fade, 0.7, 1.35);
    b.cut(Sfx::Whoosh, 0.45);
}

pub fn fields(b: &mut Build, _: u32) {
    b.scene("Filières", 3.4, Fill::solid(BLUE), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    let end = b.s.duration;
    let (x, y, w, h) = b.by((800.0, 420.0, 700.0, 800.0), (1500.0, 330.0, 760.0, 640.0), (820.0, 300.0, 560.0, 560.0));
    hatch(b, BLACK.alpha(120), x, y, w, h, 100, 15, 0.0);
    let (x0, x1, top) = b.by((62.0, 1018.0, 330.0), (110.0, 1810.0, 84.0), (62.0, 1018.0, 100.0));
    let l = b.text("CHOISIS TA FILIÈRE", BOLD, 800, 38.0, PAPER, x0 + 4.0, top);
    tune(l, Align::Left, 160.0, 900.0);
    l.enter = letters(Preset::Fade, 0.5, 0.0);
    let (y, step, size) = b.by((560.0, 270.0, 330.0), (272.0, 218.0, 270.0), (270.0, 210.0, 276.0));
    for i in 0..4 {
        let (left, at) = (i % 2 == 0, 0.1 + 0.2 * i as f32);
        let y = y + step * i as f32;
        let l = b.text(&format!("FILIÈRE {}", i + 1), BIG, 400, size, if left { BLACK } else { PAPER }, if left { x0 } else { x1 }, y);
        tune(l, if left { Align::Left } else { Align::Right }, 0.0, x1 - x0);
        if !left {
            hollow(l, PAPER, size * 0.014);
        }
        glide(l, end, if left { 34.0 } else { -34.0 }, 0.0);
        l.enter = slide(Preset::Whip, 0.55, if left { Dir::Right } else { Dir::Left }, at);
        l.motion_blur = true;
        b.hit(Sfx::Whip, 0.35, 0.0);
    }
    b.cut(Sfx::Whoosh, 0.45);
}

pub fn contact(b: &mut Build, _: u32) {
    let a = b.a;
    b.scene("Contact", 3.6, Fill::solid(PAPER), TransitionKind::Fade, Dir::Up);
    let (x, y, w, h) = b.by((800.0, 300.0, 640.0, 640.0), (1560.0, 540.0, 900.0, 960.0), (860.0, 250.0, 560.0, 560.0));
    hatch(b, BLACK.alpha(130), x, y, w, h, 104, 21, 0.0);
    let (lx, ly, ls) = b.by((250.0, 330.0, 340.0), (1540.0, 540.0, 600.0), (925.0, 905.0, 220.0));
    let l = b.logo(ls, lx, ly);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.6).delay(0.15));
    l.shadow = soft(60, 14.0, 30.0);
    let (x, y, size, n) = b.by((66.0, 1030.0, 278.0, 3), (110.0, 520.0, 330.0, 1), (62.0, 480.0, 270.0, 1));
    let l = b.text("INSCRIS-TOI", BIG, 400, size, BLACK, x, y);
    tune(l, Align::Left, 0.0, per(a, 960.0, 1050.0, 960.0));
    echo(l, n, 0.7);
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Letter, 0.35));
    b.hit(Sfx::Impact, 0.6, 0.0);
    let k = b.by(1.0, 1.0, 0.86);
    let ys = b.by([1220.0, 1380.0, 1480.0], [705.0, 855.0, 945.0], [640.0, 775.0, 860.0]);
    boxed(b, "AVANT LE 00 MOIS 20XX", BOLD, 900, 56.0 * k, (PAPER, BLUE), x + 4.0, ys[0], 900.0 * k, 118.0 * k, 0.75);
    let l = b.text("zurcher.edu.mg", BOLD, 900, 84.0 * k, BLACK, x + 2.0, ys[1]);
    tune(l, Align::Left, -30.0, 940.0);
    l.enter = letters(Preset::Reveal, 0.5, 1.15);
    let l = b.text("SAMBAINA, ANTSIRABE – MADAGASCAR", BOLD, 700, 32.0 * k, BLACK, x + 4.0, ys[2]);
    tune(l, Align::Left, 110.0, 940.0);
    l.enter = letters(Preset::Fade, 0.7, 1.5);
}

// ---------------------------------------------------------------- événement

pub fn event(b: &mut Build, _: u32) {
    let (a, width) = (b.a, b.w);
    b.scene("Le titre", 3.8, Fill::solid(DEEP), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    let end = b.s.duration;
    let l = b.print(Picture::Campus, Mount::new(MountStyle::Full), width, b.h, width / 2.0, b.h / 2.0);
    l.name = "Photo de fond".into();
    duo(l, Color::hex(0x030817), Color::hex(0xC9D8FF), 0.35);
    let back = l.id;
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    b.veil(Fill::linear(BLUE.alpha(20), BLUE.alpha(200), 90.0));
    b.plane(2.4);
    let [p, q] = b.by([(200.0, 480.0), (940.0, 1480.0)], [(330.0, 250.0), (1780.0, 800.0)], [(180.0, 170.0), (960.0, 800.0)]);
    dots(b, p.0, p.1, 290.0, 240.0, 5, 0.5);
    dots(b, q.0, q.1, 120.0, 340.0, 7, 0.9);
    b.plane(1.3);
    let (x, y, size) = b.by((540.0, 760.0, 440.0), (810.0, 350.0, 400.0), (540.0, 370.0, 370.0));
    let l = b.text("PORTES", BIG, 400, size, Color::WHITE, x, y);
    tune(l, Align::Center, 0.0, width * 0.83);
    l.enter = letters(Preset::Reveal, 0.65, 0.1);
    b.hit(Sfx::Impact, 0.6, 0.0);
    b.plane(0.6);
    // Le second mot est devant, sur sa plaque.
    let (x, y, size) = b.by((540.0, 1130.0, 385.0), (1090.0, 680.0, 400.0), (540.0, 690.0, 360.0));
    let l = b.shape("Bloc de couleur", ShapeKind::Rect, size * 3.42, size * 0.88, BLUE, x, y);
    l.fill = Fill::solid(BLUE);
    tight(l, width * 0.94);
    l.enter = slide(Preset::Wipe, 0.4, Dir::Right, 0.35);
    let l = b.text("OUVERTES", BIG, 400, size, Color::WHITE, x, y);
    tune(l, Align::Center, 0.0, width * 0.88);
    l.enter = letters(Preset::Reveal, 0.55, 0.5);
    let title = l.id;
    b.hit(Sfx::Punch, 0.5, 0.0);
    b.plane(0.1);
    let (x, y) = b.by((70.0, 1500.0), (104.0, 780.0), (56.0, 860.0));
    let l = b.text("#campus", BOLD, 700, 28.0, PAPER, x, y);
    l.rot = (-90.0).into();
    l.enter = enter(Preset::Fade, 0.4, 1.1);
    let (s, x, y, size) = b.by(
        ("SAMEDI 00 MOIS\n00 H 00\nLIEU DE L'ÉVÉNEMENT", 540.0, 1530.0, 44.0),
        ("SAMEDI 00 MOIS  ·  00 H 00  ·  LIEU DE L'ÉVÉNEMENT", 960.0, 985.0, 32.0),
        ("SAMEDI 00 MOIS  ·  00 H 00", 540.0, 970.0, 36.0),
    );
    let l = b.text(s, BOLD, 700, size, PAPER, x, y);
    tune(l, Align::Center, 150.0, width * 0.86);
    leading(l, 1.5);
    l.enter = letters(Preset::Fade, 0.8, 1.15);
    b.plane(0.0);
    // Tout devant, quelques formes que la caméra frôle.
    let l = b.shape("Triangle", ShapeKind::Triangle, 60.0, 52.0, PAPER, b.by(330.0, 420.0, 300.0), b.by(1370.0, 880.0, 890.0));
    glide(l, end, 0.0, -70.0);
    l.enter = enter(Preset::Pop, 0.35, 0.95);
    b.plane(-0.25);
    let (x, y, size) = b.by((960.0, 500.0, 150.0), (1690.0, 230.0, 170.0), (985.0, 160.0, 110.0));
    let l = b.shape("Carré", ShapeKind::Rect, size, size, BLUE, x, y);
    l.rot.keys = vec![key(0.9, 0.0, Ease::Snappy), key(1.5, 90.0, Ease::Hold), key(2.3, 90.0, Ease::Snappy), key(2.9, 180.0, Ease::Linear)];
    l.enter = enter(Preset::Pop, 0.35, 0.6);
    b.plane(-0.4);
    b.film(Make { force: per(a, 0.23, 0.5, 0.36), ..Make::new(Move::Orbit) }, 0.45, &[(0.0, back), (0.35, title)]);
    b.cut(Sfx::Whip, 0.5);
}

pub fn date(b: &mut Build, _: u32) {
    day(b, Picture::Graduated);
}

pub fn match_day(b: &mut Build, _: u32) {
    day(b, Picture::Team);
}

pub(super) fn day(b: &mut Build, who: Picture) {
    let (a, height) = (b.a, b.h);
    b.scene("La date", 3.4, Fill::solid(BLACK), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.4;
    // Panneau de couleur, et deux personnes qui en sortent.
    let (px, py, pw, ph) = b.by((540.0, 1440.0, 1080.0, 960.0), (1480.0, 540.0, 880.0, 1080.0), (780.0, 540.0, 600.0, 1080.0));
    let l = b.shape("Panneau", ShapeKind::Rect, pw, ph, BLUE, px, py);
    l.enter = slide(Preset::Wipe, 0.45, if a == Aspect::Tall { Dir::Up } else { Dir::Left }, 0.0);
    b.plane(1.3);
    hatch(b, BLACK.alpha(110), px + pw * 0.2, py - ph * 0.2, pw * 0.6, ph * 0.5, 84, 33, 0.35);
    b.plane(1.15);
    let h = b.by(1050.0, 900.0, 740.0);
    let l = b.cutout(who, h, b.by(690.0, 1490.0, 800.0), height - h / 2.0 + 6.0);
    let person = l.id;
    mono(l, 0.2);
    l.shadow = Some(Shadow { color: Color::BLACK.alpha(90), offset: vec2(-12.0, 8.0), blur: 40.0 });
    l.enter = Some(Motion::new(Preset::Whip, 0.6).dir(Dir::Up).amount(0.6).delay(0.15));
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    b.plane(-0.12);
    let (x, y, size) = b.by((62.0, 360.0, 560.0), (110.0, 330.0, 560.0), (58.0, 280.0, 440.0));
    let l = b.text("00", BIG, 400, size, PAPER, x, y);
    let number = l.id;
    tune(l, Align::Left, -10.0, 700.0);
    l.enter = letters(Preset::Reveal, 0.5, 0.25);
    b.hit(Sfx::Punch, 0.6, 0.0);
    b.plane(0.4);
    let (x2, y2, size) = b.by((560.0, 472.0, 240.0), (610.0, 442.0, 240.0), (58.0, 555.0, 220.0));
    let l = b.text("MOIS", BIG, 400, size, PAPER, x2, y2);
    tune(l, Align::Left, 0.0, 460.0);
    hollow(l, PAPER, 5.0);
    l.enter = enter(Preset::Draw, 0.8, 0.35);
    b.plane(0.55);
    let (y, k) = b.by((655.0, 1.0), (665.0, 1.0), (720.0, 0.8));
    boxed(b, "À 00 H 00", TAG, 600, 74.0 * k, (BLACK, PAPER), x + 4.0, y, 380.0 * k, 122.0 * k, 0.8);
    let y = y + 128.0 * k;
    let l = b.text("LIEU DE\nL'ÉVÉNEMENT", BOLD, 900, 62.0 * k, PAPER, x + 4.0, y + 46.0 * k);
    tune(l, Align::Left, -10.0, per(a, 520.0, 620.0, 420.0));
    leading(l, 1.05);
    l.enter = Some(Motion::new(Preset::Reveal, 0.5).by(Unit::Line, 0.5).delay(1.05));
    b.plane(0.1);
    let (lx, ly, ls) = b.by((930.0, 210.0, 190.0), (1815.0, 108.0, 160.0), (985.0, 96.0, 140.0));
    let l = b.logo(ls, lx, ly);
    l.enter = enter(Preset::ZoomOut, 0.5, 1.0);
    l.still = true;
    b.film(Make { force: per(a, 0.19, 0.26, 0.2), ..Make::new(Move::Orbit) }, 0.14, &[(0.0, person), (1.2, number)]);
}

// ---------------------------------------------------------------- journal du campus

/// Une case du mur, en noir et blanc ou en bleu. `at` : quand elle s'ouvre, d'un côté ; rien si elle est déjà là.
#[allow(clippy::too_many_arguments)]
fn tile(b: &mut Build, p: Picture, blue: bool, (x0, y0, x1, y1): (f32, f32, f32, f32), y: f32, zoom: f32, at: Option<(Dir, f64)>) {
    let m = Mount { y, zoom, ..Mount::new(MountStyle::Full) };
    let l = b.print(p, m, x1 - x0, y1 - y0, (x0 + x1) / 2.0, (y0 + y1) / 2.0);
    if blue {
        duo(l, DEEP, SKY, 0.35);
    } else {
        // Des blancs un peu retenus : le titre reste le plus clair.
        duo(l, Color::hex(0x08080A), Color::hex(0xDCDCDE), 0.12);
    }
    if let Some((dir, at)) = at {
        l.start = at;
        l.enter = slide(Preset::Wipe, 0.4, dir, 0.0);
    }
}

/// Distances des cases du mur, dans leur ordre, et de celle du titre.
const SEATS: [f32; 5] = [0.4, 1.6, -0.22, 0.9, 2.4];
const TITLE: f32 = 0.5;

pub fn wall(b: &mut Build, _: u32) {
    let (a, width, height) = (b.a, b.w, b.h);
    b.scene("Le mur d'images", 4.2, Fill::solid(Color::hex(0x0A0A0C)), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    use Picture::*;
    let g = 8.0;
    // Rangées de cases : hauteurs, puis largeurs. La rangée du titre n'a qu'une photo.
    type Row<'a> = (f32, &'a [f32]);
    let rows: &[Row] = b.by(
        &[(380.0, &[620.0, 452.0]), (340.0, &[380.0, 692.0]), (460.0, &[1080.0]), (340.0, &[600.0, 472.0]), (368.0, &[420.0, 652.0])],
        &[(340.0, &[588.0, 700.0, 616.0]), (384.0, &[1920.0]), (340.0, &[588.0, 700.0, 616.0])],
        &[(330.0, &[580.0, 492.0]), (404.0, &[1080.0]), (330.0, &[430.0, 642.0])],
    );
    let photos: &[(Picture, bool, f32, f32)] = b.by(
        &[(Library, true, 0.0, 1.0), (Church, false, -0.2, 1.0), (FaceD, true, -0.7, 1.0), (Class, false, 0.2, 1.0), (Campus, false, 0.0, 1.0),
          (Sport, true, 0.0, 1.0), (Road, false, 0.0, 1.0), (Baobabs, false, 0.0, 1.0), (Gate, true, 0.9, 1.25)],
        &[(Library, true, 0.0, 1.0), (Class, false, 0.2, 1.0), (Church, true, -0.2, 1.0), (Campus, false, 0.2, 1.0), (Road, false, 0.0, 1.0),
          (Sport, true, 0.0, 1.0), (Gate, false, 0.9, 1.0)],
        &[(Library, true, 0.0, 1.0), (Class, false, 0.2, 1.0), (Campus, false, 0.0, 1.0), (Road, false, 0.0, 1.0), (Sport, true, 0.0, 1.0)],
    );
    let (mut y, mut i, mut mid) = (0.0, 0, 0.0);
    let mut spots = Vec::new();
    for (rh, cols) in rows {
        let mut x = 0.0;
        for cw in cols.iter() {
            let place = (x, y, (x + cw).min(width), (y + rh).min(height));
            let (p, blue, my, zoom) = photos[i];
            tile(b, p, blue, place, my, zoom, None);
            b.plane(if cols.len() == 1 { TITLE } else { SEATS[i % SEATS.len()] });
            if i == 0 {
                b.hit(Sfx::LongWhoosh, 0.5, 0.0);
            }
            spots.push(place);
            (x, i) = (x + cw + g, i + 1);
        }
        if cols.len() == 1 {
            mid = y + rh / 2.0;
        }
        y += rh + g;
    }
    let last = spots.len() - 1;
    // Le format vertical a plus de cases : ici, elles attendent hors de l'image.
    for k in i..9 {
        let (p, blue, my) = [(Baobabs, false, 0.0), (Gate, true, 0.9), (FaceD, true, -0.7), (Church, false, -0.2)][k % 4];
        tile(b, p, blue, (0.0, height * 2.0, 500.0, height * 2.0 + 340.0), my, 1.0, None);
        b.plane(SEATS[k % SEATS.len()]);
    }
    // En route, deux cases changent d'image.
    let (swap, my) = b.by((FaceB, -0.7), (FaceA, -0.55), (Church, -0.55));
    tile(b, swap, false, spots[0], my, 1.0, Some((Dir::Down, 2.1)));
    b.plane(SEATS[0]);
    tile(b, Fields, true, spots[last], 0.0, 1.0, Some((Dir::Up, 2.5)));
    b.plane(SEATS[last % SEATS.len()]);
    let l = b.decor(DecorStyle::Diamonds, b.by(3, 5, 3), Fill::solid(Color::WHITE.alpha(96)));
    l.blend = Blend::Screen;
    glide(l, 4.2, 60.0, 0.0);
    l.enter = enter(Preset::Fade, 0.6, 0.5);
    b.plane(-0.24);
    let veil = b.shape("Voile", ShapeKind::Rect, width * 1.02, b.by(460.0, 384.0, 404.0), Color::BLACK.alpha(120), width / 2.0, mid);
    veil.enter = enter(Preset::Fade, 0.4, 0.3);
    b.plane(0.0);
    let marks = b.by([(170.0, 250.0), (930.0, 560.0), (760.0, 1700.0)], [(186.0, 288.0), (1762.0, 120.0), (1150.0, 978.0)], [(120.0, 250.0), (980.0, 80.0), (700.0, 980.0)]);
    for (k, (x, y)) in marks.into_iter().enumerate() {
        let l = b.shape("Plus", ShapeKind::Cross, 48.0, 48.0, Color::WHITE, x, y);
        if let Kind::Shape(s) = &mut l.kind {
            s.inner = 0.16;
        }
        l.rot = 45.0.into();
        l.enter = enter(Preset::Spin, 0.5, 0.9 + 0.12 * k as f32);
    }
    b.plane(-0.3);
    // Le titre : un mot sur l'image, l'autre sur la couleur.
    let (size, x, bw) = b.by((190.0, 64.0, 464.0), (240.0, 220.0, 625.0), (190.0, 64.0, 464.0));
    let bx = b.by(980.0, 1538.0, 980.0) - bw;
    let y = mid - b.by(34.0, 40.0, 34.0);
    let l = b.text("UAZ", "Inter Tight", 900, size, Color::WHITE, bx - size * 0.13, y);
    tune(l, Align::Right, -30.0, bx - x);
    let title = l.id;
    l.enter = letters(Preset::Reveal, 0.55, 0.6);
    b.hit(Sfx::Impact, 0.6, 0.0);
    let l = b.shape("Bloc de couleur", ShapeKind::Rect, bw, size * 1.2, BLUE, bx + bw / 2.0, y);
    l.enter = slide(Preset::Wipe, 0.35, Dir::Right, 0.85);
    let l = b.text("INFOS", "Inter Tight", 900, size, Color::WHITE, bx + bw / 2.0, y);
    tune(l, Align::Center, -30.0, bw * 0.9);
    l.enter = letters(Preset::Reveal, 0.45, 1.0);
    let l = b.text("L'ACTUALITÉ DE LA SEMAINE", BOLD, 700, b.by(34.0, 36.0, 34.0), Color::WHITE, width / 2.0, mid + b.by(122.0, 146.0, 122.0));
    tune(l, Align::Center, per(a, 260.0, 420.0, 260.0), width * 0.88);
    l.enter = enter(Preset::Tracking, 0.8, 1.2);
    b.plane(-0.26);
    // Partie de tout près, entre les photos éparpillées, la caméra recule : elles s'alignent en un mur.
    let pose = |x: f32, z: f32, pan: f32, roll: f32| Pose { x, z, pan, roll, ..Pose::default() };
    let (side, turn, land) = b.by((0.05, -5.0, 1.2), (0.1, -9.0, 1.7), (0.05, -5.0, 1.2));
    let path = [(0.0, pose(side, 0.55, turn, 5.0), Ease::Out), (land, pose(0.004, 0.02, -0.3, 0.0), Ease::Linear), (b.s.duration, Pose::default(), Ease::Linear)];
    b.fly(&path, 0.12, &[(0.0, title)]);
    b.cut(Sfx::Whoosh, 0.5);
}

/// Une nouvelle : l'image, et ce qu'il faut savoir en bas. À copier pour chaque information.
pub fn story(b: &mut Build, _: u32) {
    let (width, height) = (b.w, b.h);
    b.scene("Une information", 5.0, Fill::solid(BLACK), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    b.backdrop(Picture::Class, 1.02, 1.12);
    b.veil(Fill::linear(BLACK.alpha(0), BLACK.alpha(150), 90.0));
    let (x, y, k) = b.by((60.0, 250.0, 1.0), (96.0, 96.0, 1.0), (54.0, 82.0, 0.9));
    let line = "Inter Tight";
    boxed(b, "UAZ", line, 900, 44.0 * k, (Color::WHITE, BLACK), x, y, 136.0 * k, 66.0 * k, 0.0);
    boxed(b, "INFOS", line, 900, 44.0 * k, (Color::WHITE, BLUE), x + 136.0 * k, y, 174.0 * k, 66.0 * k, 0.15);
    let mut n = BannerProps::fresh(BannerStyle::Live, width, height);
    (n.name, n.role) = ("Le titre de l'information".into(), "Une phrase qui explique, sur une ligne".into());
    (n.tag, n.ink) = ("À la une".into(), BLACK);
    n.size = b.by(80.0, 88.0, 72.0);
    let low = n.area().y1;
    let (x, y) = b.by((60.0, 1530.0), (96.0, 980.0), (54.0, 1010.0));
    let name = n.name.clone();
    b.s.layers[1..].iter_mut().for_each(|l| l.still = true);
    let l = b.add(&name, Kind::Banner(n), x, y - low);
    l.still = true;
    l.fill = Fill::solid(BLUE);
    (l.start, l.end) = (0.4, 4.7);
    b.hit(Sfx::Whip, 0.45, 0.0);
    // Une photo filmée à la main ; les textes, eux, ne tremblent pas.
    b.film(Make { force: 0.45, ..Make::new(Move::Hand) }, 0.0, &[]);
}

// ---------------------------------------------------------------- histoire

const CREAM: Color = Color::hex(0xEFE6CF);
const OCHRE: Color = Color::hex(0xD99A2B);

/// Une date : la photo peinte au pinceau, l'année qui tourne, quelques lignes. À copier pour chaque époque.
pub fn past(b: &mut Build, i: u32) {
    let (a, width) = (b.a, b.w);
    let first = i == 0;
    b.scene(if first { "Une date" } else { "Une autre date" }, 5.4, Fill::solid(Color::hex(0x17130E)), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.7;
    b.p.grain = 0.45;
    let l = b.decor(DecorStyle::Wall, 1, Fill::linear(Color::hex(0x574C3D), Color::hex(0x0F0C0A), 0.0));
    if let Kind::Decor(d) = &mut l.kind {
        (d.speed, d.seed) = (0.0, 4 + i);
    }
    b.plane(1.2);
    // La seconde page est l'inverse de la première.
    let flip = |x: f32, w: f32| if first { x } else { width - x - w };
    let (px, py, pw, ph) = b.by((40.0, 170.0, 1000.0, 900.0), (50.0, 40.0, 1130.0, 990.0), (40.0, 30.0, 1000.0, 580.0));
    let (tx, tw) = b.by((90.0, 900.0), (1226.0, 600.0), (90.0, 900.0));
    let (px, tx) = (flip(px, pw), if a == Aspect::Wide { flip(tx, tw) } else { tx });
    let (hx, hy) = b.by((90.0, 110.0), (tx + 40.0, 116.0), (90.0, 640.0));
    if a != Aspect::Square {
        let l = b.text("Écris ici une phrase d'archive,\nà la main, à peine visible.", "Caveat", 400, 46.0, CREAM.alpha(70), hx, hy);
        tune(l, Align::Left, 10.0, 560.0);
        l.rot = (-2.0).into();
        l.enter = Some(Motion::new(Preset::Wipe, 1.6).dir(Dir::Right).delay(1.6));
    }
    b.plane(0.95);
    let m = Mount { y: if first { 0.0 } else { 0.1 }, ..Mount::new(MountStyle::Brush) };
    let l = b.print(if first { Picture::Church } else { Picture::Campus }, m, pw, ph, px + pw / 2.0, py + ph / 2.0);
    duo(l, Color::hex(0x120E09), Color::hex(0xF4E6C4), 0.18);
    l.enter = enter(Preset::Draw, 1.4, 0.0);
    let photo = l.id;
    b.hit(Sfx::LongWhoosh, 0.5, 0.0);
    b.plane(0.45);
    let l = b.decor(DecorStyle::Particles, 26, Fill::solid(CREAM.alpha(120)));
    l.name = "Poussière".into();
    if let Kind::Decor(d) = &mut l.kind {
        (d.scale, d.speed) = (0.55, 0.5);
    }
    b.plane(-0.45);
    let [s, q] = b.by([(120.0, 1010.0), (900.0, 1800.0)], [(110.0, 110.0), (1690.0, 1010.0)], [(990.0, 640.0), (900.0, 1030.0)]);
    for (k, ((x, y), (w, h))) in [(s, (72.0, 170.0)), (q, (330.0, 60.0))].into_iter().enumerate() {
        if a == Aspect::Square && k == 0 {
            continue;
        }
        let l = b.shape("Gribouillis", ShapeKind::Scribble, w, h, CREAM.alpha(110), if first || a != Aspect::Wide { x } else { width - x }, y);
        if let Kind::Shape(s) = &mut l.kind {
            (s.sides, s.inner) = (3 + k as u32 + i * 2, 0.12);
        }
        l.enter = enter(Preset::Draw, 0.9, 1.4 + 0.4 * k as f32);
    }
    b.plane(0.7);
    let (ys, size) = b.by(([1210.0, 1420.0, 1488.0, 1620.0], 380.0), ([370.0, 590.0, 652.0, 770.0], 330.0), ([730.0, 868.0, 912.0, 985.0], 230.0));
    let year = if first { "19XX" } else { "20XX" };
    let l = b.text("20XX", BIG, 400, size, CREAM, tx, ys[0]);
    tune(l, Align::Left, 0.0, tw);
    if let Kind::Text(t) = &mut l.kind
        && first
    {
        // Le compteur remonte le temps.
        t.next = Some(Next { text: year.into(), at: 0.9, dur: 1.2 });
    }
    l.enter = letters(Preset::Reveal, 0.6, 0.2);
    let year = l.id;
    b.hit(Sfx::Impact, 0.4, 0.0);
    b.plane(-0.12);
    let k = b.by(1.15, 1.0, 0.9);
    let l = b.text(if first { "LES PREMIÈRES ANNÉES" } else { "UNE AUTRE ÉTAPE" }, TAG, 600, 66.0 * k, OCHRE, tx, ys[1]);
    tune(l, Align::Left, 10.0, tw);
    l.enter = Some(Motion::new(Preset::Reveal, 0.7).by(Unit::Word, 0.5).delay(1.9));
    let l = b.shape("Trait", ShapeKind::Rect, tw, 4.0, CREAM, tx + tw / 2.0, ys[2]);
    l.fill = Fill::linear(CREAM, CREAM.alpha(0), 0.0);
    l.enter = slide(Preset::Wipe, 0.7, Dir::Right, 2.1);
    let s = b.by(
        ["Écris ici un moment de l'histoire\nde l'université, en deux\nou trois lignes.", "Écris ici ce qui a changé,\net ce qui est resté le même."],
        ["Écris ici un moment de l'histoire\nde l'université, en deux\nou trois lignes.", "Écris ici ce qui a changé,\net ce qui est resté le même."],
        ["Écris ici un moment de l'histoire\nde l'université.", "Écris ici ce qui a changé,\net ce qui est resté le même."],
    );
    let l = b.text(s[i as usize % 2], BOLD, 500, 35.0 * k, CREAM, tx, ys[3]);
    tune(l, Align::Left, 0.0, tw);
    leading(l, 1.5);
    l.enter = Some(Motion::new(Preset::Fade, 0.9).by(Unit::Word, 0.7).delay(2.3));
    b.plane(0.0);
    b.film(Make { force: per(a, 0.26, 0.32, 0.36), flip: !first, ..Make::new(Move::Orbit) }, 0.18, &[(0.0, photo), (1.0, year)]);
}

// ---------------------------------------------------------------- diplômés

/// Une personne entre deux mots géants. À copier autant de fois qu'il y a de diplômés.
pub fn graduate(b: &mut Build, i: u32) {
    let (a, width, height) = (b.a, b.w, b.h);
    b.scene("Un portrait", 3.6, Fill::solid(BLUE), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.4;
    let end = b.s.duration;
    let (hx, hy) = b.by((830.0, 500.0), (330.0, 330.0), (860.0, 300.0));
    hatch(b, BLACK.alpha(120), hx, hy, 640.0, 600.0, 96, 27, 0.1);
    b.plane(1.2);
    let (y, size) = b.by((560.0, 440.0), (330.0, 560.0), (300.0, 400.0));
    let l = b.text("PRÉNOM", BIG, 400, size, BLACK, width / 2.0, y);
    tune(l, Align::Center, 0.0, width * 0.84);
    glide(l, end, 40.0, 0.0);
    l.enter = letters(Preset::Reveal, 0.6, 0.1);
    b.hit(Sfx::Impact, 0.55, 0.0);
    b.plane(0.65);
    // La tête passe devant le prénom ; le nom, lui, ne monte pas jusqu'au visage.
    let ph = b.by(1290.0, 880.0, 730.0);
    let l = b.cutout(Picture::Laureate, ph, width / 2.0, height - ph / 2.0 + 6.0);
    mono(l, 0.15);
    l.shadow = soft(80, 10.0, 46.0);
    l.enter = Some(Motion::new(Preset::Whip, 0.65).dir(Dir::Up).amount(0.6).delay(0.2));
    let person = l.id;
    b.plane(0.1);
    let (y, size) = b.by((1440.0, 440.0), (835.0, 480.0), (830.0, 360.0));
    let l = b.text("NOM", BIG, 400, size, PAPER, width / 2.0, y);
    // Sur l'étole blanche, le nom reste lisible.
    l.shadow = soft(130, 6.0, 46.0);
    tune(l, Align::Center, 20.0, width * 0.93);
    glide(l, end, -40.0, 0.0);
    l.enter = letters(Preset::Reveal, 0.5, 0.55);
    b.hit(Sfx::Punch, 0.5, 0.0);
    b.plane(-0.2);
    let k = b.by(1.0, 1.0, 0.8);
    let (x, y) = b.by((62.0, 1680.0), (100.0, 985.0), (54.0, 1010.0));
    boxed(b, "FILIÈRE", TAG, 600, 58.0 * k, (Color::WHITE, BLACK), x, y, 290.0 * k, 104.0 * k, 0.9);
    // En hauteur, la personne prend tout le bas : sa phrase passe au-dessus du prénom.
    let (x, y, align) = b.by((66.0, 270.0, Align::Left), (1820.0, 975.0, Align::Right), (1026.0, 1005.0, Align::Right));
    let l = b.text("« Écris ici sa phrase\nla plus forte. »", BOLD, 800, 40.0 * k, PAPER, x, y);
    tune(l, align, -10.0, per(a, 800.0, 520.0, 560.0));
    leading(l, 1.25);
    l.enter = Some(Motion::new(Preset::Fade, 0.8).by(Unit::Word, 0.6).delay(1.2));
    b.plane(-0.05);
    b.film(Make { force: per(a, 0.2, 0.36, 0.28), flip: i % 2 == 0, ..Make::new(Move::Orbit) }, 0.2, &[(0.0, person)]);
}

// ---------------------------------------------------------------- pensée

pub fn thought(b: &mut Build, _: u32) {
    let a = b.a;
    b.scene("Pensée", 6.5, Fill::solid(BLUE), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.6;
    b.s.drift = 0.025;
    let [p, q] = b.by(
        [(820.0, 420.0, 620.0, 760.0), (300.0, 1560.0, 640.0, 560.0)],
        [(1580.0, 290.0, 680.0, 560.0), (930.0, 880.0, 560.0, 440.0)],
        [(860.0, 240.0, 520.0, 460.0), (560.0, 900.0, 520.0, 360.0)],
    );
    hatch(b, BLACK.alpha(130), p.0, p.1, p.2, p.3, 96, 4, 0.1);
    hatch(b, BLACK.alpha(130), q.0, q.1, q.2, q.3, 78, 9, 2.3);
    // Chaque mot prend la largeur de l'image.
    let x = b.by(58.0, 110.0, 58.0);
    let fit = b.by(966.0, 1700.0, 966.0);
    let [(y0, s0), (y1, s1), (y2, s2)] = b.by(
        [(470.0, 318.0), (775.0, 372.0), (1120.0, 422.0)],
        [(188.0, 262.0), (410.0, 262.0), (717.0, 590.0)],
        [(205.0, 300.0), (439.0, 300.0), (716.0, 423.0)],
    );
    let l = b.text("L'ÉTERNEL", BIG, 400, s0, PAPER, x, y0);
    tune(l, Align::Left, 0.0, fit);
    l.enter = letters(Preset::Reveal, 0.8, 0.3);
    b.hit(Sfx::Whoosh, 0.4, 0.0);
    let l = b.text("EST MON", BIG, 400, s1, PAPER, x, y1);
    tune(l, Align::Left, 0.0, fit);
    hollow(l, PAPER, 4.0);
    l.enter = enter(Preset::Draw, 1.0, 1.1);
    let l = b.text("BERGER", BIG, 400, s2, BLACK, x, y2);
    tune(l, Align::Left, 0.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Letter, 0.3).delay(1.9));
    b.hit(Sfx::Impact, 0.55, 0.0);
    let (tx, ty, size) = b.by((66.0, 1420.0, 92.0), (860.0, 410.0, 80.0), (64.0, 926.0, 50.0));
    let l = b.text("JE NE MANQUERAI\nDE RIEN.", BOLD, 900, size, PAPER, tx, ty);
    tune(l, Align::Left, -30.0, per(a, 950.0, 980.0, 700.0));
    leading(l, 1.02);
    l.enter = Some(Motion::new(Preset::Reveal, 0.8).by(Unit::Word, 0.6).delay(2.8));
    let (tx, ty) = b.by((68.0, 1600.0), (116.0, 985.0), (66.0, 1026.0));
    let l = b.text("PSAUME 23, 1", BOLD, 700, 38.0, PAPER, tx, ty);
    tune(l, Align::Left, 180.0, 700.0);
    l.enter = letters(Preset::Fade, 0.7, 3.6);
    b.hit(Sfx::Ding, 0.18, 0.0);
    let (lx, ly, ls) = b.by((900.0, 1590.0, 220.0), (1740.0, 910.0, 220.0), (965.0, 965.0, 150.0));
    b.logo(ls, lx, ly).enter = enter(Preset::Fade, 0.8, 4.0);
}
