//! Modèles à poser sur une vidéo où quelqu'un parle. La photo du fond laisse sa place à la vidéo, qui continue
//! dessous avec sa voix ; les textes flottent devant elle et la caméra glisse lentement.
//!
//! Le ton est celui d'une institution : une police à empattements, des capitales espacées, un filet doré, une seule
//! chose à lire à la fois. La personne est presque toujours au milieu et les sous-titres en bas : les textes vont
//! ailleurs. La caméra part de l'image telle qu'elle est et y revient : rien ne saute, ni à l'arrivée ni au départ.

use super::school::DEEP;
use super::*;
use crate::camera::{Pose, focal};

const SERIF: &str = "Playfair Display";
const SANS: &str = "Montserrat";
/// Un doré sourd, pour les filets et l'année seulement.
const GOLD: Color = Color::hex(0xE4BE66);
const SOFT: Color = Color::hex(0xE9EDF7);
/// Profondeur de la vidéo, loin derrière les textes : elle bouge à peine quand ils glissent.
const BACK: f32 = 4.0;
/// La caméra part d'un peu plus loin et revient : c'est ce qui raccorde le modèle au film.
const WIDE: f32 = 0.93;
const REST: Pose = Pose { x: 0.0, y: 0.0, z: 0.0, pan: 0.0, tilt: 0.0, roll: 0.0, zoom: WIDE };

/// Une scène, et la photo que la vidéo remplacera.
fn film(b: &mut Build, name: &str, dur: f64, p: Picture) {
    b.scene(name, dur, Fill::solid(DEEP), TransitionKind::Fade, Dir::Up);
    b.s.transition.dur = 0.5;
    let (w, h) = (b.w, b.h);
    let l = b.print(p, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
    l.name = "Ta vidéo".into();
    b.plane(BACK);
}

/// D'où vient l'ombre qui rend les textes lisibles.
#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    /// Du bas, jusqu'à cette hauteur.
    Below(f32),
}

/// Une ombre bleu nuit qui part d'un bord et s'éteint avant la personne.
fn shade(b: &mut Build, side: Side) {
    let (w, h) = (b.w, b.h);
    let (full, none) = (DEEP.alpha(205), DEEP.alpha(0));
    let (sw, sh, x, y, fill) = match side {
        Side::Left => (w * 0.56, h * 1.02, w * 0.28, h / 2.0, Fill::linear(full, none, 0.0)),
        Side::Right => (w * 0.56, h * 1.02, w * 0.72, h / 2.0, Fill::linear(none, full, 0.0)),
        Side::Below(y) => (w * 1.02, h * 1.02 - y, w / 2.0, (y + h * 1.02) / 2.0, Fill::linear(none, full, 90.0)),
    };
    // Deux dégradés l'un sur l'autre : l'ombre est vite dense sous les textes, et son bord reste doux.
    for _ in 0..2 {
        let l = b.shape("Ombre", ShapeKind::Rect, sw, sh, DEEP, x, y);
        l.fill = fill.clone();
        // Elle tient à l'image, pas au décor : la caméra ne la déplace pas.
        l.still = true;
        l.enter = enter(Preset::Fade, 0.7, 0.0);
    }
    b.plane(0.0);
}

/// Un voile sur toute la vidéo, quand le texte devient le sujet.
fn dim(b: &mut Build, alpha: u8) {
    let l = b.veil(Fill::solid(DEEP.alpha(alpha)));
    l.still = true;
    l.enter = enter(Preset::Fade, 0.8, 0.0);
    b.plane(0.0);
}

/// De petites capitales espacées.
fn small(b: &mut Build, s: &str, size: f32, c: Color, x: f32, y: f32, align: Align, at: f32) {
    let fit = b.w * 0.84;
    let l = b.text(s, SANS, 700, size, c, x, y);
    tune(l, align, 160.0, fit);
    l.shadow = soft(120, 2.0, 14.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.7).delay(at));
}

/// Un titre à empattements, ligne après ligne.
fn title<'a>(b: &'a mut Build, s: &str, size: f32, c: Color, x: f32, y: f32, align: Align, at: f32) -> &'a mut Layer {
    let fit = b.w * 0.84;
    let l = b.text(s, SERIF, 700, size, c, x, y);
    tune(l, align, 0.0, fit);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.16;
    }
    l.shadow = soft(120, 4.0, 30.0);
    l.enter = Some(Motion::new(Preset::Reveal, 1.1).by(Unit::Line, 0.35).delay(at));
    l
}

/// Un filet qui se trace. `x` est son bord gauche.
fn rule<'a>(b: &'a mut Build, c: Color, w: f32, x: f32, y: f32, at: f32) -> &'a mut Layer {
    let l = b.shape("Filet", ShapeKind::Rect, w, 4.0, c, x + w / 2.0, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.8).dir(Dir::Right).delay(at));
    l
}

/// Quelques poussières de lumière, à cette profondeur.
fn dust(b: &mut Build, count: u32, away: f32, seed: u32) {
    let l = b.decor(DecorStyle::Particles, count, Fill::solid(GOLD.alpha(150)));
    if let Kind::Decor(d) = &mut l.kind {
        (d.seed, d.scale, d.speed) = (seed, 0.6, 0.35);
    }
    l.enter = enter(Preset::Fade, 1.2, 0.2);
    b.plane(away);
}

/// La caméra regarde toujours le milieu de la vidéo, mais de côté : ce qui est devant glisse de `slip` pixels.
fn aside(b: &Build, slip: f32, push: f32) -> Pose {
    let far = 1.0 + BACK;
    let x = -slip / (focal(b.w, b.h) * (1.0 - 1.0 / far));
    Pose { x, z: push, pan: (-x / far).atan().to_degrees(), ..Pose::default() }
}

/// Un lent travelling, puis tout s'efface et la vidéo reprend, exactement comme elle était.
fn travel(b: &mut Build, slip: f32) {
    let end = b.s.duration;
    let path = [
        (0.0, REST, Ease::Smooth),
        (1.5, aside(b, slip, 0.0), Ease::Linear),
        (end - 1.1, aside(b, -slip, 0.04), Ease::Smooth),
        (end, REST, Ease::Linear),
    ];
    b.fly(&path, 0.0, &[]);
    leave(b);
}

/// Tout s'efface avant la fin, sauf la vidéo : les textes d'abord, l'ombre ensuite.
fn leave(b: &mut Build) {
    let end = b.s.duration;
    // Un calque sans fin reste jusqu'au bout de la scène.
    for l in b.s.layers.iter_mut().skip(1).filter(|l| l.end <= 0.0) {
        l.end = end;
        l.exit = Some(Motion::new(Preset::Fade, if l.still { 0.5 } else { 0.8 }));
    }
}

/// La question qui ouvre la vidéo, signée par l'université.
pub fn opening(b: &mut Build, _: u32) {
    film(b, "Ouverture", 5.6, Picture::Road);
    shade(b, b.by(Side::Below(600.0), Side::Left, Side::Below(260.0)));
    let (x, y, size, k) = b.by((110.0, 1200.0, 110.0, 1.2), (170.0, 505.0, 90.0, 1.12), (95.0, 650.0, 92.0, 1.0));
    small(b, "MESSAGE DU NOUVEL AN", 28.0 * k, GOLD, x, y - size * 1.75, Align::Left, 0.1);
    b.hit(Sfx::LongWhoosh, 0.22, 0.0);
    b.plane(0.12);
    title(b, "Que ferons-nous\nde 2027\u{a0}?", size, Color::WHITE, x, y, Align::Left, 0.35);
    b.plane(-0.08);
    rule(b, GOLD, 130.0 * k, x, y + size * 1.62, 1.1);
    let (sy, d) = (y + size * 1.62 + 78.0 * k, 78.0 * k);
    b.logo(d, x + d / 2.0, sy).enter = enter(Preset::Fade, 0.8, 1.5);
    b.hit(Sfx::Ding, 0.16, 0.0);
    let fit = b.w * 0.7;
    let l = b.text("Université Adventiste Zurcher", SANS, 500, 28.0 * k, SOFT, x + d + 24.0 * k, sy);
    tune(l, Align::Left, 0.0, fit);
    l.enter = enter(Preset::Fade, 0.8, 1.65);
    b.plane(0.12);
    travel(b, b.by(18.0, 28.0, 14.0));
}

/// L'année qui finit est devant ; la caméra passe au travers, et la nouvelle l'attend derrière.
pub fn change(b: &mut Build, _: u32) {
    film(b, "D'une année à l'autre", 7.2, Picture::Campus);
    dim(b, 175);
    let (w, h) = (b.w, b.h);
    let (x, y, size) = (w / 2.0, h * 0.47, b.by(330.0, 400.0, 310.0));
    let k0 = size / 400.0;
    // Au loin, 2027 est composée comme on la verra en arrivant.
    const FAR: f32 = 1.3;
    const STOP: f32 = 0.95;
    let k = (1.0 + FAR - STOP) / (1.0 + FAR);
    let to = |y: f32| h / 2.0 + (y - h / 2.0) * k;
    dust(b, 26, 2.2, 5);
    let l = title(b, "2027", size * k, GOLD, x, to(y), Align::Center, 0.0);
    // Cachée derrière la première tant qu'on ne l'a pas traversée.
    l.enter = enter(Preset::Fade, 0.9, 2.55);
    // Le souffle du passage, puis l'arrivée.
    b.hit(Sfx::LongWhoosh, 0.3, -0.5);
    b.hit(Sfx::Drop, 0.3, 0.3);
    let rw = 150.0 * k0 * k;
    rule(b, GOLD, rw, x - rw / 2.0, to(y + size * 0.72), 3.7);
    small(b, "L'ANNÉE QUI S'OUVRE", 44.0 * k0.max(0.85) * k, SOFT, x, to(y + size * 0.93), Align::Center, 3.8);
    b.plane(FAR);
    dust(b, 18, 0.5, 17);
    title(b, "2026", size, Color::WHITE, x, y, Align::Center, 0.2);
    b.hit(Sfx::LongWhoosh, 0.2, 0.0);
    small(b, "L'ANNÉE QUI S'ACHÈVE", 44.0 * k0.max(0.85), SOFT, x, y + size * 0.93, Align::Center, 0.7);
    // Une fois traversée, elle n'est plus là : la caméra peut revenir.
    for l in b.s.layers.iter_mut().rev().take(2) {
        l.end = 3.7;
    }
    b.plane(0.0);
    let end = b.s.duration;
    let lift = (y - h / 2.0) / focal(w, h);
    let go = |z: f32| Pose { z, y: lift * (1.0 - (2.0 * z / STOP - 1.0).abs()).max(0.0), ..Pose::default() };
    let path = [
        (0.0, REST, Ease::Smooth),
        (1.9, go(0.03), Ease::In),
        (2.8, go(STOP / 2.0), Ease::Out),
        (4.0, go(STOP), Ease::Linear),
        (end - 1.0, go(STOP + 0.03), Ease::In),
        (end, REST, Ease::Linear),
    ];
    b.fly(&path, 0.0, &[]);
    leave(b);
}

/// Quatre expressions, de part et d'autre de la personne, chacune à sa distance.
pub fn words(b: &mut Build, _: u32) {
    film(b, "Mots clés", 9.0, Picture::Baobabs);
    let size = b.by(68.0, 84.0, 60.0);
    let flat = b.h > b.w * 0.9;
    let (l, r) = b.by((110.0, 575.0), (170.0, 1750.0), (95.0, 565.0));
    let (y0, y1) = b.by((1120.0, 1370.0), (330.0, 610.0), (590.0, 800.0));
    if flat {
        shade(b, Side::Below(y0 - size * 1.1 - b.h * 0.25));
    } else {
        shade(b, Side::Left);
        shade(b, Side::Right);
    }
    let right = if flat { Align::Left } else { Align::Right };
    let list = [
        ("Nos joies", l, y0, Align::Left, 0.18),
        ("Nos peines", r, y0, right, -0.12),
        ("Nos moments\nde gloire", l, y1, Align::Left, -0.12),
        ("Nos moments\nde détresse", r, y1, right, 0.18),
    ];
    for (i, (s, x, y, align, away)) in list.into_iter().enumerate() {
        let at = 0.35 + 1.7 * i as f32;
        let long = 70.0 * size / 78.0;
        let from = if align == Align::Right { x - long } else { x };
        rule(b, GOLD, long, from, y - size * 0.95, at);
        // La première ligne reste à la même distance du filet, qu'il y en ait une ou deux.
        let low = if s.contains('\n') { size * 0.58 } else { 0.0 };
        title(b, s, size, Color::WHITE, x, y + low, align, at + 0.15);
        b.hit(if i == 0 { Sfx::LongWhoosh } else { Sfx::Paper }, 0.16, 0.0);
        b.plane(away);
    }
    travel(b, b.by(18.0, 28.0, 14.0));
}

/// Une courte liste numérotée, à côté de la personne.
pub fn points(b: &mut Build, _: u32) {
    film(b, "Points clés", 8.4, Picture::Library);
    shade(b, b.by(Side::Below(520.0), Side::Right, Side::Below(200.0)));
    let (x, y, w, k) = b.by((110.0, 985.0, 860.0, 1.2), (1110.0, 290.0, 640.0, 1.1), (95.0, 455.0, 870.0, 1.0));
    small(b, "POUR L'ANNÉE 2027", 26.0 * k, GOLD, x, y, Align::Left, 0.15);
    b.hit(Sfx::LongWhoosh, 0.2, 0.0);
    b.plane(0.12);
    title(b, "Nos résolutions", 78.0 * k, Color::WHITE, x, y + 82.0 * k, Align::Left, 0.35);
    b.plane(-0.08);
    for (i, s) in ["Prendre soin de sa santé", "Manger autrement", "Prier davantage"].into_iter().enumerate() {
        let (at, y) = (1.3 + 0.95 * i as f32, y + (196.0 + 92.0 * i as f32) * k);
        rule(b, Color::WHITE.alpha(70), w, x, y - 46.0 * k, at).name = "Séparation".into();
        let l = b.text(&(i + 1).to_string(), SERIF, 700, 44.0 * k, GOLD, x, y);
        tune(l, Align::Left, 0.0, 90.0);
        l.enter = enter(Preset::Fade, 0.6, at + 0.1);
        b.hit(Sfx::Paper, 0.16, 0.0);
        let l = b.text(s, SANS, 500, 38.0 * k, Color::WHITE, x + 62.0 * k, y);
        tune(l, Align::Left, 0.0, w - 70.0 * k);
        l.shadow = soft(110, 2.0, 16.0);
        l.enter = Some(Motion::new(Preset::Reveal, 0.8).delay(at + 0.15));
    }
    b.plane(0.02);
    travel(b, b.by(-18.0, -28.0, -14.0));
}

/// Deux chiffres, l'un sous l'autre, du côté libre de l'image.
pub(super) fn numbers(b: &mut Build, put: impl Fn(&mut Build, usize, f32, f32, f32, Align)) {
    film(b, "Chiffres clés", 6.4, Picture::Church);
    shade(b, b.by(Side::Below(620.0), Side::Right, Side::Below(300.0)));
    let (x, y, step, size) = b.by((110.0, 1000.0, 270.0, 170.0), (1750.0, 330.0, 280.0, 160.0), (95.0, 580.0, 210.0, 130.0));
    let align = b.by(Align::Left, Align::Right, Align::Left);
    for i in 0..2 {
        put(b, i, x, y + step * i as f32, size, align);
        b.plane([0.12, -0.06][i]);
    }
    travel(b, b.by(18.0, -28.0, 14.0));
}

/// Le thème de l'année, tenu par un filet bleu.
pub fn theme(b: &mut Build, _: u32) {
    film(b, "Thème de l'année", 6.6, Picture::Graduate);
    shade(b, b.by(Side::Below(600.0), Side::Left, Side::Below(330.0)));
    let (x, y, size, k) = b.by((110.0, 1290.0, 130.0, 1.2), (170.0, 500.0, 102.0, 1.12), (95.0, 770.0, 100.0, 1.0));
    let (top, low) = (y - size * 1.9, y + size * 1.25);
    let l = b.shape("Filet bleu", ShapeKind::Rect, 8.0, low - top, BLUE, x + 4.0, (top + low) / 2.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.9).dir(Dir::Down).delay(0.1));
    b.hit(Sfx::LongWhoosh, 0.22, 0.0);
    b.plane(0.02);
    let x = x + 48.0 * k;
    small(b, "THÈME DE L'ANNÉE 2026-2027", 27.0 * k, GOLD, x, top + 16.0 * k, Align::Left, 0.4);
    b.plane(0.12);
    title(b, "Un cœur,\nune mission", size, Color::WHITE, x, y, Align::Left, 0.7);
    b.hit(Sfx::Ding, 0.16, 0.5);
    b.plane(-0.08);
    travel(b, b.by(18.0, 28.0, 14.0));
}

/// Une information qui surprend, puis d'où elle vient.
pub fn fact(b: &mut Build, _: u32) {
    film(b, "Le saviez-vous ?", 6.4, Picture::Baobabs);
    shade(b, b.by(Side::Below(620.0), Side::Right, Side::Below(300.0)));
    let (x, y, size, k) = b.by((110.0, 1180.0, 98.0, 1.2), (1190.0, 520.0, 82.0, 1.1), (95.0, 700.0, 80.0, 1.0));
    let d = 78.0 * k;
    let top = y - size * 1.95 - d * 0.75;
    let l = b.shape("Pastille", ShapeKind::Ellipse, d, d, GOLD, x + d / 2.0, top);
    l.enter = enter(Preset::ZoomIn, 0.7, 0.1);
    b.hit(Sfx::Ding, 0.18, 0.0);
    let l = b.text("?", SERIF, 700, d * 0.66, DEEP, x + d / 2.0, top);
    l.enter = enter(Preset::Fade, 0.5, 0.35);
    small(b, "LE SAVIEZ-VOUS\u{a0}?", 30.0 * k, GOLD, x + d * 1.3, top, Align::Left, 0.35);
    b.plane(0.12);
    title(b, "Écris ici un fait\nqui surprend,\nen trois lignes.", size, Color::WHITE, x, y, Align::Left, 0.7);
    b.hit(Sfx::LongWhoosh, 0.2, 0.0);
    b.plane(-0.08);
    let low = y + size * 2.25;
    rule(b, GOLD, 110.0 * k, x, low, 1.6);
    let fit = b.w * b.by(0.8, 0.32, 0.8);
    let l = b.text("Source de l'information", SANS, 500, 28.0 * k, SOFT, x, low + 46.0 * k);
    tune(l, Align::Left, 0.0, fit);
    l.shadow = soft(110, 2.0, 16.0);
    l.enter = enter(Preset::Fade, 0.8, 1.9);
    b.plane(0.05);
    travel(b, b.by(18.0, -28.0, 14.0));
}

/// Une nouvelle partie de la vidéo : son numéro, en grand, et son titre.
pub fn part(b: &mut Build, _: u32) {
    film(b, "Chapitre", 5.0, Picture::Church);
    dim(b, 165);
    let c = b.w / 2.0;
    let (y, big, size, k) = b.by((720.0, 330.0, 112.0, 1.2), (390.0, 270.0, 104.0, 1.1), (380.0, 240.0, 84.0, 1.0));
    dust(b, 18, 1.6, 13);
    let l = title(b, "1", big, GOLD, c, y, Align::Center, 0.0);
    l.enter = Some(Motion::new(Preset::Reveal, 1.1).delay(0.2));
    b.hit(Sfx::LongWhoosh, 0.24, 0.0);
    b.plane(0.35);
    small(b, "PREMIÈRE PARTIE", 30.0 * k, SOFT, c, y + big * 0.78, Align::Center, 0.6);
    rule(b, GOLD, 120.0 * k, c - 60.0 * k, y + big * 0.78 + 56.0 * k, 0.8);
    b.plane(0.12);
    title(b, "Le titre du chapitre", size, Color::WHITE, c, y + big * 0.78 + 56.0 * k + size * 1.05, Align::Center, 0.9);
    b.hit(Sfx::Drop, 0.22, 0.0);
    b.plane(-0.06);
    let end = b.s.duration;
    let path = [(0.0, REST, Ease::Smooth), (1.5, Pose::default(), Ease::Linear), (end - 1.1, Pose { z: 0.05, ..Pose::default() }, Ease::Smooth), (end, REST, Ease::Linear)];
    b.fly(&path, 0.0, &[]);
    leave(b);
}

/// La chaîne et son bouton : la souris arrive, clique, et le bouton change.
pub fn subscribe(b: &mut Build, _: u32) {
    film(b, "Abonne-toi", 6.0, Picture::Campus);
    shade(b, b.by(Side::Below(760.0), Side::Left, Side::Below(380.0)));
    let (x, y, k) = b.by((110.0, 1230.0, 1.1), (150.0, 520.0, 1.0), (95.0, 740.0, 1.0));
    let d = 170.0 * k;
    let l = b.logo(d, x + d / 2.0, y - 60.0 * k);
    l.enter = enter(Preset::ZoomOut, 0.9, 0.1);
    b.hit(Sfx::LongWhoosh, 0.2, 0.0);
    b.plane(0.08);
    let (tx, fit) = (x + d + 34.0 * k, b.w * b.by(0.6, 0.32, 0.6));
    let l = b.text("Zurcher", SERIF, 700, 84.0 * k, Color::WHITE, tx, y - 92.0 * k);
    tune(l, Align::Left, 0.0, fit);
    l.shadow = soft(120, 3.0, 24.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.9).delay(0.35));
    let l = b.text("Université Adventiste", SANS, 500, 34.0 * k, SOFT, tx, y - 22.0 * k);
    tune(l, Align::Left, 0.0, fit);
    l.shadow = soft(120, 2.0, 16.0);
    l.enter = enter(Preset::Fade, 0.8, 0.6);
    b.plane(-0.04);
    // Deux boutons au même endroit : le second remplace le premier au moment du clic.
    const CLICK: f64 = 2.6;
    let (bw, bh, by) = (430.0 * k, 104.0 * k, y + 128.0 * k);
    let bx = x + bw / 2.0;
    for (s, back, ink, from, to) in [("S'abonner", BLUE, Color::WHITE, 0.0, CLICK), ("Abonné, merci\u{a0}!", Color::WHITE, BLUE, CLICK, 0.0)] {
        let l = b.shape("Bouton", ShapeKind::Rect, bw, bh, back, bx, by);
        round(l, bh / 2.0);
        l.shadow = soft(110, 8.0, 26.0);
        (l.start, l.end) = (from, to);
        if from == 0.0 {
            l.enter = Some(Motion::new(Preset::Slide, 0.9).dir(Dir::Up).amount(0.5).delay(0.8));
        }
        let press = |l: &mut Layer| {
            let at = if from == 0.0 { CLICK - 0.12 } else { 0.0 };
            let (a, z) = if from == 0.0 { (1.0, 0.94) } else { (0.94, 1.0) };
            l.scale.keys = vec![key(at, vec2(a, a), Ease::Smooth), key(at + if from == 0.0 { 0.12 } else { 0.45 }, vec2(z, z), Ease::Linear)];
        };
        press(l);
        let l = b.text(s, SANS, 700, 42.0 * k, ink, bx, by);
        tune(l, Align::Center, 0.0, bw * 0.86);
        (l.start, l.end) = (from, to);
        if from == 0.0 {
            l.enter = Some(Motion::new(Preset::Slide, 0.9).dir(Dir::Up).amount(0.5).delay(0.8));
        }
        press(l);
        if from > 0.0 {
            b.hit(Sfx::Click, 0.5, 0.0);
            b.hit(Sfx::Ding, 0.2, 0.15);
        }
    }
    let (cx, cy, r) = (x + bw * 0.8, by + bh * 0.35, 58.0 * k);
    let l = b.shape("Souris", ShapeKind::Arrow, r, r, Color::WHITE, cx, cy);
    l.rot = (-125.0).into();
    l.stroke = Some(Stroke { color: DEEP, width: 3.0 });
    l.shadow = soft(120, 4.0, 14.0);
    l.start = 1.3;
    l.enter = enter(Preset::Fade, 0.4, 0.0);
    l.pos.keys = vec![key(0.0, vec2(cx + 210.0 * k, cy + 150.0 * k), Ease::Glide), key(1.1, vec2(cx, cy), Ease::Linear), key(2.0, vec2(cx, cy), Ease::Glide), key(3.0, vec2(cx + 60.0 * k, cy + 70.0 * k), Ease::Linear)];
    b.plane(0.0);
    travel(b, b.by(10.0, 16.0, 8.0));
}

/// Un verset, mot après mot, pendant que l'image s'assombrit.
pub fn verse(b: &mut Build, _: u32) {
    film(b, "Verset", 11.0, Picture::Fields);
    dim(b, 190);
    dust(b, 22, 1.4, 9);
    let c = b.w / 2.0;
    let (y, size, low) = b.by((850.0, 70.0, 1260.0), (465.0, 68.0, 760.0), (460.0, 54.0, 750.0));
    let s = b.by(
        "« Car Dieu a tant aimé\nle monde qu'il a donné\nson Fils unique, afin que\nquiconque croit en lui\nne périsse point,\nmais qu'il ait\nla vie éternelle. »",
        "« Car Dieu a tant aimé le monde\nqu'il a donné son Fils unique, afin que\nquiconque croit en lui ne périsse point,\nmais qu'il ait la vie éternelle. »",
        "« Car Dieu a tant aimé le monde\nqu'il a donné son Fils unique,\nafin que quiconque croit en lui\nne périsse point, mais qu'il ait\nla vie éternelle. »",
    );
    let l = title(b, s, size, Color::WHITE, c, y, Align::Center, 0.0);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.4;
    }
    l.enter = Some(Motion::new(Preset::Fade, 7.0).by(Unit::Word, 0.9).delay(0.7));
    b.hit(Sfx::LongWhoosh, 0.16, 0.0);
    b.plane(0.0);
    let k = b.by(1.2, 1.15, 1.0);
    rule(b, GOLD, 110.0 * k, c - 55.0 * k, low, 1.0);
    small(b, "JEAN 3.16", 32.0 * k, GOLD, c, low + 58.0 * k, Align::Center, 1.2);
    b.plane(0.12);
    dust(b, 8, -0.35, 21);
    let end = b.s.duration;
    let path = [(0.0, REST, Ease::Smooth), (2.0, Pose::default(), Ease::Linear), (end - 1.2, Pose { z: 0.05, ..Pose::default() }, Ease::Smooth), (end, REST, Ease::Linear)];
    b.fly(&path, 0.0, &[]);
    leave(b);
}

/// La carte de vœux qui ferme la vidéo.
pub fn wishes(b: &mut Build, _: u32) {
    film(b, "Vœux", 7.0, Picture::Church);
    dim(b, 205);
    dust(b, 34, 2.4, 3);
    let c = b.w / 2.0;
    let (ly, d, ty, size, yy, big, end_y) =
        b.by((480.0, 210.0, 790.0, 100.0, 1080.0, 330.0, 1390.0), (205.0, 160.0, 400.0, 92.0, 625.0, 280.0, 885.0), (175.0, 140.0, 355.0, 70.0, 560.0, 240.0, 785.0));
    let year = title(b, "2027", big, GOLD, c, yy, Align::Center, 0.9);
    year.enter = enter(Preset::Fade, 1.2, 0.9);
    year.shine = Some(Shine { color: Color::WHITE.alpha(150), delay: 2.4, sweep: 1.4, every: 30.0, ..Shine::default() });
    b.hit(Sfx::Drop, 0.3, 0.2);
    b.plane(0.25);
    dust(b, 16, 0.6, 11);
    b.logo(d, c, ly).enter = enter(Preset::Fade, 0.9, 0.2);
    b.hit(Sfx::LongWhoosh, 0.2, 0.0);
    let s = b.by("Bonne et heureuse\nannée", "Bonne et heureuse année", "Bonne et heureuse année");
    title(b, s, size, Color::WHITE, c, ty, Align::Center, 0.45);
    b.plane(0.0);
    let k = b.by(1.2, 1.15, 1.0);
    rule(b, GOLD, 130.0 * k, c - 65.0 * k, end_y - 62.0 * k, 1.9);
    small(b, "UNIVERSITÉ ADVENTISTE ZURCHER", 30.0 * k, SOFT, c, end_y, Align::Center, 2.0);
    b.hit(Sfx::Ding, 0.18, 0.0);
    b.plane(0.08);
    dust(b, 8, -0.35, 23);
    let end = b.s.duration;
    let path = [
        (0.0, Pose { zoom: 1.0, ..REST }, Ease::Smooth),
        (2.6, Pose { z: 0.07, ..Pose::default() }, Ease::Linear),
        (end - 0.1, Pose { z: 0.12, ..Pose::default() }, Ease::Linear),
    ];
    b.fly(&path, 0.0, &[]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::filmed::tests::shown;

    /// Pendant que la caméra glisse, chaque texte garde une marge au bord, et laisse le bas aux sous-titres.
    #[test]
    fn the_texts_keep_a_margin_and_leave_room_for_captions() {
        let mut out = Vec::new();
        for (t, a) in ALL.iter().filter(|t| t.group == ON_FILM).flat_map(|t| Aspect::ALL.map(|a| (t, a.0))) {
            let p = (t.build)(a);
            let (w, h) = (p.width as f32, p.height as f32);
            let low = if a == Aspect::Tall { h * 0.785 } else { h * 0.9 };
            let s = &p.scenes[0];
            for l in s.layers.iter().filter(|l| matches!(l.kind, Kind::Text(_))) {
                // La première année est traversée : elle sort de l'image exprès.
                let past = l.end < s.duration - 1e-6;
                let last = if past { 1.9 } else { s.duration };
                let from = if t.name == "D'une année à l'autre" && !past { 4.0 } else { 0.5f64.max(l.enter.as_ref().map_or(0.0, |m| m.delay as f64)) };
                for i in 0..=12 {
                    let at = from + (last - from) * i as f64 / 12.0;
                    let b = shown(&p, s, l, at);
                    let worst = (w * 0.045 - b.x0).max(b.x1 - w * 0.955).max(b.y1 - low);
                    if worst > 0.0 {
                        out.push(format!("{} {a:?} « {} » dépasse de {worst:.0} à {at:.1} s", t.name, l.name));
                        break;
                    }
                }
            }
        }
        assert!(out.is_empty(), "\n{}", out.join("\n"));
    }
}
