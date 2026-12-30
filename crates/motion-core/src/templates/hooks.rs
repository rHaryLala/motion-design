//! Accroches : le message se voit en moins d'une seconde.

use super::*;

const BLACK: Color = Color::hex(0x0D0D12);
const WHITE: Color = Color::WHITE;
const YELLOW: Color = Color::hex(0xFFE23D);
const BLUE: Color = Color::hex(0x3D5BFF);
const FONT: &str = "Inter Tight";
const HEAVY: &str = "Montserrat";

/// Texte sur plusieurs lignes serrées.
fn tight(l: &mut Layer, k: f32) {
    if let Kind::Text(t) = &mut l.kind {
        t.line_height = k;
    }
}

// ---------------------------------------------------------------- notification

pub fn phone(b: &mut Build, _: u32) {
    let back = Fill::linear(Color::hex(0x2B1055), Color::hex(0xD0417E), 90.0);
    b.scene("Écran du téléphone", 2.3, back, TransitionKind::Zoom, Dir::Up);
    b.s.transition.dur = 0.3;
    b.decor(DecorStyle::Blobs, 6, Fill::linear(Color::hex(0xFF7A59).alpha(210), Color::hex(0x6A4CFF).alpha(210), 0.0));
    let x = b.w / 2.0;
    let (date, clock, cs) = b.by((330.0, 480.0, 250.0), (120.0, 235.0, 190.0), (135.0, 255.0, 200.0));
    b.text("Lundi 4 janvier", FONT, 600, cs * 0.21, WHITE.alpha(235), x, date);
    let l = b.text("09:41", FONT, 600, cs, WHITE.alpha(240), x, clock);
    tune(l, Align::Center, -20.0, 0.0);
    let (y, w, h) = b.by((820.0, 990.0, 250.0), (560.0, 1100.0, 260.0), (580.0, 980.0, 250.0));
    // Deux anciennes notifications, à demi effacées.
    for k in 1..=2 {
        let (kw, a) = (w * (1.0 - 0.07 * k as f32), 90 - 35 * k as u8);
        let l = b.shape("Ancienne notification", ShapeKind::Rect, kw, h * 0.5, WHITE.alpha(a), x, y + h * (0.32 + 0.13 * k as f32));
        round(l, 48.0);
        l.enter = enter(Preset::Fade, 0.3, 0.7);
    }
    // Tout ce qui est sur la carte tombe d'un bloc.
    let go = Some(Motion::new(Preset::Whip, 0.55).dir(Dir::Down).amount(0.6).delay(0.1));
    let l = b.shape("Notification", ShapeKind::Rect, w, h, Color::hex(0xF8F7FB), x, y);
    round(l, 56.0);
    l.shadow = soft(110, 26.0, 60.0);
    l.enter = go;
    b.hit(Sfx::Ding, 0.8, 0.0);
    let left = x - w / 2.0;
    let i = h * 0.56;
    let ix = left + h * 0.5;
    let l = b.shape("Icône", ShapeKind::Rect, i, i, Color::hex(0xFF3B5C), ix, y);
    round(l, i * 0.26);
    l.fill = Fill::linear(Color::hex(0xFF8A3D), Color::hex(0xFF2D6B), 60.0);
    l.enter = go;
    let l = b.text("!", HEAVY, 900, i * 0.66, WHITE, ix, y);
    l.enter = go;
    let tx = left + h * 0.92;
    let l = b.text("Un message pour toi", FONT, 700, 58.0, BLACK, tx, y - 44.0);
    tune(l, Align::Left, -15.0, w - h * 0.92 - 210.0);
    l.enter = go;
    let l = b.text("Tu ne vas pas le croire…", FONT, 500, 52.0, BLACK.alpha(175), tx, y + 40.0);
    tune(l, Align::Left, -10.0, w - h * 0.92 - 50.0);
    l.enter = go;
    let l = b.text("maintenant", FONT, 500, 34.0, BLACK.alpha(130), left + w - 44.0, y - 44.0);
    tune(l, Align::Right, 0.0, 160.0);
    l.enter = go;
    // Un doigt appuie dessus.
    let l = b.shape("Appui", ShapeKind::Ellipse, 190.0, 190.0, BLACK.alpha(60), x + w * 0.22, y + 30.0);
    l.start = 1.55;
    l.enter = enter(Preset::Pop, 0.25, 0.0);
    l.opacity.keys = vec![key(0.2, 1.0, Ease::Linear), key(0.5, 0.0, Ease::Linear)];
    b.hit(Sfx::Click, 0.6, 0.0);
    b.cut(Sfx::Whoosh, 0.6);
}

pub fn message(b: &mut Build, _: u32) {
    b.scene("Le message", 2.7, Fill::solid(Color::hex(0xF8F7FB)), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.05;
    let w = b.w;
    let (x, y) = (w / 2.0, b.h * b.by(0.44, 0.48, 0.48));
    let size = b.by(210.0, 210.0, 190.0);
    let l = b.text("Ton message\nen grand", HEAVY, 900, size, BLACK, x, y);
    tune(l, Align::Center, -45.0, w * 0.88);
    tight(l, 1.0);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.6).by(Unit::Word, 0.55).amount(0.5));
    l.marker = Some(Marker { color: Color::hex(0xFFC2D4), delay: 0.7, dur: 0.6 });
    b.hit(Sfx::Punch, 0.8, 0.0);
    let l = b.text("et la suite juste en dessous", FONT, 500, 60.0, BLACK.alpha(170), x, y + size * b.by(1.35, 1.5, 1.45));
    tune(l, Align::Center, -10.0, w * 0.84);
    l.enter = enter(Preset::Blur, 0.5, 1.0);
}

// ---------------------------------------------------------------- recherche

pub fn search(b: &mut Build, _: u32) {
    b.scene("La question", 3.2, Fill::solid(Color::hex(0xEEF1F8)), TransitionKind::Cut, Dir::Up);
    let l = b.decor(DecorStyle::Grid, 22, Fill::solid(BLUE.alpha(26)));
    l.name = "Quadrillage".into();
    let x = b.w / 2.0;
    let (y, w, h) = b.by((640.0, 980.0, 172.0), (330.0, 1320.0, 160.0), (330.0, 980.0, 160.0));
    let left = x - w / 2.0;
    let rows = ["réussir ses examens sans stress", "réussir ses examens en un mois", "réussir ses examens à l'université"];
    let rh = h * 0.72;
    let list = rh * rows.len() as f32 + 50.0;
    let l = b.shape("Liste", ShapeKind::Rect, w, list, WHITE, x, y + h / 2.0 + 26.0 + list / 2.0);
    round(l, 44.0);
    l.shadow = soft(38, 20.0, 50.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.4).dir(Dir::Down).delay(1.5));
    let l = b.shape("Barre de recherche", ShapeKind::Rect, w, h, WHITE, x, y);
    round(l, h / 2.0);
    l.stroke = Some(Stroke { color: BLUE, width: 5.0 });
    l.shadow = Some(Shadow { color: BLUE.alpha(80), offset: vec2(0.0, 18.0), blur: 50.0 });
    l.enter = enter(Preset::Pop, 0.4, 0.0);
    b.hit(Sfx::Pop, 0.45, 0.0);
    loupe(b, left + h * 0.52, y, h * 0.34, 0.15);
    let l = b.text("comment réussir ses examens ?", FONT, 500, h * 0.42, BLACK, left + h * 0.98, y);
    tune(l, Align::Left, -15.0, w - h * 1.5);
    if let Kind::Text(t) = &mut l.kind {
        t.caret = true;
    }
    l.enter = Some(Motion::new(Preset::Typewriter, 1.1).by(Unit::Letter, 1.0).delay(0.3));
    for k in 0..6 {
        b.hit(Sfx::Key, 0.5 + 0.12 * (k % 3) as f32, 0.19 * k as f64);
    }
    for (k, r) in rows.into_iter().enumerate() {
        let ry = y + h / 2.0 + 51.0 + rh * (k as f32 + 0.5);
        loupe(b, left + h * 0.52, ry, h * 0.2, 1.7 + 0.1 * k as f32);
        let l = b.text(r, FONT, 500, h * 0.32, BLACK.alpha(190), left + h * 0.98, ry);
        tune(l, Align::Left, -10.0, w - h * 1.5);
        l.name = "Suggestion".into();
        l.enter = enter(Preset::Fade, 0.3, 1.7 + 0.1 * k as f32);
    }
    b.sound(Sfx::Suck, 0.5, Hook::Scene(b.s.id), 0.0);
}

/// Loupe de rayon `r`, faite de deux formes.
fn loupe(b: &mut Build, x: f32, y: f32, r: f32, at: f32) {
    let l = b.shape("Loupe", ShapeKind::Ring, r * 1.5, r * 1.5, BLUE, x - r * 0.16, y - r * 0.16);
    if let Kind::Shape(s) = &mut l.kind {
        s.inner = 0.7;
    }
    l.enter = enter(Preset::Fade, 0.25, at);
    let l = b.shape("Manche", ShapeKind::Rect, r * 0.72, r * 0.25, BLUE, x + r * 0.62, y + r * 0.62);
    round(l, r * 0.12);
    l.rot = 45.0.into();
    l.enter = enter(Preset::Fade, 0.25, at);
}

pub fn answer(b: &mut Build, _: u32) {
    b.scene("La réponse", 2.6, Fill::solid(BLUE), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.06;
    let w = b.w;
    let (x, y) = (w / 2.0, b.h * b.by(0.43, 0.48, 0.48));
    let size = b.by(290.0, 270.0, 250.0);
    let l = b.text("LA RÉPONSE", "Anton", 400, size, WHITE, x, y - size * 0.6);
    tune(l, Align::Center, -5.0, w * 0.88);
    l.motion_blur = true;
    l.enter = enter(Preset::ZoomOut, 0.35, 0.0);
    b.hit(Sfx::Impact, 0.9, 0.0);
    let l = b.text("EN 3 MOTS", "Anton", 400, size, BLACK, x, y + size * 0.62);
    tune(l, Align::Center, -5.0, w * 0.82);
    l.marker = Some(Marker { color: YELLOW, delay: 0.35, dur: 0.35 });
    l.enter = enter(Preset::Wipe, 0.35, 0.35);
    l.enter.as_mut().unwrap().dir = Dir::Right;
    b.hit(Sfx::Whip, 0.6, 0.0);
    let l = b.text("Regarde jusqu'à la fin", FONT, 600, 58.0, WHITE.alpha(230), x, y + size * 1.62);
    tune(l, Align::Center, 0.0, w * 0.8);
    l.enter = enter(Preset::Blur, 0.5, 0.9);
}

// ---------------------------------------------------------------- surligneur

pub fn highlight(b: &mut Build, _: u32) {
    b.scene("Surligneur", 4.6, Fill::solid(Color::hex(0xFBF7EC)), TransitionKind::Whip, Dir::Left);
    b.s.drift = 0.03;
    // Une page de cahier.
    let step = 74.0;
    let l = b.decor(DecorStyle::Grid, (b.w / step) as u32, Fill::solid(Color::hex(0x7FA6D8).alpha(48)));
    l.name = "Cahier".into();
    let (x, y, size, fit) = b.by((85.0, 600.0, 146.0, 920.0), (160.0, 205.0, 160.0, 1600.0), (75.0, 215.0, 118.0, 930.0));
    let lines: [(&str, Option<Color>); 4] = [
        ("Ce que personne", None),
        ("ne te dit jamais", Some(Color::hex(0xFFE04A))),
        ("sur la réussite", None),
        ("à l'université", Some(Color::hex(0xFFB3CB))),
    ];
    let mut marks = 0;
    for (i, (s, c)) in lines.into_iter().enumerate() {
        let at = 0.05 + 0.14 * i as f32;
        let l = b.text(s, HEAVY, 900, size, BLACK, x, y + size * 1.32 * i as f32);
        tune(l, Align::Left, -45.0, fit);
        l.enter = Some(Motion::new(Preset::Slide, 0.5).delay(at).amount(0.8));
        let Some(color) = c else { continue };
        let delay = 0.95 + 0.75 * marks as f32;
        l.marker = Some(Marker { color, delay, dur: 0.55 });
        let seen = cue::arrives(b.s.layers.last().unwrap());
        b.hit(Sfx::Whip, 0.4, (delay + 0.15) as f64 - seen);
        marks += 1;
    }
    let below = y + size * 1.32 * 4.0;
    let (ax, ay) = b.by((300.0, below + 130.0), (1500.0, 850.0), (300.0, below + 95.0));
    let l = b.text("à retenir !", "Caveat", 700, b.by(150.0, 150.0, 124.0), Color::hex(0xE23B4E), ax, ay);
    tune(l, Align::Center, 0.0, 520.0);
    l.rot = (-6.0).into();
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(2.5));
    let l = b.shape("Souligné", ShapeKind::Rect, b.by(360.0, 360.0, 300.0), 9.0, Color::hex(0xE23B4E), ax + 10.0, ay + b.by(86.0, 86.0, 70.0));
    round(l, 4.0);
    l.rot = (-7.0).into();
    l.enter = Some(Motion::new(Preset::Wipe, 0.35).dir(Dir::Right).delay(3.0));
}

// ---------------------------------------------------------------- stop

const SIGN: Color = Color::hex(0xE3122B);

pub fn stop(b: &mut Build, _: u32) {
    b.scene("Stop", 1.5, Fill::solid(YELLOW), TransitionKind::Whip, Dir::Left);
    b.s.transition.dur = 0.25;
    let l = b.decor(DecorStyle::Rays, 14, Fill::radial(WHITE.alpha(170), WHITE.alpha(40)));
    l.name = "Rayons".into();
    let (x, y) = (b.w / 2.0, b.h * b.by(0.45, 0.5, 0.5));
    let d = b.by(980.0, 940.0, 940.0);
    let slam = enter(Preset::ZoomOut, 0.3, 0.0);
    let shake = Some(LoopMotion { amount: 0.7, speed: 1.6, ..LoopMotion::new(LoopPreset::Shake) });
    for (name, k, c) in [("Bord du panneau", 1.0, WHITE), ("Panneau", 0.92, SIGN)] {
        let l = b.shape(name, ShapeKind::Polygon, d * k, d * k, c, x, y);
        if let Kind::Shape(s) = &mut l.kind {
            s.sides = 8;
        }
        l.rot = 22.5.into();
        l.enter = slam;
        if k == 1.0 {
            l.shadow = soft(90, 24.0, 40.0);
        }
    }
    let l = b.text("STOP", "Anton", 400, d * 0.42, WHITE, x, y);
    tune(l, Align::Center, 15.0, d * 0.78);
    l.enter = slam;
    l.repeat = shake;
    b.hit(Sfx::Impact, 1.0, 0.0);
    b.cut(Sfx::Whip, 0.6);
}

pub fn you(b: &mut Build, _: u32) {
    b.scene("À qui tu parles", 3.0, Fill::solid(BLACK), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.05;
    let (x, y, size, fit) = b.by((85.0, 760.0, 190.0, 920.0), (150.0, 385.0, 232.0, 1620.0), (75.0, 400.0, 170.0, 930.0));
    let l = b.text("Si tu es", HEAVY, 700, size * 0.72, WHITE.alpha(220), x, y - size);
    tune(l, Align::Left, -35.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.35).by(Unit::Word, 0.4));
    let l = b.text("étudiant,", HEAVY, 900, size, BLACK, x + size * 0.1, y);
    tune(l, Align::Left, -45.0, fit - size * 0.2);
    l.marker = Some(Marker { color: YELLOW, delay: 0.3, dur: 0.35 });
    l.enter = enter(Preset::Wipe, 0.35, 0.3);
    l.enter.as_mut().unwrap().dir = Dir::Right;
    b.hit(Sfx::Whip, 0.5, 0.0);
    let l = b.text("regarde ça\njusqu'au bout.", HEAVY, 900, size * 0.78, WHITE, x, y + size * 1.55);
    tune(l, Align::Left, -40.0, fit);
    tight(l, 1.08);
    l.enter = Some(Motion::new(Preset::Blur, 0.8).by(Unit::Word, 0.65).delay(0.75));
    b.hit(Sfx::Punch, 0.6, 0.0);
}

// ---------------------------------------------------------------- 3 choses à savoir

const HUES: [(Color, Color); 4] = [
    (Color::hex(0x16123F), Color::hex(0xFFD84A)),
    (Color::hex(0xFF5B3E), Color::hex(0xFFF1DC)),
    (Color::hex(0x12B886), Color::hex(0xF2FFE6)),
    (Color::hex(0x5B3DF5), Color::hex(0xFFE1F3)),
];

/// Avancement : trois traits en haut, remplis jusqu'à la chose en cours.
fn steps(b: &mut Build, now: u32) -> u64 {
    let (y, m) = b.by((250.0, 80.0), (80.0, 140.0), (75.0, 70.0));
    let zone = [m, y, b.w - m, 14.0];
    b.p.series.last_mut().unwrap().bars = Some(zone);
    let id = b.p.new_id();
    let fills = (Fill::solid(WHITE.alpha(80)), Fill::solid(WHITE));
    let l = crate::series::bars(id, zone, (3, now as usize - 1), b.s.duration, fills, &mut || b.p.new_id());
    b.s.layers.push(l);
    id
}

pub fn three(b: &mut Build, _: u32) {
    let (back, ink) = HUES[0];
    b.scene("Annonce", 2.0, Fill::solid(back), TransitionKind::Whip, Dir::Up);
    b.s.transition.dur = 0.28;
    b.s.drift = 0.05;
    let l = b.decor(DecorStyle::Blobs, 5, Fill::linear(Color::hex(0x5B3DF5).alpha(150), Color::hex(0xFF5B3E).alpha(110), 0.0));
    l.enter = enter(Preset::Fade, 0.4, 0.0);
    let (nx, ny, ns) = b.by((540.0, 660.0, 900.0), (480.0, 540.0, 900.0), (540.0, 370.0, 600.0));
    let room = b.by(980.0, 800.0, 980.0);
    let l = b.text("3", HEAVY, 900, ns, ink, nx, ny);
    l.enter = enter(Preset::ZoomOut, 0.35, 0.0);
    l.motion_blur = true;
    l.shadow = soft(120, 24.0, 60.0);
    tune(l, Align::Center, 0.0, room);
    let count = l.id;
    b.hit(Sfx::Impact, 0.8, 0.0);
    let (tx, ty, ts, fit) = b.by((540.0, 1240.0, 176.0, 920.0), (1240.0, 540.0, 176.0, 960.0), (540.0, 840.0, 138.0, 920.0));
    let l = b.text("choses\nà savoir", HEAVY, 900, ts, WHITE, tx, ty);
    tune(l, Align::Center, -45.0, fit);
    tight(l, 1.02);
    l.enter = Some(Motion::new(Preset::Reveal, 0.45).by(Unit::Word, 0.5).delay(0.25));
    b.cut(Sfx::Whip, 0.6);
    b.series("Points", Share::Phrase, Some(count));
}

pub fn point(b: &mut Build, i: u32) {
    let (back, ink) = HUES[i as usize % HUES.len()];
    let last = i == 3;
    b.scene(&format!("Chose {i}"), if last { 2.8 } else { 2.4 }, Fill::solid(back), TransitionKind::Whip, Dir::Up);
    b.s.transition.dur = 0.28;
    let (nx, ny, ns) = b.by((540.0, 660.0, 760.0), (430.0, 570.0, 860.0), (540.0, 375.0, 480.0));
    let room = b.by(980.0, 760.0, 980.0);
    let l = b.text(&i.to_string(), HEAVY, 900, ns, ink, nx, ny);
    l.enter = enter(Preset::Pop, 0.45, 0.0);
    l.motion_blur = true;
    tune(l, Align::Center, 0.0, room);
    let number = l.id;
    b.hit(Sfx::Pop, 0.6, 0.0);
    let (x, y, size, fit) = b.by((540.0, 1130.0, 164.0, 920.0), (1240.0, 470.0, 156.0, 1080.0), (540.0, 720.0, 138.0, 940.0));
    let title = ["", "La première", "La deuxième", "La troisième"][i as usize % 4];
    let l = b.text(title, HEAVY, 900, size, WHITE, x, y);
    tune(l, Align::Center, -45.0, fit);
    l.enter = Some(Motion::new(Preset::Reveal, 0.45).by(Unit::Word, 0.5).delay(0.12));
    let what = l.id;
    let l = b.text("Explique-la ici\nen une phrase.", FONT, 600, size * 0.46, WHITE, x, y + size * 1.3);
    tune(l, Align::Center, -15.0, fit);
    tight(l, 1.18);
    l.enter = Some(Motion::new(Preset::Blur, 0.6).by(Unit::Word, 0.6).delay(0.45));
    let why = l.id;
    let steps = steps(b, i);
    let (top, low) = b.by((1040.0, 1640.0), (170.0, 970.0), (620.0, 1040.0));
    let zone = [x - fit / 2.0, top, x + fit / 2.0, low];
    let s = Screen { zone, look: i - 1, middle: b.a == Aspect::Wide, number: Some(number), steps: Some(steps), ..Screen::default() };
    b.screen(&[(what, size), (why, size * 0.46)], s);
    if !last {
        b.cut(Sfx::Whip, 0.6);
    }
}

// ---------------------------------------------------------------- avant / après

pub fn before(b: &mut Build, _: u32) {
    b.scene("Avant / Après", 5.0, Fill::solid(BLACK), TransitionKind::Whip, Dir::Left);
    let (w, h) = (b.w, b.h);
    let (at, dur) = (1.0, 1.8);
    let full = |x: f32, y: f32| Mount { x, y, ..Mount::new(MountStyle::Full) };
    let up = b.by(-1.0, -0.36, -1.0);
    let l = b.print(Picture::Class, full(-0.55, 0.0), w, h, w / 2.0, h / 2.0);
    l.name = "Photo avant".into();
    if let Kind::Image(i) = &mut l.kind {
        i.look = PhotoLook { tone: PhotoTone::Mono, contrast: 0.15, ..PhotoLook::default() };
    }
    let l = b.print(Picture::Graduate, full(0.0, up), w, h, w / 2.0, h / 2.0);
    l.name = "Photo après".into();
    l.enter = Some(Motion::new(Preset::Wipe, dur).dir(Dir::Right).delay(at));
    b.hit(Sfx::LongWhoosh, 0.6, 0.0);
    let l = b.shape("Fondu du bas", ShapeKind::Rect, w * 1.01, h * 0.42, BLACK, w / 2.0, h * 0.795);
    l.fill = Fill::linear(BLACK.alpha(0), BLACK.alpha(200), 90.0);
    // Le trait suit exactement le bord de la deuxième photo.
    let slide = |y: f32| vec![key(0.0, vec2(0.0, y), Ease::Smooth), key(dur as f64, vec2(w, y), Ease::Linear)];
    let (from, to) = (at as f64, (at + dur) as f64);
    let hy = h * b.by(0.5, 0.52, 0.52);
    let l = b.shape("Trait", ShapeKind::Rect, 10.0, h * 1.05, WHITE, 0.0, h / 2.0);
    l.pos.keys = slide(h / 2.0);
    (l.start, l.end) = (from, to);
    l.shadow = soft(120, 0.0, 24.0);
    let l = b.shape("Poignée", ShapeKind::Ellipse, 120.0, 120.0, WHITE, 0.0, hy);
    l.pos.keys = slide(hy);
    (l.start, l.end) = (from, to);
    l.shadow = soft(120, 6.0, 24.0);
    for side in [-1.0f32, 1.0] {
        let l = b.shape("Flèche", ShapeKind::Triangle, 30.0, 26.0, BLACK, 0.0, hy);
        l.rot = (90.0 * side).into();
        l.pos.keys = slide(hy).into_iter().map(|k| key(k.t, vec2(k.v.x + 27.0 * side, k.v.y), k.ease)).collect();
        (l.start, l.end) = (from, to);
    }
    let (y, size) = b.by((420.0, 150.0), (170.0, 130.0), (160.0, 120.0));
    let (pw, ph) = (size * 4.0, size * 1.24);
    for (s, c, ink) in [("AVANT", WHITE, BLACK), ("APRÈS", YELLOW, BLACK)] {
        let first = s == "AVANT";
        let start = if first { 0.0 } else { (at + dur * 0.62) as f64 };
        for text in [false, true] {
            let l = if text { b.text(s, HEAVY, 900, size * 0.8, ink, w / 2.0, y) } else { b.shape("Étiquette", ShapeKind::Rect, pw, ph, c, w / 2.0, y) };
            if text {
                tune(l, Align::Center, 0.0, pw - 70.0);
            } else {
                round(l, 26.0);
            }
            l.start = start;
            l.enter = enter(if first { Preset::Pop } else { Preset::ZoomOut }, 0.35, 0.05);
            if first {
                l.end = (at + dur * 0.62) as f64;
                l.exit = enter(Preset::Fade, 0.15, 0.0);
            }
        }
        b.hit(if first { Sfx::Pop } else { Sfx::Impact }, 0.6, 0.0);
    }
    let l = b.text("Ton histoire en une phrase", FONT, 700, b.by(68.0, 64.0, 60.0), WHITE, w / 2.0, h * b.by(0.79, 0.88, 0.89));
    tune(l, Align::Center, -10.0, w * 0.86);
    l.shadow = soft(210, 4.0, 22.0);
    l.enter = Some(Motion::new(Preset::Blur, 0.7).by(Unit::Word, 0.6).delay(at + dur));
}
