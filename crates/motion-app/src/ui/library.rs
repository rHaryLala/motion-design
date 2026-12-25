//! Bibliothèque : tout ce qu'on peut glisser sur l'image ou dans la timeline.

use super::home::{round_corners, template_image};
use crate::app::{App, Pick};
use crate::doc::{Doc, Drag, Effect, Element};
use crate::theme::*;
use eframe::egui::*;
use motion_core::presets::{LoopPreset, Preset};
use motion_core::{
    Aspect, Color, DecorStyle, Fill, Kind, Pace, PhotoLook, Project, Ramp, Scene, ShapeKind, templates,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    Scenes,
    #[default]
    Elements,
    Motion,
    Effects,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    moment: Moment,
    demos: HashMap<String, Arc<Project>>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Moment {
    #[default]
    Enter,
    Loop,
    Exit,
}

const TILE: (f32, f32) = (150.0, 104.0);
const FPS: f64 = 20.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    Frame::new().inner_margin(Margin { left: 12, right: 6, top: 10, bottom: 0 }).show(ui, |ui| {
        let tabs = [(Tab::Scenes, "Scènes"), (Tab::Elements, "Éléments"), (Tab::Motion, "Animer"), (Tab::Effects, "Effets")];
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width() - 6.0);
            segmented(ui, &mut app.library.tab, &tabs);
        });
        ScrollArea::vertical().id_salt(app.library.tab as u8).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            match app.library.tab {
                Tab::Scenes => scenes(app, ui),
                Tab::Elements => elements(app, ui),
                Tab::Motion => motion(app, ui),
                Tab::Effects => effects(app, ui),
            }
            ui.add_space(12.0);
        });
    });
}

fn hint(ui: &mut Ui, s: &str) {
    ui.add(Label::new(weak(s).size(12.0)).wrap());
}

fn scenes(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un modèle dans la bande des scènes, ou clique pour l'ajouter après la scène affichée.");
    let a = app.doc.aspect();
    let cols = if a == Aspect::Wide { 2 } else { 3 };
    for g in templates::GROUPS {
        ui.add_space(4.0);
        ui.label(strong(g, 13.5));
        let list: Vec<usize> = (0..templates::ALL.len()).filter(|i| templates::ALL[*i].group == g).collect();
        let gap = 8.0;
        let w = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).floor();
        let h = (w * a.size().1 as f32 / a.size().0 as f32).round();
        for row in list.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &i in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, h + 18.0), Sense::click_and_drag());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let img = Rect::from_min_size(r.min, vec2(w, h));
                    template_image(app, i, a, img, resp.hovered(), ui.painter());
                    round_corners(ui.painter(), img, 6.0, PANEL);
                    caption(ui, r, img, templates::ALL[i].name, resp.hovered());
                    act(app, ui, &resp, Drag::Template(i), templates::ALL[i].about);
                }
            });
        }
    }
}

fn elements(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un élément sur l'image, ou clique pour le poser au centre.");
    ui.add_space(2.0);
    imports(app, ui);
    group(app, ui, "Texte", &[Element::Title, Element::Text, Element::Ticker].map(Drag::Element));
    let shapes: Vec<Drag> = ShapeKind::ALL.iter().map(|s| Drag::Element(Element::Shape(s.0))).collect();
    group(app, ui, "Formes", &shapes);
    let mut decors: Vec<Drag> = DecorStyle::ALL.iter().map(|d| Drag::Element(Element::Decor(d.0))).collect();
    decors.push(Drag::Element(Element::Globe));
    group(app, ui, "Décors animés", &decors);
    let objects: Vec<Drag> = (0..templates::OBJECTS.len()).map(|i| Drag::Element(Element::Object(i))).collect();
    group(app, ui, "Objets détourés", &objects);
}

/// Trois grands boutons pour faire entrer ses propres fichiers.
fn imports(app: &mut App, ui: &mut Ui) {
    let list = [
        ("Photo", Icon::Image, "PNG transparent, JPG, WebP"),
        ("Vidéo", Icon::Film, "MP4, MOV, MKV"),
        ("Son", Icon::Note, "MP3, WAV, M4A, OGG, FLAC"),
    ];
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let w = ((ui.available_width() - 12.0) / 3.0).max(40.0);
        for (i, (name, pic, files)) in list.into_iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 62.0), Sense::click());
            let hot = resp.hovered();
            ui.painter().rect_filled(r, 8, if hot { HOVER } else { CARD });
            ui.painter().rect_stroke(r, 8, Stroke::new(1.0, if hot { LIME } else { LINE }), StrokeKind::Inside);
            let c = if hot { LIME } else { TEXT };
            icon(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 10.0), Vec2::splat(24.0)), pic, c);
            let f = FontId::new(12.5, bold());
            ui.painter().text(r.center_bottom() - vec2(0.0, 13.0), Align2::CENTER_CENTER, name, f, c);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Importer : {name}")));
            let tip = format!("{files}. Tu peux aussi glisser le fichier depuis l'Explorateur.");
            if resp.on_hover_text(tip).clicked() {
                match i {
                    0 => app.ask_media(None, Pick::Photo),
                    1 => app.ask_media(None, Pick::Video),
                    _ => app.ask_sound(None),
                }
            }
        }
    });
}

fn motion(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse une animation sur un calque, dans l'image ou dans la timeline.");
    segmented(ui, &mut app.library.moment, &[(Moment::Enter, "Entrée"), (Moment::Loop, "Boucle"), (Moment::Exit, "Sortie")]);
    let list: Vec<Drag> = match app.library.moment {
        Moment::Enter => Preset::ALL.iter().map(|p| Drag::Enter(*p)).collect(),
        Moment::Exit => Preset::ALL.iter().map(|p| Drag::Exit(*p)).collect(),
        Moment::Loop => LoopPreset::ALL.iter().map(|p| Drag::Loop(*p)).collect(),
    };
    group(app, ui, "", &list);
}

fn effects(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un effet sur un calque. Ses réglages apparaissent ensuite à droite.");
    let group_of = |e: Effect| match e {
        Effect::Cut | Effect::Print | Effect::Mono => 1,
        e if e.paces() => 2,
        _ => 0,
    };
    for (i, title) in ["Pour tous les calques", "Pour les photos et les vidéos", "Pour les vidéos"].into_iter().enumerate() {
        let list: Vec<Drag> = Effect::ALL.iter().filter(|e| group_of(e.0) == i).map(|e| Drag::Effect(e.0)).collect();
        group(app, ui, title, &list);
    }
}

fn group(app: &mut App, ui: &mut Ui, title: &str, items: &[Drag]) {
    ui.add_space(4.0);
    if !title.is_empty() {
        ui.label(strong(title, 13.5));
    }
    let gap = 8.0;
    let cols = (ui.available_width() / 92.0).floor().clamp(2.0, 5.0);
    let w = ((ui.available_width() - gap * (cols - 1.0)) / cols).floor();
    let h = (w * TILE.1 / TILE.0).round();
    for row in items.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in row {
                tile(app, ui, *item, vec2(w, h));
            }
        });
    }
}

fn caption(ui: &Ui, r: Rect, img: Rect, s: &str, on: bool) {
    if on {
        ui.painter().rect_stroke(img, 6, Stroke::new(1.5, LIME), StrokeKind::Inside);
    }
    let p = ui.painter().with_clip_rect(r.expand(3.0).intersect(ui.clip_rect()));
    let c = if on { TEXT } else { WEAK };
    p.text(pos2(img.center().x, img.bottom() + 9.0), Align2::CENTER_CENTER, s, FontId::proportional(11.0), c);
}

/// Clic ou début de glissement sur une tuile.
fn act(app: &mut App, ui: &Ui, resp: &Response, item: Drag, tip: &str) {
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, item.label()));
    resp.dnd_set_drag_payload(item);
    if resp.hovered() && !DragAndDrop::has_any_payload(ui.ctx()) {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
        if !tip.is_empty() {
            resp.clone().on_hover_text(tip);
        }
    }
    if resp.clicked() {
        app.use_item(item);
    }
}

fn tile(app: &mut App, ui: &mut Ui, item: Drag, size: Vec2) {
    let (r, resp) = ui.allocate_exact_size(size + vec2(0.0, 18.0), Sense::click_and_drag());
    if !ui.is_rect_visible(r) {
        return;
    }
    let img = Rect::from_min_size(r.min, size);
    let label = item.label();
    let key = format!("demo:{item:?}");
    let p = app.library.demos.entry(key.clone()).or_insert_with(|| Arc::new(demo(item))).clone();
    let w = (size.x * app.ppp) as u32;
    let mut tex = {
        let p = p.clone();
        app.thumbs.get(&app.engine, &format!("{key}:{w}"), || (p, still(item), w))
    };
    let moves = !matches!(item, Drag::Effect(e) if e != Effect::Shine && !e.paces())
        && !matches!(item, Drag::Element(Element::Shape(_) | Element::Object(_) | Element::Title | Element::Text));
    if resp.hovered() && moves {
        let n = (p.duration() * FPS) as usize;
        for k in 0..n {
            let p = p.clone();
            app.thumbs.get(&app.engine, &format!("{key}:{w}:{k}"), || (p, k as f64 / FPS, w));
        }
        let k = (ui.input(|i| i.time) * FPS) as usize % n.max(1);
        if let Some(t) = app.thumbs.peek(&format!("{key}:{w}:{k}")) {
            tex = Some(t.clone());
        }
        ui.ctx().request_repaint();
    }
    ui.painter().rect_filled(img, 0, CARD);
    if let Some(t) = tex {
        ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    round_corners(ui.painter(), img, 6.0, PANEL);
    let short = label.split_once(" : ").map_or(label.as_str(), |x| x.1);
    caption(ui, r, img, short, resp.hovered());
    act(app, ui, &resp, item, "");
}

const DEMO: f64 = 1.7;

/// Instant montré à l'arrêt : au milieu du mouvement pour une animation.
fn still(item: Drag) -> f64 {
    match item {
        Drag::Enter(Preset::Fade | Preset::Blur) => 0.42,
        Drag::Enter(_) => 0.3,
        Drag::Exit(_) => 1.35,
        Drag::Loop(_) => 0.35,
        Drag::Effect(Effect::Shine) => 0.45,
        Drag::Effect(Effect::Fast) => 0.27,
        _ => 0.9,
    }
}

/// Une balle et sa traînée, serrée au ralenti, étirée en accéléré.
fn pace(p: Project, e: Effect) -> Project {
    let mut d = Doc::new(p, None);
    let (w, y) = (TILE.0 * 3.0, TILE.1 * 1.5);
    let (left, right) = (-60.0, w + 60.0);
    // À chaque instant, la place de la balle et l'écart entre deux traces.
    let mut path: Vec<(f64, f32, f32)> = Vec::new();
    match e {
        Effect::Ramp(kind) => {
            let ramp = Ramp { force: 0.6, ..Ramp::new(kind, 0.0, 3.0, None) };
            let c = Pace { speed: 1.0, ramp: Some(ramp) }.course();
            let (a, b) = (c.screen(0.0), c.screen(3.0));
            for k in 0..=48 {
                let u = c.file(a + (b - a) * k as f64 / 48.0);
                let gap = 30.0 * c.speed(u) as f32 + 6.0;
                path.push((DEMO * k as f64 / 48.0, left + (right - left) * (u / 3.0) as f32, gap));
            }
        }
        Effect::Slow => path.extend([(0.0, w * 0.42, 26.0), (DEMO, w * 0.74, 26.0)]),
        _ => {
            let turn = DEMO / 3.0;
            for t in [0.0, turn, 2.0 * turn] {
                path.extend([(t, left, 74.0), (t + turn - 0.001, w + 360.0, 74.0)]);
            }
        }
    }
    for i in (0..5).rev() {
        d.insert(Element::Shape(ShapeKind::Ellipse), None, 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            s.size = motion_core::vec2(84.0, 84.0).into();
        }
        l.fill = Fill::solid(if i == 0 { Color::hex(0xD8F20A) } else { Color::hex(0xF4F4F6) });
        l.opacity = (if i == 0 { 1.0 } else { 0.42 - 0.08 * i as f32 }).into();
        (l.enter, l.exit) = (None, None);
        for (t, x, gap) in &path {
            let v = motion_core::vec2(x - i as f32 * gap, y);
            l.pos.keys.push(motion_core::Key { t: *t, v, ease: motion_core::Ease::Linear });
        }
    }
    d.project
}

/// Un objet devant son décor à gauche, et devant le damier du vide à droite.
fn cut_out(p: Project) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let mut block = |x0: f32, y0: f32, x1: f32, y1: f32, f: Fill| {
        d.insert(Element::Shape(ShapeKind::Rect), Some(motion_core::vec2((x0 + x1) / 2.0, (y0 + y1) / 2.0)), 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            s.size = motion_core::vec2(x1 - x0, y1 - y0).into();
        }
        l.pos = motion_core::vec2((x0 + x1) / 2.0, (y0 + y1) / 2.0).into();
        l.fill = f;
        (l.enter, l.exit) = (None, None);
    };
    block(0.0, 0.0, w / 2.0, h, Fill::linear(Color::hex(0x4E7FB8), Color::hex(0xD9A774), 90.0));
    let side = h / 6.0;
    for y in 0..6 {
        for x in (y % 2..(w / 2.0 / side) as i32 + 1).step_by(2) {
            let (x, y) = (w / 2.0 + x as f32 * side, y as f32 * side);
            block(x, y, (x + side).min(w), y + side, Fill::solid(Color::hex(0x3C3C46)));
        }
    }
    d.insert(Element::Object(5), None, 0.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Image(i) = &mut l.kind {
        i.size.map(|s| *s = motion_core::vec2(s.x * 1.5, s.y * 1.5));
        i.look = PhotoLook::default();
    }
    d.project
}

/// Petit projet qui montre un élément, une animation ou un effet.
fn demo(item: Drag) -> Project {
    let (w, h) = (TILE.0 as u32 * 3, TILE.1 as u32 * 3);
    let mut p = Project::empty("demo", w, h);
    let back = Fill::solid(Color::hex(0x26262D));
    p.scenes.push(Scene::new(1, "demo", DEMO, back));
    p.next_id = 2;
    if let Drag::Effect(e) = item
        && e.paces()
    {
        return pace(p, e);
    }
    if item == Drag::Effect(Effect::Cut) {
        return cut_out(p);
    }
    let mut d = Doc::new(p, None);
    let photo = matches!(item, Drag::Effect(Effect::Print | Effect::Mono | Effect::Cutout));
    let el = match item {
        Drag::Element(e) => e,
        _ if photo => Element::Object(2),
        _ => Element::Title,
    };
    let id = d.insert(el, None, 0.0);
    let fixed = matches!(item, Drag::Element(_));
    let l = d.layer_mut().unwrap();
    match &mut l.kind {
        Kind::Text(t) if !fixed => {
            t.text = "Abc".into();
            t.size = 130.0;
            l.fill = Fill::solid(Color::hex(0xF4F4F6));
        }
        Kind::Text(t) => t.size *= if t.ticker == 0.0 { 1.7 } else { 2.4 },
        Kind::Image(i) => {
            let k = if fixed { 1.45 } else { 1.35 };
            i.size.map(|s| *s = motion_core::vec2(s.x * k, s.y * k));
            if !fixed {
                i.look = PhotoLook::default();
            }
        }
        Kind::Shape(s) => {
            let k = if matches!(el, Element::Shape(ShapeKind::Cross)) { 2.6 } else { 1.5 };
            s.size.map(|s| *s = motion_core::vec2(s.x * k, s.y * k));
            if el == Element::Shape(ShapeKind::Line) {
                s.size.map(|s| s.y = 8.0);
            }
            if let Some(o) = &mut l.stroke {
                o.width = 7.0;
            }
        }
        Kind::Globe(g) => g.radius *= 1.35,
        Kind::Decor(c) => {
            (c.count, c.scale) = (c.count / 2 + 2, 2.2);
            l.fill = Fill::linear(Color::hex(0xFF5A2A), Color::hex(0xD8F20A), 0.0);
        }
    }
    if !fixed {
        d.apply(id, item, 0.0);
    }
    let l = d.layer_mut().unwrap();
    if let Some(m) = &mut l.enter {
        m.dur = 0.8;
    }
    if let Some(m) = &mut l.exit {
        m.dur = 0.8;
    }
    if let Some(m) = &mut l.repeat {
        m.speed = m.speed.max(0.6);
    }
    if let Some(s) = &mut l.shine {
        (s.delay, s.sweep) = (0.1, 0.8);
    }
    d.project
}
