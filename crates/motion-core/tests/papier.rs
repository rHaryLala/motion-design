//! Surligneur, curseur et formes en papier.

use motion_core::presets::{Motion, Preset, Unit};
use motion_core::render::{Options, render};
use motion_core::{Color, Fill, Kind, Layer, Marker, Project, Scene, ShapeKind, ShapeProps, TextProps, vec2};
use tiny_skia::Pixmap;

const YELLOW: Color = Color::hex(0xFFE000);

/// Un texte noir au milieu d'un fond blanc de 1000 × 1000.
fn page(text: &str, f: impl Fn(&mut Layer, &mut TextProps)) -> Project {
    let mut p = Project::empty("t", 1000, 1000);
    let mut t = TextProps::new(text, "Inter Tight", 700, 100.0);
    let mut l = Layer::new(1, "texte", Kind::Text(t.clone()), 0.0, 5.0);
    l.pos = vec2(500.0, 500.0).into();
    l.fill = Fill::solid(Color::BLACK);
    f(&mut l, &mut t);
    l.kind = Kind::Text(t);
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::WHITE));
    s.layers.push(l);
    p.scenes.push(s);
    p.next_id = 10;
    p
}

fn shot(p: &Project, t: f64) -> Pixmap {
    render(p, t, &Options::fit(p, 1000))
}

/// Étendue des pixels choisis : gauche, haut, droite, bas.
fn extent(pm: &Pixmap, pick: impl Fn([u8; 3]) -> bool) -> Option<[u32; 4]> {
    let mut b: Option<[u32; 4]> = None;
    for (i, c) in pm.pixels().iter().enumerate() {
        let (x, y) = (i as u32 % 1000, i as u32 / 1000);
        if pick([c.red(), c.green(), c.blue()]) {
            let [l, t, r, d] = b.unwrap_or([x, y, x, y]);
            b = Some([l.min(x), t.min(y), r.max(x), d.max(y)]);
        }
    }
    b
}

fn yellow(c: [u8; 3]) -> bool {
    c[0] > 240 && c[1] > 200 && c[2] < 60
}

fn dark(c: [u8; 3]) -> bool {
    c[0] < 60
}

fn marked(text: &str) -> Project {
    page(text, |l, _| l.marker = Some(Marker { color: YELLOW, delay: 1.0, dur: 1.0 }))
}

#[test]
fn the_highlighter_draws_line_after_line() {
    let p = marked("Première\nSeconde");
    assert_eq!(extent(&shot(&p, 0.9), yellow), None);
    // À mi-course, la première ligne seulement.
    let half = extent(&shot(&p, 1.45), yellow).unwrap();
    assert!(half[3] < 510, "{half:?}");
    let end = extent(&shot(&p, 3.0), yellow).unwrap();
    let ink = extent(&shot(&p, 3.0), dark).unwrap();
    assert!(end[3] > 540 && end[0] < ink[0] && end[2] > ink[2], "{end:?} autour de {ink:?}");
    assert!(end[2] - ink[2] < 60 && ink[0] - end[0] < 60, "{end:?} autour de {ink:?}");
}

#[test]
fn the_highlighter_follows_the_words() {
    let width = |s: &str| {
        let b = extent(&shot(&marked(s), 3.0), yellow).unwrap();
        b[2] - b[0]
    };
    assert!(width("Un titre plus long") > width("Court") * 2);
    // Un texte vidé n'a rien à surligner, et ne fait rien tomber.
    assert_eq!(extent(&shot(&marked(""), 3.0), yellow), None);
    shot(&marked("\n\n"), 3.0);
}

#[test]
fn the_caret_stays_behind_the_last_typed_letter() {
    let p = page("IIIIIIII", |l, t| {
        t.caret = true;
        l.enter = Some(Motion::new(Preset::Typewriter, 2.0).by(Unit::Letter, 1.0));
    });
    let bare = page("IIIIIIII", |l, _| l.enter = Some(Motion::new(Preset::Typewriter, 2.0).by(Unit::Letter, 1.0)));
    for t in [0.5, 1.0, 1.7] {
        let (a, b) = (extent(&shot(&p, t), dark).unwrap(), extent(&shot(&bare, t), dark).unwrap());
        assert_eq!(a[0], b[0]);
        assert!((4..60).contains(&(a[2] - b[2])), "à {t} s : {a:?} et {b:?}");
    }
    // Le texte écrit, il clignote.
    let ends: Vec<u32> = (0..12).map(|i| extent(&shot(&p, 2.2 + i as f64 * 0.1), dark).unwrap()[2]).collect();
    assert!(ends.iter().min() < ends.iter().max(), "{ends:?}");
    shot(&page("", |_, t| t.caret = true), 1.0);
}

#[test]
fn paper_shapes_stay_inside_their_size() {
    for kind in [ShapeKind::Paper, ShapeKind::Tape] {
        let mut p = page("", |_, _| {});
        let l = &mut p.scenes[0].layers[0];
        l.kind = Kind::Shape(ShapeProps::new(kind, 600.0, 200.0));
        let b = extent(&shot(&p, 1.0), dark).unwrap();
        assert!(b[0] >= 199 && b[1] >= 399 && b[2] <= 800 && b[3] <= 600, "{kind:?} {b:?}");
        assert!(b[2] - b[0] > 560 && b[3] - b[1] > 170, "{kind:?} {b:?}");
    }
}

#[test]
fn plain_projects_do_not_mention_them() {
    let s = page("Bonjour", |_, _| {}).to_json().unwrap();
    assert!(!s.contains("marker") && !s.contains("caret"));
    let p = marked("Bonjour");
    assert!(Project::from_json(&p.to_json().unwrap()).unwrap() == p);
}
