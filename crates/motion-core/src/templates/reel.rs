//! Affiches qui s'enchaînent : un sujet détouré en noir et blanc, une couleur, une phrase dite mot par mot.
//! Les deux modèles ont le même plan ; seules la palette, les photos et les phrases changent.

use super::*;
use crate::text;

const BLACK: Color = Color::hex(0x0B0B0D);
const WHITE: Color = Color::WHITE;
const FONT: &str = "Inter Tight";
const MONO: &str = "Space Mono";
/// Silence avant le premier mot, puis cadence de la parole.
const FIRST: f32 = 0.15;
const PACE: f32 = 0.18;
/// Temps pour lire la phrase une fois complète.
const HOLD: f32 = 0.68;

const LINE: f32 = 1.08;
const PUNCH: f32 = 1.55;

struct Palette {
    /// La couleur des ronds et des aplats : la changer la change partout.
    main: Color,
    /// Petits signes et mots géants.
    spark: Color,
    ink: Color,
    paper: (Color, Color),
    night: Color,
}

const EMERALD: Palette = Palette {
    main: Color::hex(0x0A7F56),
    spark: Color::hex(0x0A7F56),
    ink: Color::hex(0x121414),
    paper: (Color::hex(0xF0EFEB), Color::hex(0xCDCBC5)),
    night: BLACK,
};

const ZURCHER: Palette = Palette {
    main: Color::hex(0x232E65),
    spark: Color::hex(0xC59A45),
    ink: Color::hex(0x141A3A),
    paper: (Color::hex(0xF7F3E9), Color::hex(0xD9D2C1)),
    night: Color::hex(0x0B0F24),
};

/// Où se posent la phrase et le sujet, selon le format.
struct Place {
    align: Align,
    /// Bord gauche et haut de la phrase, taille des mots.
    tx: f32,
    top: f32,
    size: f32,
    fit: f32,
    /// Centre du sujet et rayon du rond.
    x: f32,
    y: f32,
    r: f32,
}

fn place(b: &Build) -> Place {
    match b.a {
        Aspect::Tall => Place { align: Align::Left, tx: 130.0, top: 200.0, size: 88.0, fit: 860.0, x: 540.0, y: 1130.0, r: 400.0 },
        Aspect::Wide => Place { align: Align::Left, tx: 150.0, top: 330.0, size: 84.0, fit: 760.0, x: 1330.0, y: 560.0, r: 380.0 },
        Aspect::Square => Place { align: Align::Left, tx: 80.0, top: 78.0, size: 62.0, fit: 860.0, x: 600.0, y: 660.0, r: 290.0 },
    }
}

pub fn emerald(a: Aspect) -> Project {
    let c = &EMERALD;
    let set: [&dyn Fn(&mut Build); 6] = [
        &|b| {
            let s = "chaque géant\na commencé\npetit";
            poster(b, c, "Le rond", s, TransitionKind::Glide);
            on_disc(b, c, Picture::Baobab, true, s);
        },
        &|b| {
            let s = "ce n'est jamais\nune question de\nchance";
            poster(b, c, "Le mot géant", s, TransitionKind::Glide);
            behind(b, c, "chance", None, s);
        },
        &|b| {
            let s = "apprendre\nchaque jour";
            poster(b, c, "La nuit", s, TransitionKind::Glide);
            night(b, c, Picture::Library, s);
        },
        &|b| {
            let s = "avancer\npas à pas";
            poster(b, c, "Le socle", s, TransitionKind::Glide);
            stand(b, c, Picture::Player, s);
        },
        &|b| {
            let s = "et ne jamais\nêtre seul";
            poster(b, c, "L'équipe", s, TransitionKind::Disc);
            together(b, c, Picture::Team, s);
        },
        &|b| {
            let s = "pour enfin\nréussir";
            poster(b, c, "La répétition", s, TransitionKind::Cut);
            repeated(b, c, "réussir", Picture::Laureate, s);
        },
    ];
    reel("Affiches animées", a, &set)
}

pub fn zurcher(a: Aspect) -> Project {
    let c = &ZURCHER;
    let set: [&dyn Fn(&mut Build); 6] = [
        &|b| {
            let s = "ton avenir\ncommence\nici";
            poster(b, c, "Le rond", s, TransitionKind::Glide);
            on_disc(b, c, Picture::Student, false, s);
        },
        &|b| {
            let s = "apprendre\nchaque jour";
            poster(b, c, "La nuit", s, TransitionKind::Glide);
            night(b, c, Picture::Library, s);
        },
        &|b| {
            let s = "grandir\nensemble";
            poster(b, c, "L'équipe", s, TransitionKind::Glide);
            together(b, c, Picture::Team, s);
        },
        &|b| {
            let s = "décrocher\nton\ndiplôme";
            poster(b, c, "Le mot géant", s, TransitionKind::Disc);
            behind(b, c, "diplôme", Some(Picture::Graduated), s);
        },
        &|b| {
            let s = "et le vivre\navec\nfierté";
            poster(b, c, "La répétition", s, TransitionKind::Zoom);
            repeated(b, c, "fierté", Picture::Laureate, s);
        },
        &|b| {
            let s = "rejoins\nZurcher";
            poster(b, c, "Le logo", s, TransitionKind::Cut);
            closing(b, c, s);
        },
    ];
    reel("Affiches Zurcher", a, &set)
}

fn reel(name: &str, a: Aspect, set: &[&dyn Fn(&mut Build)]) -> Project {
    let mut p = project(name, a, &[]);
    for (i, f) in set.iter().enumerate() {
        scene(&mut p, a, i as u32, |b, _| f(b));
    }
    p.place_cues();
    p
}

/// Une affiche de papier, qui avance doucement ; son passage a déjà son bruitage.
fn poster(b: &mut Build, c: &Palette, name: &str, s: &str, to: TransitionKind) {
    b.scene(name, 0.0, Fill::radial(c.paper.0, c.paper.1), to, Dir::Left);
    b.s.drift = 0.05;
    let pass = match to {
        TransitionKind::Glide => 0.42,
        TransitionKind::Disc => 0.75,
        TransitionKind::Cut => 1.0,
        _ => 0.4,
    };
    b.s.transition.dur = pass;
    b.s.duration = f64::from(FIRST + PACE * (text::words(s).len() - 1) as f32 + HOLD + pass);
    match to {
        TransitionKind::Glide => b.cut(Sfx::Whoosh, 0.5),
        TransitionKind::Disc => b.cut(Sfx::Suck, 0.6),
        TransitionKind::Zoom => b.cut(Sfx::Whip, 0.5),
        _ => {}
    }
}

/// La phrase : fine et petite, un mot après l'autre ; la dernière ligne se détache.
fn phrase(b: &mut Build, s: &str, c: Color, at: &Place) {
    // Le haut de la phrase ne bouge pas, qu'elle ait deux ou trois lignes ; en 16:9, c'est son milieu.
    let (line, last) = (at.size * LINE, at.size * LINE * PUNCH);
    let tall = line * s.lines().count().saturating_sub(1) as f32 + last;
    let y = if b.a == Aspect::Wide && at.top > 300.0 { b.h * 0.47 } else { at.top + tall / 2.0 };
    let l = b.text(s, FONT, 300, at.size, c, at.tx, y);
    l.name = "Phrase".into();
    tune(l, at.align, -28.0, at.fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = LINE;
        t.spoken = (0..text::words(s).len()).map(|i| FIRST + PACE * i as f32).collect();
        t.punch = Some(Punch { scale: PUNCH, weight: 700 });
    }
    l.enter = enter(Preset::Blur, 0.32, 0.0);
}

/// Photo détourée, en noir et blanc. `h` est sa hauteur ; `y`, le bas du sujet.
fn cut_out<'b>(b: &'b mut Build, p: Picture, h: f32, x: f32, y: f32) -> &'b mut Layer {
    let a = picture(p);
    let w = h * a.image.width() as f32 / a.image.height() as f32;
    let end = b.s.duration;
    let l = b.image("Photo", a, w, h, None, x, y - h / 2.0);
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { tone: PhotoTone::Mono, contrast: 0.22, ..PhotoLook::default() };
    }
    // Le sujet avance un peu plus vite que le décor.
    l.scale.keys = vec![key(0.0, vec2(1.0, 1.0), Ease::Linear), key(end, vec2(1.035, 1.035), Ease::Linear)];
    l
}

#[allow(clippy::too_many_arguments)]
fn detail<'b>(b: &'b mut Build, k: ShapeKind, w: f32, h: f32, c: Color, x: f32, y: f32, at: f32) -> &'b mut Layer {
    let name = ShapeKind::ALL.iter().find(|s| s.0 == k).unwrap().1;
    let l = b.shape(name, k, w, h, c, x, y);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 0.13;
    }
    l.enter = enter(Preset::Draw, 0.75, at);
    l
}

/// Code-barres et numéro de l'affiche, calés à droite de `x`, ou à gauche.
fn code(b: &mut Build, c: Color, x: f32, y: f32, align: Align, at: f32) {
    let (w, n) = (180.0, b.p.scenes.len() + 1);
    let side = if align == Align::Left { 0.5 } else { -0.5 };
    let l = detail(b, ShapeKind::Barcode, w, 54.0, c, x + w * side, y, at);
    if let Kind::Shape(s) = &mut l.kind {
        s.sides = n as u32;
    }
    note(b, &format!("N° {n:02}"), c, x, y + 56.0, align, at + 0.3);
}

fn note(b: &mut Build, s: &str, c: Color, x: f32, y: f32, align: Align, at: f32) {
    let l = b.text(s, MONO, 400, 24.0, c, x, y);
    tune(l, align, 40.0, 0.0);
    l.enter = enter(Preset::Fade, 0.35, at);
}

fn dot(b: &mut Build, c: Color, x: f32, y: f32, size: f32, at: f32) {
    b.shape("Point", ShapeKind::Ellipse, size, size, c, x, y).enter = enter(Preset::Pop, 0.3, at);
}

/// Un trait fin qui file, avec un petit carré à chaque bout.
fn wire(b: &mut Build, c: Color, x: f32, y: f32, len: f32, at: f32) {
    let l = b.shape("Trait fin", ShapeKind::Rect, 2.5, len, c, x, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Down).delay(at));
    for (k, s) in [-1.0, 1.0].into_iter().enumerate() {
        let l = b.shape("Poignée", ShapeKind::Rect, 13.0, 13.0, c, x, y + s * len / 2.0);
        l.enter = enter(Preset::Pop, 0.2, at + 0.45 * k as f32);
    }
}

fn arc(b: &mut Build, c: Color, x: f32, y: f32, r: f32, turn: f32, part: f32, at: f32) {
    let l = b.shape("Arc", ShapeKind::Ring, r * 2.0, r * 2.0, c, x, y);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 1.0 - 3.0 / r;
        s.sweep.keys = vec![key(at as f64, 0.0, Ease::Out), key(at as f64 + 0.8, part, Ease::Smooth)];
    }
    l.rot = turn.into();
}

// ---------------------------------------------------------------- les affiches

/// `stands` : le sujet est entier, posé au pied du rond. Sinon il sort du bas de l'image.
fn on_disc(b: &mut Build, c: &Palette, p: Picture, stands: bool, s: &str) {
    let at = place(b);
    let (tall, foot) = match stands {
        true => (at.r * b.by(2.5, 2.35, 2.3), at.y + at.r * b.by(1.28, 1.1, 1.12)),
        false => (b.by(1270.0, 970.0, 790.0), b.h + 12.0),
    };
    let l = detail(b, ShapeKind::Dotted, at.r * 2.3, at.r * 2.3, c.ink.alpha(150), at.x, at.y, 0.25);
    l.enter = enter(Preset::Draw, 1.1, 0.25);
    let l = b.shape("Rond", ShapeKind::Ellipse, at.r * 2.0, at.r * 2.0, c.main, at.x, at.y);
    l.enter = enter(Preset::Pop, 0.45, 0.0);
    b.hit(Sfx::Pop, 0.4, 0.0);
    let l = cut_out(b, p, tall, at.x, foot);
    l.enter = Some(Motion::new(Preset::Slide, 0.6).amount(2.0));
    l.shadow = soft(70, 16.0, 30.0);
    corner_code(b, c, &at, false);
    wire(b, c.ink, at.x - at.r * b.by(1.15, 1.32, 1.35), at.y + at.r * b.by(0.35, 0.1, 0.0), at.r * 0.8, 0.6);
    dot(b, c.spark, at.x + at.r * 1.05, at.y + at.r * 0.95, 30.0, 0.8);
    phrase(b, s, c.ink, &at);
}

/// En haut à droite, ou en bas à gauche quand le sujet monte jusque-là.
fn corner_code(b: &mut Build, c: &Palette, at: &Place, high: bool) {
    match high || b.a == Aspect::Tall {
        true => code(b, c.ink, b.w - at.tx.min(95.0), at.top.min(200.0) + 45.0, Align::Right, 0.4),
        false => code(b, c.ink, at.tx, b.h - at.tx.min(120.0) - 40.0, Align::Left, 0.4),
    }
}

/// Un mot énorme, coupé par les bords, derrière le sujet et son aplat.
fn behind(b: &mut Build, c: &Palette, word: &str, p: Option<Picture>, s: &str) {
    let mut at = place(b);
    if b.a == Aspect::Wide {
        // Le mot traverse toute l'image : la phrase se met au-dessus.
        at.top = 110.0;
    }
    let (w, h) = (b.w, b.h);
    let size = b.by(560.0, 560.0, 430.0);
    let y = b.by(at.y - 60.0, 730.0, at.y - 30.0);
    let l = b.text(&word.to_uppercase(), FONT, 900, size, c.ink, w * 0.5, y);
    l.name = "Mot géant".into();
    tune(l, Align::Center, -60.0, 0.0);
    l.blur = 5.0.into();
    let (rw, rh) = (at.r * 1.35, at.r * 1.75);
    b.shape("Aplat", ShapeKind::Rect, rw, rh, c.main, at.x, at.y);
    let l = match p {
        Some(p) => cut_out(b, p, b.by(1210.0, 980.0, 775.0), at.x, h + 40.0),
        None => {
            let l = b.photo(2, at.r * 1.7, at.x, at.y + at.r * 0.1);
            if let Kind::Image(i) = &mut l.kind {
                i.look = PhotoLook { tone: PhotoTone::Mono, contrast: 0.22, ..PhotoLook::default() };
            }
            l
        }
    };
    l.shadow = soft(110, 18.0, 36.0);
    detail(b, ShapeKind::Corners, rw + 90.0, rh + 90.0, c.ink, at.x, at.y, 0.15);
    corner_code(b, c, &at, b.a == Aspect::Wide);
    dot(b, c.spark, at.x + rw / 2.0 + 45.0, at.y - rh / 2.0 - 45.0, 34.0, 0.55);
    phrase(b, s, c.ink, &at);
}

fn night(b: &mut Build, c: &Palette, p: Picture, s: &str) {
    let at = place(b);
    b.s.background = Fill::solid(c.night);
    let r = at.r * 0.86;
    let (light, faint) = (WHITE, WHITE.alpha(120));
    arc(b, faint, at.x, at.y, r * 1.22, -60.0, 0.55, 0.1);
    let l = b.image("Photo", picture(p), r * 2.0, r * 2.0, Some(Mount::new(MountStyle::Full)), at.x, at.y);
    round(l, r);
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { tone: PhotoTone::Mono, contrast: 0.3, ..PhotoLook::default() };
    }
    let l = b.shape("Étoile", ShapeKind::Star, r * 0.5, r * 0.5, c.spark, at.x + r * 0.78, at.y - r * 0.78);
    if let Kind::Shape(s) = &mut l.kind {
        (s.sides, s.inner) = (12, 0.45);
    }
    l.enter = enter(Preset::Spin, 0.5, 0.2);
    l.repeat = Some(LoopMotion { speed: 0.08, ..LoopMotion::new(LoopPreset::Spin) });
    wire(b, faint, at.x - r * 1.05, at.y + r * 1.05, r * 0.5, 0.35);
    dot(b, c.spark, at.x + r * 1.1, at.y + r * 0.9, 26.0, 0.6);
    let n = b.p.scenes.len() + 1;
    note(b, &format!("N° {n:02}"), light.alpha(190), at.x + r * 1.2, at.y + r * 1.2, Align::Right, 0.6);
    phrase(b, s, light, &at);
}

/// Le sujet debout sur un cylindre de couleur.
fn stand(b: &mut Build, c: &Palette, p: Picture, s: &str) {
    let at = place(b);
    let (w, top) = (at.r * 1.35, at.y + at.r * b.by(0.72, 0.5, 0.55));
    let (lid, h) = (w * 0.2, b.h - top + 80.0);
    b.shape("Ombre", ShapeKind::Ellipse, w * 2.4, lid * 2.4, c.ink.alpha(26), at.x, top + lid);
    b.shape("Socle", ShapeKind::Rect, w, h, c.main, at.x, top + h / 2.0);
    let l = b.shape("Volume", ShapeKind::Rect, w, h, BLACK, at.x, top + h / 2.0);
    l.fill = Fill::linear(BLACK.alpha(20), BLACK.alpha(150), 0.0);
    b.shape("Dessus", ShapeKind::Ellipse, w, lid, c.main, at.x, top);
    b.shape("Lumière", ShapeKind::Ellipse, w, lid, WHITE.alpha(95), at.x, top);
    b.shape("Ombre du sujet", ShapeKind::Ellipse, w * 0.42, lid * 0.42, BLACK.alpha(110), at.x, top + lid * 0.02).blur = 10.0.into();
    let l = cut_out(b, p, at.r * 1.75, at.x, top + lid * 0.12);
    l.name = "Photo".into();
    detail(b, ShapeKind::Handles, w * 0.98, at.r * 2.0, c.ink, at.x, top - at.r * 0.86, 0.15);
    corner_code(b, c, &at, false);
    dot(b, c.spark, at.x + w * 0.49 + 60.0, top - at.r * 0.3, 30.0, 0.7);
    phrase(b, s, c.ink, &at);
}

/// Un groupe déjà réuni sur la même photo, qui sort du bas de l'image.
fn together(b: &mut Build, c: &Palette, p: Picture, s: &str) {
    let at = place(b);
    let h = b.h;
    let y = b.by(at.y + 90.0, at.y, at.y + 10.0);
    b.shape("Rond", ShapeKind::Ellipse, at.r * 2.0, at.r * 2.0, c.main, at.x, y);
    detail(b, ShapeKind::Dotted, at.r * 2.35, at.r * 2.35, c.ink.alpha(150), at.x, y, 0.1);
    let l = cut_out(b, p, b.by(1160.0, 940.0, 800.0), at.x, h + 12.0);
    l.shadow = soft(80, 10.0, 34.0);
    corner_code(b, c, &at, b.a == Aspect::Square);
    dot(b, c.spark, at.x - at.r * 1.12, y - at.r * 0.7, 30.0, 0.6);
    phrase(b, s, c.ink, &at);
}

/// Le même mot, répété en sourdine derrière le portrait.
fn repeated(b: &mut Build, c: &Palette, word: &str, p: Picture, s: &str) {
    let at = place(b);
    let (w, h) = (b.w, b.h);
    b.s.background = Fill::solid(c.night);
    let (size, rows) = b.by((330.0, 3), (330.0, 3), (240.0, 3));
    for k in 0..rows {
        let y = at.y + (k as f32 - (rows - 1) as f32 / 2.0) * size * 0.92;
        let l = b.text(word, FONT, 800, size, c.spark.alpha(200 - 55 * k as u8), b.by(w * 0.5, at.x, w * 0.5), y);
        l.name = "Mot répété".into();
        tune(l, Align::Center, -45.0, 0.0);
        l.enter = Some(Motion::new(Preset::Blur, 0.45).delay(0.12 * k as f32));
    }
    let l = cut_out(b, p, b.by(1180.0, 900.0, 740.0), at.x, h + 12.0);
    l.shadow = soft(150, 0.0, 60.0);
    detail(b, ShapeKind::Corners, w - b.by(110.0, 120.0, 90.0), h - b.by(260.0, 110.0, 90.0), WHITE.alpha(150), w / 2.0, h / 2.0, 0.1);
    phrase(b, s, WHITE, &at);
}

fn closing(b: &mut Build, c: &Palette, s: &str) {
    let at = place(b);
    let (w, h) = (b.w, b.h);
    let (x, y, r) = (at.x, at.y, at.r * 0.95);
    let l = b.shape("Rond", ShapeKind::Ellipse, r * 2.0, r * 2.0, WHITE, x, y);
    l.shadow = soft(45, 20.0, 60.0);
    let l = detail(b, ShapeKind::Dotted, r * 2.25, r * 2.25, c.spark, x, y, 0.1);
    l.repeat = Some(LoopMotion { speed: 0.02, ..LoopMotion::new(LoopPreset::Spin) });
    let l = b.logo(r * 1.5, x, y);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.5).amount(0.4));
    b.hit(Sfx::Impact, 0.55, 0.0);
    detail(b, ShapeKind::Corners, w - b.by(110.0, 120.0, 90.0), h - b.by(260.0, 110.0, 90.0), c.ink.alpha(170), w / 2.0, h / 2.0, 0.2);
    dot(b, c.spark, x + r * 1.02, y + r * 0.9, 34.0, 0.7);
    phrase(b, s, c.ink, &at);
}
