//! Un essai qui clique, glisse et tape au hasard dans le vrai logiciel, sans fenêtre : rien de ce qu'on peut faire
//! ne doit le fermer. `SINGE=premier:nombre:gestes` en demande plus.

use crate::app::App;
use crate::doc::Media;
use eframe::egui::*;
use motion_core::video::Video;
use motion_core::{Aspect, Project, templates};
use std::path::Path;
use std::sync::Arc;

/// Toujours la même suite pour la même graine.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn up_to(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }

    fn unit(&mut self) -> f32 {
        self.up_to(100_000) as f32 / 100_000.0
    }

    fn one<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.up_to(all.len())]
    }
}

const SCREEN: Vec2 = vec2(1440.0, 860.0);

pub(crate) struct Monkey {
    dice: Dice,
    ctx: Context,
    pub app: App,
    frame: eframe::Frame,
    time: f64,
    at: Pos2,
    /// Les derniers gestes, pour refaire à la main ce qui a cassé.
    past: Vec<String>,
}

impl Monkey {
    pub fn new(seed: u64) -> Monkey {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let app = App::new(&cc, None, None);
        let mut m = Monkey { dice: Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), ctx, app, frame: eframe::Frame::_new_kittest(), time: 0.0, at: pos2(700.0, 400.0), past: Vec::new() };
        m.open();
        m
    }

    fn open(&mut self) {
        let a = self.dice.one(&[Aspect::Tall, Aspect::Wide, Aspect::Square]);
        let i = self.dice.up_to(templates::ALL.len() + 1);
        let p = templates::ALL.get(i).map_or_else(|| Project::fresh(a), |t| (t.build)(a));
        self.past.push(format!("projet {}", p.name));
        self.app.start(p, None);
        for _ in 0..self.dice.up_to(3) {
            let name = self.dice.one(&["images-b.mp4", "iphone.mov", "ecran.mkv", "telephone.mp4"]);
            let v = Video::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos").join(name)).unwrap();
            self.past.push(name.into());
            self.app.add(Media::Video(Arc::new(v)), None, None);
        }
        if self.dice.up_to(2) == 0
            && let Some(id) = self.app.doc.sel.filter(|id| self.app.doc.project.layer(*id).is_some())
        {
            // Une vidéo longue, sous les titres ou par-dessus.
            let to = self.app.doc.project.duration() * self.dice.unit() as f64;
            self.past.push(format!("allongé jusqu'à {to:.1}"));
            self.app.doc.absorb();
            self.app.doc.stretch_clip(id, motion_core::captions::Edge::End, to);
            if self.dice.up_to(2) == 0 {
                if let Some(t) = self.app.doc.near_cut(to / 2.0) {
                    self.past.push(format!("transition à {t:.2}"));
                    self.app.join(motion_core::TransitionKind::Roll, t);
                }
            }
        }
        if self.dice.up_to(3) == 0 {
            self.past.push("liste".into());
            self.app.insert(crate::doc::Element::List, None);
        }
        if self.dice.up_to(3) == 0 {
            // Une suite d'écrans, avec un point de plus, moins, ou ailleurs, dans ce qui était déjà là.
            let name = self.dice.one(&["3 choses à savoir", "Intro journal"]);
            self.past.push(format!("suite {name}"));
            let mut p = Project::fresh(a);
            p.lay((templates::ALL.iter().find(|t| t.name == name).unwrap().build)(a), 0.0, false);
            self.app.start(p, None);
            self.app.doc.sel = self.app.doc.project.series[0].screens[0].slots.first().map(|s| s.id);
        }
        if self.dice.up_to(2) == 0 {
            // Quelqu'un, avec quelques actions et une pose à la main.
            let all = motion_core::toon::people().len();
            self.app.insert(crate::doc::Element::Toon(self.dice.up_to(all)), None);
            for _ in 0..self.dice.up_to(4) {
                let a = self.dice.one(&motion_core::toon::Act::ALL).0;
                let (t, u) = (self.dice.unit() * 5.0, self.dice.unit() * 5.0);
                if let Some(p) = self.app.doc.layer_mut().and_then(crate::folk::toon_mut) {
                    p.put_act(t, motion_core::toon::Beat::new(0.0, a, false));
                    p.seize(u).lean = 12.0;
                }
            }
            self.app.library.tab = crate::ui::library::Tab::Folk;
            self.past.push("personnage".into());
        }
        if self.dice.up_to(3) == 0 {
            self.past.push("étalonnage".into());
            self.app.grade_space(true);
        }
        if self.dice.up_to(3) == 0 {
            let long = 1 + self.dice.up_to(12);
            let pcm: Vec<[i16; 2]> = (0..8000 * long).map(|i| [((i as f64 * 0.2).sin() * 9000.0) as i16; 2]).collect();
            let a = Arc::new(motion_core::audio::Audio::decode("note", motion_core::audio::wav(&pcm, 8000)).unwrap());
            self.past.push(format!("son de {long} s"));
            self.app.doc.add_sound(a, None, 0.0);
        }
        if self.dice.up_to(2) == 0 {
            self.talk();
        }
    }

    /// Un texte inventé sur une vidéo ou un son du projet, ouvert dans « Paroles ».
    fn talk(&mut self) {
        use motion_core::script::{Bit, Kind, Script};
        use motion_core::Source;
        let p = &self.app.doc.project;
        let all: Vec<Source> = p.videos.keys().map(|v| Source::Video(*v)).chain(p.audios.keys().map(|a| Source::Sound(*a))).collect();
        if all.is_empty() {
            return;
        }
        let of = self.dice.one(&all);
        let (mut bits, mut from) = (Vec::new(), 0.0);
        while from < 12.0 {
            let kind = self.dice.one(&[Kind::Word, Kind::Word, Kind::Word, Kind::Hush, Kind::Noise]);
            let to = from + 0.02 + self.dice.unit() as f64 * 0.9;
            let text = if kind == Kind::Word { self.dice.one(&["oui", "Zurcher.", "été", "anticonstitutionnellement-long-mot-sans-fin", "là ?"]) } else { "" };
            bits.push(Bit { kind, text: text.into(), from, to, said: [from, to] });
            from = to;
        }
        self.past.push(format!("paroles {of:?}"));
        self.app.doc.learn(of, Script { span: [0.0, from], bits });
        self.app.open_words(of);
    }

    /// Retire ou remet des mots, sans passer par la souris.
    fn cut_words(&mut self) {
        let Some(of) = self.app.doc.project.scripts.keys().next().copied() else { return self.talk() };
        let of = if self.app.doc.project.videos.contains_key(&of) { motion_core::Source::Video(of) } else { motion_core::Source::Sound(of) };
        self.app.outside();
        let Some(page) = crate::words::Page::new(&self.app.doc.project, of) else { return };
        let (heard, gone): (Vec<usize>, Vec<usize>) = (0..page.times.len()).partition(|i| page.heard(*i));
        let back = self.dice.up_to(3) == 0;
        let mut which = if back { gone } else { heard };
        let from = self.dice.up_to(which.len());
        which.drain(..from);
        which.truncate(1 + self.dice.up_to(9));
        self.past.push(format!("{} {which:?} de {of:?}", if back { "remet" } else { "retire" }));
        if which.is_empty() {
        } else if back {
            self.app.restore_page(&page, &which);
        } else {
            self.app.cut_page(&page, &which);
        }
    }

    pub fn show(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        events.insert(0, Event::ModifiersChanged(modifiers));
        self.time += 0.016;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)), time: Some(self.time), events, focused: true, ..Default::default() };
        let (app, frame) = (&mut self.app, &mut self.frame);
        app.no_dialogs();
        _ = self.ctx.run_ui(input, |ui| eframe::App::ui(app, ui, frame));
    }

    fn spot(&mut self) -> Pos2 {
        let (x, y) = (self.dice.unit(), self.dice.unit());
        match self.dice.up_to(6) {
            // La timeline, les réglages, la bibliothèque, l'image, près du dernier clic (un menu s'y est ouvert), partout.
            0 | 1 => pos2(200.0 + x * 1240.0, 500.0 + y * 350.0),
            2 => pos2(1125.0 + x * 310.0, 50.0 + y * 440.0),
            3 => pos2(x * 1125.0, 50.0 + y * 440.0),
            // Dans l'étalonnage : la zone, sur l'image, plus souvent que le reste.
            4 if self.app.color.open => pos2(450.0 + x * 500.0, 60.0 + y * 380.0),
            4 => self.at + vec2(x * 240.0 - 20.0, y * 320.0 - 20.0),
            _ => pos2(x * SCREEN.x, y * SCREEN.y),
        }
    }

    fn act(&mut self) {
        if !self.app.open {
            self.open();
        }
        let held = match self.dice.up_to(8) {
            0 => Modifiers::SHIFT,
            1 => Modifiers::COMMAND | Modifiers::CTRL,
            2 => Modifiers::ALT,
            _ => Modifiers::NONE,
        };
        let press = |pos, button, pressed| Event::PointerButton { pos, button, pressed, modifiers: held };
        match self.dice.up_to(12) {
            0..=4 => {
                let p = self.spot();
                let b = if self.dice.up_to(5) == 0 { PointerButton::Secondary } else { PointerButton::Primary };
                let n = if self.dice.up_to(6) == 0 { 2 } else { 1 };
                self.past.push(format!("clic {b:?} ×{n} {:.0},{:.0} {held:?}", p.x, p.y));
                self.at = p;
                self.show(vec![Event::PointerMoved(p)], held);
                for _ in 0..n {
                    self.show(vec![press(p, b, true)], held);
                    self.show(vec![press(p, b, false)], held);
                }
            }
            5..=7 => {
                let (a, b) = (self.spot(), self.spot());
                self.past.push(format!("glisser {:.0},{:.0} → {:.0},{:.0} {held:?}", a.x, a.y, b.x, b.y));
                self.at = b;
                self.show(vec![Event::PointerMoved(a)], held);
                self.show(vec![press(a, PointerButton::Primary, true)], held);
                for i in 1..=4 {
                    self.show(vec![Event::PointerMoved(a + (b - a) * (i as f32 / 4.0))], held);
                }
                // Une touche en plein geste, ou la souris qui sort de la fenêtre.
                match self.dice.up_to(12) {
                    0 => self.key(),
                    1 => self.show(vec![Event::PointerGone], held),
                    _ => {}
                }
                self.show(vec![press(b, PointerButton::Primary, false)], held);
            }
            8 | 9 => self.key(),
            10 => {
                let s = self.dice.one(&["12", "-3", "0", "é", "a\u{301}", "👩‍👩‍👧", " ", "1e9", "Zurcher", ",5", "\u{200F}م"]);
                self.past.push(format!("texte {s:?}"));
                self.show(vec![Event::Text(s.into())], Modifiers::NONE);
            }
            _ if self.dice.up_to(5) == 0 => {
                // Une partie du montage, reposée comme un modèle.
                self.past.push("modèle à soi".into());
                self.app.outside();
                let ids = self.app.doc.chosen();
                if let Some(p) = self.app.doc.project.part_of_film(&ids) {
                    let p = Project::from_json(&p.to_json().unwrap()).unwrap();
                    let t = self.dice.unit() as f64 * 8.0;
                    self.app.model_ready(p, crate::own::To::Here(t));
                    self.app.dialog = crate::app::Dialog::None;
                }
                self.show(vec![], held);
            }
            _ if self.dice.up_to(3) == 0 => {
                self.cut_words();
                self.show(vec![], held);
            }
            _ if self.dice.up_to(3) == 0 => {
                let a = self.dice.one(&[Aspect::Wide, Aspect::Tall, Aspect::Square]);
                self.past.push(format!("format {a:?}"));
                self.app.reshape(a);
                self.show(vec![], held);
            }
            _ => {
                let y = self.dice.unit() * 400.0 - 200.0;
                self.past.push(format!("molette {y:.0} {held:?}"));
                self.show(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, y), phase: TouchPhase::Move, modifiers: held, source: MouseWheelSource::Wheel }], held);
            }
        }
    }

    fn key(&mut self) {
        use Key::*;
        let k = self.dice.one(&[
            A, B, C, D, E, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z, Space, Delete, Backspace, Escape, Enter, Tab, Home, End,
            ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Num0, Num9, Plus, Minus, Backslash, OpenBracket, CloseBracket, F2, Z, Z, Delete, V, V, K,
        ]);
        let m = self.dice.one(&[
            Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT, Modifiers::ALT, Modifiers::COMMAND | Modifiers::CTRL, Modifiers::COMMAND | Modifiers::CTRL,
            Modifiers::COMMAND | Modifiers::CTRL | Modifiers::SHIFT,
        ]);
        self.past.push(format!("touche {m:?} {k:?}"));
        let mut e = vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }];
        match k {
            C if m.command => e.push(Event::Copy),
            X if m.command => e.push(Event::Cut),
            V if m.command => e.push(Event::Paste("Collé\nsur deux lignes".into())),
            _ => {}
        }
        self.show(e, m);
        self.show(vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m }], Modifiers::NONE);
    }
}

#[test]
fn nothing_a_hand_can_do_closes_the_app() {
    let asked = std::env::var("SINGE").unwrap_or("1:2:150".into());
    let n: Vec<u64> = asked.split(':').map(|x| x.parse().unwrap()).collect();
    let mut bad = Vec::new();
    for seed in n[0]..n[0] + n[1] {
        eprintln!("graine {seed}");
        let mut m = Monkey::new(seed);
        for i in 0..n[2] {
            m.act();
            if m.app.fallen() {
                let last = m.past.iter().rev().take(12).rev().cloned().collect::<Vec<_>>().join("\n  ");
                eprintln!("### graine {seed}, geste {i}, après {}\n  {last}", m.past[0]);
                bad.push(seed);
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Lâcher un clip posé par-dessus un modèle entier.
#[test]
fn letting_go_of_a_clip_never_closes_the_app() {
    let none = Modifiers::NONE;
    let press = |k, m| vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }];
    let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
    let ways: [(&str, Vec<Vec<Event>>); 4] = [
        ("supprimer", vec![press(Key::Delete, none)]),
        ("échap", vec![press(Key::Escape, none)]),
        ("annuler", vec![press(Key::Z, ctrl)]),
        ("couper", vec![vec![Event::Cut]]),
    ];
    let mut bad = 0;
    for (name, events) in ways {
        let mut m = Monkey::new(3);
        let t = templates::ALL.iter().find(|t| (t.build)(Aspect::Wide).scenes.len() > 2).unwrap();
        m.app.start((t.build)(Aspect::Wide), None);
        let v = Video::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/images-b.mp4")).unwrap();
        m.show(vec![], none);
        m.app.add(Media::Video(Arc::new(v)), None, None);
        m.show(vec![], none);
        let id = m.app.doc.sel.unwrap();
        m.app.doc.choose(Some(id));
        m.show(vec![], none);
        let held = if name == "annuler" { ctrl } else { none };
        events.into_iter().for_each(|e| m.show(e, held));
        eprintln!("{name} → {} (choisi {:?})", if !m.app.fallen() { "bien" } else { "FERMÉ" }, m.app.doc.sel);
        bad += m.app.fallen() as u32;
    }
    assert_eq!(bad, 0);
}

/// Sur un clavier français, Q est juste sous A.
#[test]
fn a_missed_select_all_does_not_quit() {
    let m = Monkey::new(1);
    let quits = m.ctx.options(|o| o.quit_shortcuts.len());
    assert_eq!(quits, cfg!(target_os = "macos") as usize);
}

#[test]
fn an_error_never_closes_the_app_and_the_work_stays() {
    let mut m = Monkey::new(5);
    m.app.start(Project::fresh(Aspect::Wide), None);
    m.show(vec![], Modifiers::NONE);
    m.app.doc.insert(crate::doc::Element::Title, None, 0.0);
    m.app.doc.commit();
    let work = m.app.doc.project.clone();
    // Une erreur isolée ne coûte rien.
    m.app.traps = 1;
    (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
    assert!(m.app.fallen() && m.app.open && m.app.doc.project == work);
    // Une erreur qui revient toujours ramène à l'accueil, et le travail s'y retrouve.
    m.app.traps = 12;
    (0..14).for_each(|_| m.show(vec![], Modifiers::NONE));
    assert!(!m.app.open && m.app.home.recovery);
}

/// Un style ajouté seul se pose sur le clip ; tout un paquet attend dans « Mes styles ».
#[test]
fn a_new_style_is_worn_at_once() {
    use motion_core::grade::Cube;
    let mut m = Monkey::new(7);
    m.app.start(Project::fresh(Aspect::Wide), None);
    let v = Video::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/images-b.mp4")).unwrap();
    m.app.add(Media::Video(Arc::new(v)), None, None);
    let id = m.app.doc.sel.unwrap();
    m.app.grade_space(true);
    m.show(vec![], Modifiers::NONE);
    let cube = |name: &str, k: f32| (format!("/nulle/part/{name}.cube").into(), Cube::of(name, 2, |c| c.map(|v| v * k)));
    m.app.styles_kept(vec![cube("Zèbre", 0.5)], vec![]);
    m.show(vec![], Modifiers::NONE);
    let g = m.app.doc.grade_of(id);
    assert_eq!((g.steps.len(), g.steps[0].name.as_str()), (1, "Zèbre"));
    assert!(m.app.doc.project.luts.contains_key(&g.steps[0].recipe.lut.unwrap().id));
    m.app.styles_kept(vec![cube("Alpha", 0.7), cube("Bêta", 0.8)], vec![]);
    (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
    assert_eq!(m.app.doc.grade_of(id), g);
    assert!(!m.app.fallen());
}

/// En changeant de piste, des clips gardent leur début, même si la main dévie ; poussés pour de bon, ils partent.
#[test]
fn clips_keep_their_start_when_they_change_track() {
    use motion_core::{Kind, Layer, ShapeKind, ShapeProps};
    let mut m = Monkey::new(5);
    let mut p = Project::fresh(Aspect::Wide);
    let shape = |id, a, b| Layer::new(id, "forme", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 60.0, 60.0)), a, b);
    // Un début qui ne tombe ni sur la grille, ni sur un repère.
    p.scenes[0].layers = vec![shape(901, 0.0, 9.0), shape(902, 3.013, 5.0), shape(903, 3.013, 5.0)];
    p.next_id = 950;
    m.app.start(p, None);
    (0..4).for_each(|_| m.show(vec![], Modifiers::NONE));
    for many in [false, true] {
        for (dx, held, stays) in [(12.0, Modifiers::NONE, true), (-15.0, Modifiers::NONE, true), (60.0, Modifiers::NONE, false), (12.0, Modifiers::SHIFT, false)] {
            m.app.doc.choose_many(if many { vec![902, 903] } else { vec![] });
            m.show(vec![], Modifiers::NONE);
            let row = |m: &Monkey| crate::track::places(&m.app.doc.project).iter().find(|p| p.id == 903).unwrap().row;
            let (z, from) = (m.app.timeline.zones.unwrap(), row(&m));
            let a = z.place(4.0, from);
            let b = pos2(a.x + dx, z.place(4.0, from + 1).y);
            let press = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
            m.show(vec![Event::PointerMoved(a)], Modifiers::NONE);
            m.show(vec![press(a, true, Modifiers::NONE)], Modifiers::NONE);
            for i in 1..=4 {
                m.show(vec![Event::PointerMoved(a + (b - a) * (i as f32 / 4.0))], held);
            }
            let start = m.app.doc.project.layer(903).unwrap().start;
            assert_eq!(row(&m), from + 1, "{many} {dx}");
            assert_eq!((start - 3.013).abs() < 1e-3, stays, "{many} {dx} {held:?} : {start}");
            m.show(vec![press(b, false, held)], held);
            m.app.doc.undo();
            (0..2).for_each(|_| m.show(vec![], Modifiers::NONE));
        }
    }
}
