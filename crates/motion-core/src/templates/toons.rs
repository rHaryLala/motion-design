//! Petites histoires en dessin animé : des personnages, une bulle, un lieu. Tout se change ensuite dans leurs réglages.

use super::*;
use crate::toon::{self, Act, Beat, Feel, Mood, ToonProps};

const DARK: Color = Color::hex(0x17131C);
const YELLOW: Color = Color::hex(0xFFD21F);
const SKY: Color = Color::hex(0x4FA3DD);

fn place(b: &mut Build, name: &str, style: DecorStyle, dur: f64, dir: Dir) {
    b.scene(name, dur, Fill::solid(SKY), TransitionKind::Glide, dir);
    b.s.transition.dur = 0.55;
    b.p.grain = 0.0;
    b.decor(style, 1, Fill::solid(BLUE)).still = true;
}

/// Quelqu'un debout à `x`, à la taille `k`. `acts` : ce qu'il fait, et vers la gauche ou non.
fn someone<'b>(b: &'b mut Build, who: &str, x: f32, k: f32, acts: &[(f32, Act, bool)], moods: &[(f32, Mood)]) -> &'b mut ToonProps {
    let (name, looks, main) = toon::people().into_iter().find(|p| p.0 == who).unwrap();
    let ground = b.h * b.by(0.8, 0.93, 0.9);
    let mut t = ToonProps::new(looks, b.p.next_id as u32);
    t.acts = acts.iter().map(|a| Beat::new(a.0, a.1, a.2)).collect();
    t.moods = moods.iter().map(|m| Feel { at: m.0, mood: m.1 }).collect();
    let l = b.add(name, Kind::Toon(Box::new(t)), x, ground - 410.0 * k);
    l.fill = Fill::solid(main);
    l.scale = vec2(k, k).into();
    let Kind::Toon(t) = &mut l.kind else { unreachable!() };
    t
}

/// Une bulle, de `at` à `until`, ou jusqu'à la fin de la scène pour 0. `to` : où pointe sa queue, de -1 à 1.
fn says(b: &mut Build, s: &str, at: f64, until: f64, x: f32, y: f32, to: f32) {
    let size = b.by(62.0, 54.0, 50.0);
    let long = s.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f32;
    let (w, h) = ((long * 0.56 + 1.9) * size, (s.lines().count() as f32 * 1.2 + 1.5) * size * 1.23);
    let out = (until > 0.0).then(|| Motion::new(Preset::Pop, 0.22));
    let l = b.shape("Bulle", ShapeKind::Bubble, w, h, Color::WHITE, x, y);
    if let Kind::Shape(p) = &mut l.kind {
        p.slant = to;
    }
    l.stroke = Some(Stroke { color: DARK, width: size * 0.12 });
    (l.start, l.end, l.exit) = (at, until, out);
    l.enter = enter(Preset::Pop, 0.35, 0.0);
    b.hit(Sfx::Pop, 0.5, 0.0);
    let l = b.text(s, "Inter Tight", 700, size, DARK, x, y - h * 0.095);
    tune(l, Align::Center, -10.0, w * 0.86);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 1.2;
    }
    (l.start, l.end, l.exit) = (at, until, out);
    l.enter = enter(Preset::Pop, 0.35, 0.06);
}

/// Le titre sur sa bande jaune, en haut de l'image.
fn strip(b: &mut Build, s: &str) {
    let (x, y, w) = (b.w / 2.0, b.h * b.by(0.135, 0.1, 0.095), b.w * b.by(0.88, 0.62, 0.88));
    let size = b.by(64.0, 58.0, 54.0);
    let l = b.shape("Bandeau", ShapeKind::Rect, w, size * 2.0, YELLOW, x, y);
    round(l, size * 0.28);
    l.stroke = Some(Stroke { color: DARK, width: size * 0.1 });
    l.enter = Some(Motion::new(Preset::Slide, 0.5).dir(Dir::Down).delay(0.1));
    let l = b.text(s, "Inter Tight", 800, size, DARK, x, y);
    tune(l, Align::Center, -14.0, w * 0.8);
    l.enter = Some(Motion::new(Preset::Slide, 0.5).dir(Dir::Down).delay(0.14));
}

// ---------------------------------------------------------------- un nouvel ami

pub fn alone(b: &mut Build, _: u32) {
    place(b, "Tout seul", DecorStyle::Campus, 4.0, Dir::Left);
    let (x, k) = (b.w * b.by(0.5, 0.62, 0.56), b.by(1.22, 0.8, 0.84));
    someone(b, "Wei", x, k, &[(0.0, Act::Rest, true), (1.9, Act::Shrug, true)], &[(0.0, Mood::Sad)]).talks = vec![[1.0, 3.2]];
    strip(b, "Premier jour à l'université");
    let (x, y) = b.by((540.0, 520.0), (790.0, 330.0), (380.0, 275.0));
    says(b, "Je ne connais\npersonne ici…", 0.9, 0.0, x, y, b.by(0.05, 0.7, 0.55));
}

pub fn hello(b: &mut Build, _: u32) {
    place(b, "La rencontre", DecorStyle::Campus, 5.4, Dir::Left);
    let k = b.by(1.02, 0.8, 0.8);
    let (from, x) = b.by((-330.0, 810.0), (60.0, 1330.0), (-190.0, 820.0));
    // Il arrive en marchant, s'arrête devant lui et lui fait signe.
    let walk = &[(0.0, Act::Walk, false), (1.7, Act::Wave, false), (3.4, Act::Point, false)];
    someone(b, "Hery", from, k, walk, &[(0.0, Mood::Happy)]).talks = vec![[1.9, 3.7]];
    someone(b, "Wei", x, k, &[(0.0, Act::Rest, true), (3.8, Act::Yes, true)], &[(0.0, Mood::Sad), (1.9, Mood::Surprised), (3.0, Mood::Happy)]).talks = vec![[4.0, 5.0]];
    strip(b, "Quelqu'un s'approche");
    let (x, y) = b.by((470.0, 520.0), (900.0, 300.0), (500.0, 272.0));
    says(b, "Salut ! Tu viens\navec nous ?", 1.8, 3.8, x, y, b.by(-0.4, -0.5, -0.5));
    let (x, y) = b.by((690.0, 520.0), (1010.0, 330.0), (580.0, 270.0));
    says(b, "Avec plaisir !", 3.95, 0.0, x, y, b.by(0.4, 0.5, 0.5));
}

pub fn friends(b: &mut Build, _: u32) {
    place(b, "Ensemble", DecorStyle::Street, 3.6, Dir::Left);
    let k = b.by(0.84, 0.86, 0.72);
    let xs = b.by([190.0, 540.0, 890.0], [520.0, 960.0, 1400.0], [200.0, 540.0, 880.0]);
    someone(b, "Hery", xs[0], k, &[(0.0, Act::Cheer, false)], &[(0.0, Mood::Happy)]);
    someone(b, "Wei", xs[1], k, &[(0.0, Act::Jump, false)], &[(0.0, Mood::Laugh)]);
    someone(b, "Soa", xs[2], k, &[(0.0, Act::Clap, true)], &[(0.0, Mood::Happy)]);
    strip(b, "Un sourire peut tout changer");
    b.hit(Sfx::Ding, 0.5, 0.3);
}

// ---------------------------------------------------------------- question en classe

pub fn asks(b: &mut Build, _: u32) {
    place(b, "La question", DecorStyle::Classroom, 4.6, Dir::Left);
    let k = b.by(1.0, 0.8, 0.8);
    let xs = b.by([300.0, 800.0], [620.0, 1330.0], [290.0, 800.0]);
    someone(b, "Rivo", xs[0], k, &[(0.0, Act::Explain, false)], &[(0.0, Mood::Calm)]).talks = vec![[0.6, 2.8]];
    someone(b, "Soa", xs[1], k, &[(0.0, Act::Rest, true), (1.4, Act::Think, true), (3.0, Act::Cheer, true)], &[(0.0, Mood::Calm), (3.0, Mood::Happy)]).talks = vec![[3.1, 4.2]];
    strip(b, "La question du jour");
    let (x, y) = b.by((430.0, 530.0), (900.0, 320.0), (470.0, 265.0));
    says(b, "Quelle est\nta question ?", 0.6, 2.95, x, y, b.by(-0.3, -0.5, -0.4));
    let (x, y) = b.by((660.0, 530.0), (1000.0, 330.0), (560.0, 270.0));
    says(b, "Moi, je sais !", 3.1, 0.0, x, y, b.by(0.35, 0.5, 0.4));
}

pub fn answers(b: &mut Build, _: u32) {
    place(b, "La réponse", DecorStyle::Classroom, 4.2, Dir::Left);
    let (x, k) = (b.w * b.by(0.5, 0.3, 0.3), b.by(1.15, 0.8, 0.8));
    someone(b, "Soa", x, k, &[(0.0, Act::Explain, false), (2.6, Act::Clap, false)], &[(0.0, Mood::Happy), (2.6, Mood::Laugh)]).talks = vec![[0.4, 2.5]];
    strip(b, "La réponse");
    let (x, y) = b.by((540.0, 520.0), (1060.0, 410.0), (640.0, 300.0));
    says(b, "Écris ici la réponse,\nen deux lignes.", 0.4, 0.0, x, y, b.by(0.0, -0.8, -0.6));
}

// ---------------------------------------------------------------- invitation

pub fn invites(b: &mut Build, _: u32) {
    place(b, "Au village", DecorStyle::Village, 4.8, Dir::Left);
    let k = b.by(1.05, 0.82, 0.8);
    let (from, x) = b.by((-330.0, 810.0), (60.0, 1340.0), (-190.0, 820.0));
    someone(b, "Lalaina", from, k, &[(0.0, Act::Run, false), (1.15, Act::Wave, false)], &[(0.0, Mood::Happy)]).talks = vec![[1.3, 2.9]];
    someone(b, "Nenibe", x, k, &[(0.0, Act::Rest, true), (3.1, Act::Yes, true)], &[(0.0, Mood::Calm), (1.4, Mood::Happy)]).talks = vec![[3.2, 4.4]];
    strip(b, "Samedi, on y va ensemble");
    let (x, y) = b.by((470.0, 620.0), (920.0, 360.0), (490.0, 285.0));
    says(b, "Tu viens au culte\nsamedi ?", 1.3, 3.05, x, y, b.by(-0.3, -0.5, -0.45));
    let (x, y) = b.by((620.0, 540.0), (1040.0, 340.0), (560.0, 270.0));
    says(b, "Bien sûr !", 3.2, 0.0, x, y, b.by(0.4, 0.6, 0.6));
}

pub fn church(b: &mut Build, _: u32) {
    place(b, "À l'église", DecorStyle::Church, 4.6, Dir::Left);
    let (x, k) = (b.w * b.by(0.5, 0.3, 0.3), b.by(1.15, 0.8, 0.8));
    someone(b, "Pasteur", x, k, &[(0.0, Act::Wave, false), (1.9, Act::Explain, false)], &[(0.0, Mood::Happy)]).talks = vec![[0.5, 3.2]];
    strip(b, "Tu es le bienvenu");
    let (x, y) = b.by((540.0, 520.0), (1060.0, 410.0), (640.0, 300.0));
    says(b, "Samedi à 9 h,\nà l'église du campus", 0.5, 0.0, x, y, b.by(0.0, -0.8, -0.6));
}
