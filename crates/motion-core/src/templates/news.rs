//! Trois ouvertures de journal : des plans sombres semés de croix, un mur d'images que la caméra parcourt, et des
//! photos sur papier clair traversées par des lettres géantes. Les rubriques et le titre sont à remplacer par les tiens.

use super::school::{BIG, BOLD, duo, glide, letters, mono, slide};
use super::*;
use crate::camera::{Make, Move, Pose};
use crate::scene::{FOCAL, content_area};

const COLD: Color = Color::hex(0x07061A);
const PALE: Color = Color::hex(0xDDDBEC);
const NEWS: Color = Color::hex(0xDA0F1E);
const WHITE: Color = Color::WHITE;

/// Une croix (`turn` = 0) ou un plus (45), d'épaisseur `thin`.
#[allow(clippy::too_many_arguments)]
fn cross(b: &mut Build, c: Color, size: f32, thin: f32, turn: f32, x: f32, y: f32, at: f32) {
    let l = b.shape(if turn == 0.0 { "Croix" } else { "Plus" }, ShapeKind::Cross, size, size, c, x, y);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = thin;
    }
    l.rot = turn.into();
    l.enter = Some(Motion::new(Preset::ZoomIn, 0.6).delay(at));
}

/// Un semis régulier de petits plus, qui s'allume de gauche à droite.
fn field(b: &mut Build, cols: usize, rows: usize, size: f32, x: f32, y: f32, at: f32) {
    let line = vec!["+"; cols].join(" ");
    let l = b.text(&vec![line; rows].join("\n"), BOLD, 300, size, WHITE.alpha(200), x, y);
    tune(l, Align::Center, 900.0, 0.0);
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = 2.55;
    }
    l.name = "Semis de plus".into();
    l.enter = Some(Motion::new(Preset::Fade, 0.9).by(Unit::Letter, 0.7).delay(at));
}

/// Deux mots sur une ligne, centrés ensemble : le premier d'une couleur, le second de l'autre. Rend le premier.
#[allow(clippy::too_many_arguments)]
fn duet(b: &mut Build, (font, weight, tracking): (&str, u16, f32), (one, two): (&str, &str), (c1, c2): (Color, Color), size: f32, x: f32, y: f32, fit: f32, at: f32) -> u64 {
    let wide = |l: &Layer| content_area(l, 0.0).w();
    let put = |b: &mut Build, s: &str, c: Color, size: f32, late: f32| {
        let l = b.text(s, font, weight, size, c, x, y);
        tune(l, Align::Center, tracking, 0.0);
        l.shadow = soft(150, 5.0, 26.0);
        l.enter = letters(Preset::Reveal, 0.6, at + late);
        (b.s.layers.len() - 1, l_id(b))
    };
    let (i, first) = put(b, one, c1, size, 0.0);
    let (j, _) = put(b, two, c2, size, 0.18);
    let gap = size * 0.2;
    let all = wide(&b.s.layers[i]) + gap + wide(&b.s.layers[j]);
    let k = (fit / all).min(1.0);
    for n in [i, j] {
        if let Kind::Text(t) = &mut b.s.layers[n].kind {
            t.size = size * k;
        }
    }
    let (w1, w2) = (wide(&b.s.layers[i]), wide(&b.s.layers[j]));
    let left = x - (w1 + gap * k + w2) / 2.0;
    b.s.layers[i].pos = vec2(left + w1 / 2.0, y).into();
    b.s.layers[j].pos = vec2(left + w1 + gap * k + w2 / 2.0, y).into();
    first
}

/// Ce qu'on y écrira sera aussi en capitales.
fn caps(l: &mut Layer) {
    if let Kind::Text(t) = &mut l.kind {
        t.caps = true;
    }
}

fn l_id(b: &Build) -> u64 {
    b.s.layers.last().unwrap().id
}

// ---------------------------------------------------------------- intro journal

const SHOTS: [(&str, &str, Picture, Dir); 4] = [
    ("VIE", "ÉTUDIANTE", Picture::Class, Dir::Left),
    ("CULTURE", "ET FOI", Picture::Church, Dir::Up),
    ("SPORT", "UNIVERSITAIRE", Picture::Sport, Dir::Left),
    ("NOTRE", "CAMPUS", Picture::Road, Dir::Down),
];

/// Photo froide sur toute l'image, et l'ombre qui garde le titre lisible.
fn cold(b: &mut Build, p: Picture) {
    let l = b.backdrop(p, 1.1, 1.02);
    duo(l, COLD, PALE, 0.35);
    b.veil(Fill::radial(COLD.alpha(85), COLD.alpha(190)));
    b.plane(1.4);
}

/// Une rubrique : deux mots sur une photo, au milieu de croix qui flottent plus près de nous.
pub fn shot(b: &mut Build, i: u32) {
    let (w, h) = (b.w, b.h);
    let n = i as usize % SHOTS.len();
    let (one, two, photo, dir) = SHOTS[n];
    b.scene(&format!("{one} {two}"), 1.75, Fill::solid(COLD), TransitionKind::Glide, dir);
    b.s.transition.dur = 0.45;
    let end = b.s.duration;
    if i == 0 {
        b.series("Rubriques", Share::Words, None);
    }
    cold(b, photo);
    let photo = b.s.layers[0].id;
    let u = w.min(h) / 1080.0;
    // Le décor change de côté d'un plan à l'autre.
    let (sx, sy) = ([1.0, -1.0, 1.0, -1.0][n], [-1.0, 1.0, 1.0, -1.0][n]);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (dx, dy) = b.by((225.0, 560.0), (600.0, 350.0), (225.0, 340.0));
    field(b, 6, 4, 44.0 * u, cx - sx * dx, cy + sy * dy, 0.0);
    glide(b.s.layers.last_mut().unwrap(), end, sx * 40.0, 0.0);
    b.plane(-0.12);
    cross(b, WHITE, 190.0 * u, 0.022, 0.0, cx + sx * dx * 1.05, cy - sy * dy * 0.75, 0.15);
    b.hit(Sfx::Click, 0.2, 0.0);
    b.plane(-0.26);
    let spots = [(-1.18, -0.5, 45.0, 44.0), (0.55, 0.95, 0.0, 34.0), (1.15, 0.55, 45.0, 34.0), (-0.45, -0.95, 0.0, 26.0)];
    for (k, (x, y, turn, size)) in spots.into_iter().enumerate() {
        cross(b, WHITE, size * u, 0.09, turn, cx + sx * dx * x, cy + sy * dy * y, 0.1 + 0.07 * k as f32);
        glide(b.s.layers.last_mut().unwrap(), end, -sx * 50.0, 24.0 * sy);
    }
    let l = b.shape("Carré", ShapeKind::Rect, 26.0 * u, 26.0 * u, NEWS, cx - sx * dx * 1.2, cy - sy * dy * 0.95);
    l.enter = enter(Preset::Pop, 0.5, 0.25);
    b.plane(-0.34);
    if n % 2 == 1 || b.a != Aspect::Wide {
        // Un plan sur deux empile les mots : fin au-dessus, plein et rouge en dessous.
        let size = b.by(210.0, 200.0, 180.0);
        let l = b.text(one, "Oswald", 300, size * 0.86, WHITE, cx, cy - size * 0.55);
        tune(l, Align::Center, 160.0, w * 0.84);
        l.shadow = soft(150, 5.0, 26.0);
        l.enter = letters(Preset::Reveal, 0.6, 0.05);
        b.hit(Sfx::Impact, 0.4, 0.0);
        let l = b.text(two, BIG, 400, size, NEWS, cx, cy + size * 0.5);
        tune(l, Align::Center, 150.0, w * 0.84);
        l.shadow = soft(150, 5.0, 26.0);
        l.enter = letters(Preset::Reveal, 0.6, 0.22);
    } else {
        duet(b, (BIG, 400, 0.0), (one, two), (WHITE, NEWS), 270.0, cx, cy, w * 0.88, 0.05);
        b.hit(Sfx::Impact, 0.4, 0.0);
    }
    b.plane(-0.05);
    let two = b.s.layers.len();
    let texts: Vec<u64> = b.s.layers[two - 2..].iter_mut().map(|l| (caps(l), l.id).1).collect();
    let beside = n % 2 == 0 && b.a == Aspect::Wide;
    let sizes = if beside { [270.0; 2] } else { [b.by(210.0, 200.0, 180.0) * 0.86, b.by(210.0, 200.0, 180.0)] };
    let half = w * if beside { 0.44 } else { 0.42 };
    let zone = [cx - half, cy - b.by(420.0, 310.0, 310.0), cx + half, cy + b.by(420.0, 310.0, 310.0)];
    b.screen(&[(texts[0], sizes[0]), (texts[1], sizes[1])], Screen { zone, look: i, middle: true, beside, photo: Some(photo), ..Screen::default() });
    let kind = if n % 2 == 0 { Move::Forward } else { Move::Slide };
    b.film(Make { force: b.by(0.14, 0.2, 0.16), ..Make::new(kind) }, 0.0, &[]);
    b.cut(Sfx::Whoosh, 0.35);
}

/// Le titre du journal, sur le campus vu du ciel.
pub fn masthead(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Le titre", 4.2, Fill::solid(COLD), TransitionKind::Glide, Dir::Up);
    b.s.transition.dur = 0.5;
    let end = b.s.duration;
    cold(b, Picture::Campus);
    let u = w.min(h) / 1080.0;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (dx, dy) = b.by((225.0, 680.0), (690.0, 360.0), (225.0, 410.0));
    let (cols, rows) = b.by((6, 4), (5, 3), (6, 2));
    field(b, cols, rows, 44.0 * u, cx - dx, cy - dy, 0.1);
    glide(b.s.layers.last_mut().unwrap(), end, 60.0, 0.0);
    if b.a != Aspect::Square {
        // En carré, elles tomberaient sur le sous-titre.
        field(b, cols, rows, 44.0 * u, cx + dx, cy + dy, 0.3);
    }
    glide(b.s.layers.last_mut().unwrap(), end, -60.0, 0.0);
    b.plane(-0.12);
    cross(b, WHITE, 170.0 * u, 0.022, 0.0, cx + dx * 0.95, cy - dy * 0.9, 0.3);
    cross(b, WHITE, 44.0 * u, 0.09, 45.0, cx - dx * 1.1, cy + dy * 0.82, 0.4);
    cross(b, WHITE, 34.0 * u, 0.09, 0.0, cx - dx * 0.5, cy + dy, 0.5);
    let l = b.shape("Carré", ShapeKind::Rect, 28.0 * u, 28.0 * u, NEWS, cx + dx * 1.25, cy - dy * 0.62);
    l.enter = enter(Preset::Pop, 0.5, 0.5);
    b.plane(-0.3);
    let (size, under) = b.by((460.0, 290.0), (430.0, 270.0), (360.0, 235.0));
    let on = if b.a == Aspect::Wide {
        duet(b, (BIG, 400, 0.0), ("UAZ", "INFOS"), (WHITE, NEWS), size, cx, cy - 40.0, w * 0.86, 0.15)
    } else {
        let l = b.text("UAZ", BIG, 400, size, WHITE, cx, cy - size * 0.46);
        tune(l, Align::Center, 0.0, w * 0.88);
        l.shadow = soft(150, 5.0, 26.0);
        l.enter = letters(Preset::Reveal, 0.7, 0.15);
        let on = l.id;
        let l = b.text("INFOS", BIG, 400, size, NEWS, cx, cy + size * 0.42);
        tune(l, Align::Center, 0.0, w * 0.88);
        l.shadow = soft(150, 5.0, 26.0);
        l.enter = letters(Preset::Reveal, 0.7, 0.35);
        on
    };
    b.hit(Sfx::Impact, 0.6, 0.0);
    let y = cy + under * if b.a == Aspect::Wide { 0.86 } else { 1.62 };
    let l = b.shape("Filet", ShapeKind::Rect, 220.0 * u, 8.0 * u, NEWS, cx, y - 62.0 * u);
    l.enter = slide(Preset::Wipe, 0.7, Dir::Right, 0.7);
    let l = b.text("L'ESSENTIEL DE LA SEMAINE", BOLD, 600, 42.0 * u, WHITE, cx, y);
    tune(l, Align::Center, 260.0, w * 0.84);
    l.enter = Some(Motion::new(Preset::Tracking, 1.0).delay(0.8));
    b.plane(-0.05);
    b.film(Make { force: b.by(0.12, 0.18, 0.14), ..Make::new(Move::Forward) }, 0.0, &[(0.0, on)]);
}

// ---------------------------------------------------------------- mosaïque info

/// Les neuf cases, de gauche à droite et de haut en bas : la photo, son cadrage en hauteur, et si elle est rouge.
const CELLS: [(Picture, f32, bool); 9] = [
    (Picture::Library, 0.0, true),
    (Picture::Class, 0.2, false),
    (Picture::FaceB, -0.7, true),
    (Picture::Church, -0.2, false),
    (Picture::Campus, 0.0, false),
    (Picture::Sport, 0.0, false),
    (Picture::Road, 0.0, false),
    (Picture::Gate, 0.9, true),
    (Picture::Graduate, -0.5, false),
];
/// Les cases où la caméra s'arrête, et leur rubrique.
const STOPS: [(usize, &str, &str); 4] = [(0, "ÉTUDES", "ET SAVOIR"), (5, "SPORT", "ET ÉQUIPE"), (7, "VIE", "DU CAMPUS"), (3, "FOI", "ET SERVICE")];
/// Durée d'un arrêt et d'un trajet, puis du grand recul.
const REST: f64 = 0.95;
const TRIP: f64 = 0.7;
const BACK: f64 = 1.2;

/// La caméra passe d'une case à l'autre, puis recule : toutes les photos forment le mur du titre.
pub fn mosaic(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    let far = STOPS.len() as f64 * (REST + TRIP) - TRIP;
    let land = far + BACK;
    b.scene("Le mur du journal", land + 3.4, Fill::solid(Color::hex(0x0B0A0C)), TransitionKind::Panel, Dir::Left);
    let end = b.s.duration;
    let (tw, th) = (w / 3.0, h / 3.0);
    let spot = |k: usize| (tw * (k % 3) as f32 + tw / 2.0, th * (k / 3) as f32 + th / 2.0);
    for (k, (p, my, red)) in CELLS.into_iter().enumerate() {
        let (x, y) = spot(k);
        let l = b.print(p, Mount { y: my, ..Mount::new(MountStyle::Full) }, tw + 1.0, th + 1.0, x, y);
        l.name = format!("Photo {}", k + 1);
        if red {
            duo(l, Color::hex(0x16020A), NEWS, 0.45);
        } else {
            mono(l, 0.35);
        }
    }
    let l = b.decor(DecorStyle::Diamonds, b.by(8, 14, 8), Fill::solid(WHITE.alpha(62)));
    l.blend = Blend::Screen;
    // Chaque rubrique s'écrit quand la caméra arrive sur sa case, et s'efface pendant le recul.
    let (size, u) = (tw.min(th * 1.1) * 0.27, w.min(h) / 1080.0);
    let gone = far + 0.1;
    for (n, (k, one, two)) in STOPS.into_iter().enumerate() {
        let (x, y) = spot(k);
        let at = (n as f64 * (REST + TRIP) - if n == 0 { 0.0 } else { 0.3 }).max(0.0);
        let first = b.s.layers.len();
        let l = b.shape("Ombre", ShapeKind::Rect, tw + 1.0, th + 1.0, Color::BLACK, x, y);
        l.fill = Fill::radial(Color::BLACK.alpha(150), Color::BLACK.alpha(40));
        l.enter = enter(Preset::Fade, 0.5, 0.0);
        let c2 = if CELLS[k].2 { WHITE } else { NEWS };
        let l = b.text(one, "Inter Tight", 900, size, WHITE, x, y - size * 0.48);
        tune(l, Align::Center, -20.0, tw * 0.84);
        l.shadow = soft(150, 2.0, 10.0);
        l.enter = letters(Preset::Reveal, 0.55, 0.0);
        b.hit(Sfx::Punch, 0.35, 0.0);
        let l = b.text(two, "Inter Tight", 900, size * 0.74, c2, x, y + size * 0.48);
        tune(l, Align::Center, -10.0, tw * 0.84);
        l.shadow = soft(150, 2.0, 10.0);
        l.enter = letters(Preset::Reveal, 0.55, 0.15);
        cross(b, WHITE, 26.0 * u, 0.2, 45.0, x - tw * 0.38, y - th * 0.36, 0.2);
        cross(b, WHITE, 16.0 * u, 0.2, 45.0, x + tw * 0.4, y + th * 0.3, 0.3);
        for l in &mut b.s.layers[first..] {
            (l.start, l.end) = (at, gone + 0.5);
            l.exit = Some(Motion::new(Preset::Fade, 0.5));
        }
    }
    // Le mur entier : une ombre sur la rangée du milieu, puis le titre.
    let l = b.shape("Voile", ShapeKind::Rect, w * 1.02, h * 1.02, Color::BLACK, w / 2.0, h / 2.0);
    l.fill = Fill::radial(Color::BLACK.alpha(175), Color::BLACK.alpha(70));
    l.start = far + 0.4;
    l.enter = enter(Preset::Fade, 0.8, 0.0);
    b.plane(0.0);
    let marks = b.by([(150.0, 260.0), (930.0, 520.0), (820.0, 1640.0)], [(180.0, 250.0), (1690.0, 150.0), (1360.0, 930.0)], [(120.0, 200.0), (960.0, 330.0), (760.0, 940.0)]);
    for (k, (x, y)) in marks.into_iter().enumerate() {
        cross(b, WHITE, 76.0 * u, 0.17, 45.0, x, y, 0.12 * k as f32);
        let l = b.s.layers.last_mut().unwrap();
        l.start = land - 0.5;
        glide(l, end - land + 0.5, 26.0, -12.0);
    }
    b.plane(-0.2);
    let from = b.s.layers.len();
    let cy = h / 2.0 - b.by(40.0, 30.0, 30.0);
    if b.a == Aspect::Wide {
        duet(b, ("Inter Tight", 900, -25.0), ("UAZ", "INFOS"), (NEWS, WHITE), 300.0, w / 2.0, cy, w * 0.88, 0.0);
        b.hit(Sfx::Impact, 0.6, 0.0);
    } else {
        // En hauteur, les deux mots s'empilent.
        let size = b.by(340.0, 0.0, 300.0);
        for (k, (s, c, row)) in [("UAZ", NEWS, -0.46), ("INFOS", WHITE, 0.46)].into_iter().enumerate() {
            let l = b.text(s, "Inter Tight", 900, size, c, w / 2.0, cy + size * row);
            tune(l, Align::Center, -25.0, w * 0.88);
            l.enter = letters(Preset::Reveal, 0.75, 0.2 * k as f32);
            if k == 0 {
                b.hit(Sfx::Impact, 0.6, 0.0);
            }
        }
    }
    for l in &mut b.s.layers[from..] {
        l.shadow = soft(170, 8.0, 36.0);
    }
    let below = cy + b.by(400.0, 205.0, 350.0);
    let wide = b.by(200.0, 520.0, 220.0);
    let l = b.text("L'ACTUALITÉ DE LA SEMAINE", BOLD, 700, 42.0, WHITE, w / 2.0, below);
    tune(l, Align::Center, wide, w * 0.86);
    l.shadow = soft(170, 3.0, 18.0);
    l.enter = Some(Motion::new(Preset::Tracking, 1.0).delay(0.5));
    for l in &mut b.s.layers[from..] {
        l.start = land - 0.55;
    }
    b.plane(-0.05);
    // Trajet : on arrive en douceur sur chaque case, on continue d'avancer un peu, on repart.
    let focal = w.max(h) * FOCAL;
    let near = |k: usize, zoom: f32, roll: f32| {
        let (x, y) = spot(k);
        Pose { x: (x - w / 2.0) / focal, y: (y - h / 2.0) / focal, zoom, roll, ..Pose::default() }
    };
    let mut path = Vec::new();
    for (n, (k, ..)) in STOPS.into_iter().enumerate() {
        let (at, lean) = (n as f64 * (REST + TRIP), if n % 2 == 0 { 0.8 } else { -0.8 });
        path.push((at, near(k, 3.12, lean), Ease::Linear));
        path.push((at + REST, near(k, 3.24, -lean * 0.4), Ease::Smooth));
    }
    path.push((land, Pose { zoom: 1.035, ..Pose::default() }, Ease::Out));
    path.push((end, Pose::default(), Ease::Linear));
    b.fly(&path, 0.0, &[]);
}

// ---------------------------------------------------------------- journal papier

const SHEET: Color = Color::hex(0xF3EAEA);
const CARBON: Color = Color::hex(0x242326);
const POPPY: Color = Color::hex(0xE9263B);

/// Triangle plein. `turn` : 0 vers le haut, 90 vers la droite.
fn tip(b: &mut Build, c: Color, size: f32, turn: f32, x: f32, y: f32, at: f32) {
    let l = b.shape("Repère", ShapeKind::Triangle, size, size * 0.86, c, x, y);
    l.rot = turn.into();
    l.enter = enter(Preset::Fade, 0.5, at);
}

/// Des flèches d'avance rapide, côte à côte.
fn arrows(b: &mut Build, n: usize, c: Color, size: f32, x: f32, y: f32, at: f32) {
    for k in 0..n {
        tip(b, c, size, 90.0, x + size * k as f32, y, at + 0.08 * k as f32);
    }
}

/// Repère de mesure : un filet, un triangle à chaque bout, et son numéro.
fn gauge(b: &mut Build, n: &str, x: f32, top: f32, bottom: f32, at: f32) {
    let l = b.shape("Filet", ShapeKind::Rect, 2.0, bottom - top, CARBON.alpha(110), x, (top + bottom) / 2.0);
    l.enter = slide(Preset::Wipe, 1.0, Dir::Down, at);
    tip(b, CARBON, 24.0, 180.0, x, top, at);
    tip(b, CARBON, 24.0, 0.0, x, bottom, at + 0.4);
    let l = b.text(n, BOLD, 600, 22.0, CARBON, x, top - 32.0);
    l.enter = enter(Preset::Fade, 0.5, at + 0.1);
}

/// Papier clair et ses lignes de construction, à peine visibles.
fn sheet(b: &mut Build, name: &str, dur: f64) {
    let (w, h) = (b.w, b.h);
    b.scene(name, dur, Fill::solid(SHEET), TransitionKind::Glide, Dir::Left);
    b.s.transition.dur = 0.55;
    for (k, y) in [0.13f32, 0.5, 0.87].into_iter().enumerate() {
        let l = b.shape("Ligne", ShapeKind::Rect, w * 1.1, 2.0, CARBON.alpha(34), w / 2.0, h * y);
        l.enter = slide(Preset::Wipe, 1.1, Dir::Right, 0.1 * k as f32);
    }
}

/// Une bande de photos passe devant nous et marque un temps sur chacune.
pub fn strip(b: &mut Build, _: u32) {
    sheet(b, "Les rubriques", 4.6);
    let (w, h) = (b.w, b.h);
    let end = b.s.duration;
    let (pw, ph) = b.by((820.0, 900.0), (1120.0, 640.0), (780.0, 620.0));
    let step = pw + b.by(110.0, 150.0, 110.0);
    let y = h * 0.48;
    let list = [("ÉTUDES", Picture::Class, false), ("SPORT", Picture::Sport, true), ("SPIRITUALITÉ", Picture::Church, false), ("", Picture::Library, true)];
    // Toute la bande avance d'un pas : arrêt, élan, arrêt.
    let ride = |l: &mut Layer, x: f32, y: f32| {
        let stop = |t: f64, n: f32, ease: Ease| key(t, vec2(x - step * n, y), ease);
        l.pos = vec2(x, y).into();
        l.pos.keys = vec![
            key(0.0, vec2(x + step * 0.5, y), Ease::Glide),
            stop(0.9, 0.0, Ease::Linear),
            stop(1.3, 0.03, Ease::Smooth),
            stop(2.2, 1.0, Ease::Linear),
            stop(2.6, 1.03, Ease::Smooth),
            stop(3.5, 2.0, Ease::Linear),
            stop(end, 2.05, Ease::Linear),
        ];
    };
    for (i, (word, p, red)) in list.into_iter().enumerate() {
        let x = w / 2.0 + step * i as f32;
        let from = b.s.layers.len();
        let l = b.print(p, Mount::new(MountStyle::Full), pw, ph, x, y);
        l.name = format!("Photo {}", i + 1);
        if red {
            duo(l, Color::hex(0x2A0A12), POPPY, 0.3);
        } else {
            mono(l, -0.05);
        }
        if i < 3 {
            b.hit(if i == 0 { Sfx::LongWhoosh } else { Sfx::Whip }, 0.3, [0.0, 1.7, 3.0][i]);
        }
        let at = [0.35, 1.75, 3.05, 3.0][i];
        gauge(b, ["7124", "7125", "7126", "7127"][i], x - pw / 2.0 - (step - pw) / 2.0, y - ph / 2.0 - 70.0, y + ph / 2.0 + 70.0, 0.1);
        if !word.is_empty() {
            let l = b.text(word, BOLD, 800, 46.0, CARBON, x, y + ph / 2.0 + 80.0);
            tune(l, Align::Center, 520.0, pw * 0.9);
            l.enter = letters(Preset::Fade, 0.7, at);
        }
        for l in &mut b.s.layers[from..] {
            let p = l.pos.v;
            ride(l, p.x, p.y);
        }
    }
    let (dx, dy) = b.by((330.0, 780.0), (700.0, 440.0), (380.0, 440.0));
    arrows(b, 2, CARBON, 26.0, w / 2.0 - dx * 0.62, h / 2.0 - dy, 0.5);
    cross(b, CARBON, 36.0, 0.2, 45.0, w / 2.0 + dx * 0.2, h / 2.0 - dy * 1.04, 0.6);
    arrows(b, 4, POPPY, 26.0, w / 2.0 + dx * 0.8, h / 2.0 + dy, 0.7);
    b.cut(Sfx::Whoosh, 0.4);
}

/// Trois lettres géantes traversent la photo : rouges sur le papier, teintées de rouge sur l'image.
pub fn initials(b: &mut Build, _: u32) {
    sheet(b, "Les initiales", 4.0);
    let (w, h) = (b.w, b.h);
    let end = b.s.duration;
    let (pw, ph, py) = b.by((900.0, 1180.0, h / 2.0), (1500.0, 780.0, h / 2.0), (920.0, 560.0, h / 2.0));
    let l = b.print(Picture::Campus, Mount::new(MountStyle::Full), pw, ph, w / 2.0, py);
    // La photo arrive avec la page : on ne voit jamais de feuille vide.
    mono(l, 0.1);
    // Rangées de lettres plus grandes que l'image : elles glissent lentement, en sens contraires.
    let rows: &[(&str, f32, f32, f32)] = b.by(
        &[("U", 1000.0, 330.0, 350.0), ("A", 1000.0, 760.0, 960.0), ("Z", 1000.0, 380.0, 1570.0)],
        &[("U", 1420.0, 330.0, 540.0), ("A", 1420.0, 1010.0, 540.0), ("Z", 1420.0, 1650.0, 540.0)],
        &[("U", 1080.0, 195.0, 540.0), ("A", 1080.0, 555.0, 540.0), ("Z", 1080.0, 910.0, 540.0)],
    );
    for (k, &(s, size, x, y)) in rows.iter().enumerate() {
        let l = b.text(s, BIG, 400, size, POPPY, x, y);
        tune(l, Align::Center, 0.0, 0.0);
        l.name = format!("Lettre géante {s}");
        l.blend = Blend::Multiply;
        l.enter = Some(Motion::new(Preset::Slide, 1.0).dir(if k % 2 == 0 { Dir::Up } else { Dir::Down }).delay(0.1 * k as f32));
        if k == 0 {
            b.hit(Sfx::Impact, 0.45, 0.0);
        }
        let l = b.s.layers.last_mut().unwrap();
        glide(l, end, if k % 2 == 0 { 50.0 } else { -50.0 }, 0.0);
    }
    // Une ombre à gauche garde les mots lisibles.
    let l = b.shape("Ombre", ShapeKind::Rect, pw, ph, Color::BLACK, w / 2.0, py);
    l.fill = Fill::linear(Color::BLACK.alpha(165), Color::BLACK.alpha(0), 0.0);
    let (x, size) = (w / 2.0 - pw / 2.0 + b.by(64.0, 96.0, 60.0), b.by(150.0, 176.0, 138.0));
    let top = py - size * 0.95;
    for (k, (first, rest)) in [("U", "NIVERSITÉ"), ("A", "DVENTISTE"), ("Z", "URCHER")].into_iter().enumerate() {
        let (y, at) = (top + size * 0.95 * k as f32, 0.7 + 0.22 * k as f32);
        let l = b.text(first, BOLD, 800, size * 0.8, POPPY, x, y);
        tune(l, Align::Left, 0.0, 0.0);
        l.enter = slide(Preset::Reveal, 0.6, Dir::Up, at);
        let room = content_area(l, 0.0).w();
        let l = b.text(rest, BOLD, 800, size * 0.8, WHITE, x + room + size * 0.03, y);
        tune(l, Align::Left, -10.0, w / 2.0 + pw / 2.0 - x - room - 60.0);
        l.enter = letters(Preset::Fade, 0.9, at + 0.1);
    }
    let (bx, by) = (x + 10.0, py + ph / 2.0 - 80.0);
    arrows(b, 4, WHITE, 28.0, bx, by, 1.2);
    cross(b, WHITE, 40.0, 0.2, 45.0, w / 2.0 + pw / 2.0 - 70.0, py - ph / 2.0 + 70.0, 0.9);
    let l = b.text("358621", BOLD, 600, 22.0, CARBON, w / 2.0 + pw / 2.0 - 60.0, py + ph / 2.0 + 44.0);
    l.enter = enter(Preset::Fade, 0.6, 1.0);
    tip(b, CARBON, 22.0, 0.0, w / 2.0 + pw / 2.0 - 130.0, py + ph / 2.0 + 42.0, 1.0);
    b.cut(Sfx::Whip, 0.4);
}

/// Le logo dans son cercle, puis le titre du journal.
pub fn seal(b: &mut Build, _: u32) {
    sheet(b, "Le titre", 4.0);
    let (w, h) = (b.w, b.h);
    let (d, ly, size, ty) = b.by((420.0, 690.0, 250.0, 1110.0), (340.0, 340.0, 250.0, 700.0), (340.0, 340.0, 220.0, 690.0));
    b.logo(d, w / 2.0, ly);
    b.hit(Sfx::Impact, 0.5, 0.2);
    let l = b.shape("Cercle", ShapeKind::Ring, d * 1.26, d * 1.26, POPPY, w / 2.0, ly);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 0.965;
        s.sweep.keys = vec![key(0.2, 0.0, Ease::Glide), key(1.5, 1.0, Ease::Linear)];
    }
    duet(b, ("Inter Tight", 900, -25.0), ("UAZ", "INFOS"), (POPPY, CARBON), size, w / 2.0, ty, w * 0.84, 0.35);
    // Sur du papier clair, l'ombre des titres sombres salirait la page.
    b.s.layers.iter_mut().for_each(|l| l.shadow = None);
    b.hit(Sfx::Click, 0.3, 0.0);
    let l = b.text("L'ACTUALITÉ DE LA SEMAINE", BOLD, 700, 38.0, CARBON, w / 2.0, ty + size * b.by(0.75, 0.8, 0.8));
    tune(l, Align::Center, 260.0, w * 0.84);
    l.enter = Some(Motion::new(Preset::Tracking, 1.0).delay(0.8));
    let (dx, dy) = (w * 0.42, h * 0.43);
    arrows(b, 3, POPPY, 26.0, w / 2.0 - dx, h / 2.0 + dy, 1.0);
    cross(b, CARBON, 36.0, 0.2, 45.0, w / 2.0 + dx, h / 2.0 - dy, 0.9);
    b.film(Make { force: 0.12, ..Make::new(Move::Forward) }, 0.0, &[]);
}
