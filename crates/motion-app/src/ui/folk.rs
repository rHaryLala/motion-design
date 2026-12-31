//! Un personnage : son allure, ce qu'il fait, ce qu'il ressent, et ses poses faites à la main.

use super::inspector::{LABEL, choice, color_row, key_button, label, num, section, wide_button};
use super::timeline::Axis;
use crate::app::App;
use crate::folk::{toon, toon_mut};
use crate::theme::*;
use eframe::egui::*;
use motion_core::toon::{self, Act, Beat, Eyes, HAIRS, Hair, Held, Looks, Mood, Outfit, Part, SKINS, ToonProps, mirrored};
use motion_core::{Color, Fill, Layer, Within};

const HAIR: [(Hair, &str); 9] = [
    (Hair::Short, "Courts"),
    (Hair::Afro, "Afro"),
    (Hair::Curly, "Bouclés"),
    (Hair::Braids, "Tresses"),
    (Hair::Tail, "Queue de cheval"),
    (Hair::Bun, "Chignon"),
    (Hair::Long, "Longs"),
    (Hair::Bob, "Carré"),
    (Hair::Bald, "Sans cheveux"),
];
const EYES: [(Eyes, &str); 3] = [(Eyes::Round, "Ronds"), (Eyes::Almond, "En amande"), (Eyes::Small, "Petits")];
const OUTFIT: [(Outfit, &str); 4] = [(Outfit::Shirt, "T-shirt et pantalon"), (Outfit::Suit, "Costume"), (Outfit::Dress, "Robe"), (Outfit::Gown, "Toge de diplômé")];
const HELD: [(Held, &str); 5] = [(Held::Nothing, "Rien"), (Held::Mic, "Un micro"), (Held::Book, "Une Bible"), (Held::Phone, "Un téléphone"), (Held::Diploma, "Un diplôme")];

/// Ce qui touche aux voix : aucune, un semblant, ou un des sons de la vidéo.
#[derive(Clone, Copy, PartialEq)]
enum Voice {
    None,
    Pretend,
    Sound(u64),
}

/// Il parle tout le temps, ou jamais.
const ALWAYS: [f32; 2] = [-36000.0, 36000.0];

pub(super) fn panel(app: &mut App, ui: &mut Ui, l: &mut Layer, t: f64, sw: &[Color]) {
    let (id, start, long) = (l.id, l.start, l.len() as f32);
    let t = t as f32;
    let mut keep = (false, false);
    let mut go: Option<f64> = None;
    let mut main = l.fill.c1.v;
    let Some(p) = toon_mut(l) else { return };
    section(ui, "Personnage", |ui| {
        looks(ui, &mut p.looks, &mut main, sw);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 6.0) / 2.0;
            if ui.add_sized([w, 28.0], Button::new("Au hasard")).on_hover_text("Quelqu'un d'autre, avec les mêmes actions").clicked() {
                p.seed = p.seed.wrapping_add(1);
                (p.looks, main) = toon::random(p.seed);
            }
            keep.0 = ui.add_sized([w, 28.0], Button::new("Garder")).on_hover_text("Le range dans « Mes personnages », pour tous tes projets").clicked();
        });
    });
    section(ui, "Actions", |ui| {
        ui.label(weak("Chaque action dure jusqu'à la suivante.").size(12.0));
        acts(ui, p, t, long, &mut go);
    });
    section(ui, "Expressions", |ui| moods(ui, p, t, long, &mut go));
    section(ui, "Pose à la main", |ui| keep.1 = pose(ui, p, t, &mut app.stage.rig));
    section(ui, "Voix", |ui| {
        let sounds: Vec<(u64, String)> = app.doc.project.sounds.iter().filter_map(|s| Some((s.id, app.doc.project.audios.get(&s.audio)?.name.clone()))).collect();
        let mut list = vec![(Voice::None, "Il se tait"), (Voice::Pretend, "Il fait semblant de parler")];
        list.extend(sounds.iter().map(|s| (Voice::Sound(s.0), s.1.as_str())));
        let known = p.voice.filter(|v| sounds.iter().any(|s| s.0 == *v));
        let mut now = known.map_or(if p.talks.is_empty() { Voice::None } else { Voice::Pretend }, Voice::Sound);
        if choice(ui, "Sa bouche", &mut now, &list) {
            p.voice = if let Voice::Sound(id) = now { Some(id) } else { None };
            p.talks = if now == Voice::Pretend { vec![ALWAYS] } else { Vec::new() };
        }
        ui.label(weak(if sounds.is_empty() { "Ajoute un son ou une voix à ta vidéo : sa bouche pourra la suivre." } else { "Choisis un son : sa bouche s'ouvre quand on y parle." }).size(12.0));
    });
    if main != l.fill.c1.v {
        l.fill = Fill::solid(main);
    }
    if keep.0 || keep.1 {
        // Ce qui vient de changer compte aussi.
        if let Some(own) = app.doc.scene_mut().layer_mut(id) {
            *own = l.clone();
        }
        if keep.0 { app.keep_person() } else { app.keep_act() }
    }
    if let Some(t) = go {
        app.seek(start + t);
    }
}

fn looks(ui: &mut Ui, l: &mut Looks, main: &mut Color, sw: &[Color]) {
    let mut grown = l.legs > 0.8;
    if segmented(ui, &mut grown, &[(true, "Adulte"), (false, "Enfant")]) {
        (l.legs, l.build, l.head) = if grown { (1.0, 1.0, 1.0) } else { (0.66, 0.85, 1.05) };
    }
    dots(ui, "Peau", &mut l.skin, &SKINS, sw);
    choice(ui, "Yeux", &mut l.eyes, &EYES);
    color_row(ui, "Iris", &mut l.iris, sw);
    choice(ui, "Cheveux", &mut l.hair, &HAIR);
    dots(ui, "Leur couleur", &mut l.hair_color, &HAIRS, sw);
    choice(ui, "Tenue", &mut l.outfit, &OUTFIT);
    color_row(ui, "Haut", main, sw);
    let low = match l.outfit {
        Outfit::Shirt | Outfit::Suit => "Pantalon",
        Outfit::Dress => "Ceinture",
        Outfit::Gown => "Étole",
    };
    color_row(ui, low, &mut l.low, sw);
    color_row(ui, "Chaussures", &mut l.shoes, sw);
    choice(ui, "À la main", &mut l.held, &HELD);
    switch(ui, "Lunettes", &mut l.glasses);
    switch(ui, "Toque de diplômé", &mut l.cap);
    switch(ui, "Barbe", &mut l.beard);
    switch(ui, "Cils", &mut l.lashes);
    switch(ui, "Boucles d'oreilles", &mut l.earrings);
    num(ui, "Tête", &mut l.head, 70.0..=140.0, 100.0, " %");
    num(ui, "Taille", &mut l.legs, 55.0..=130.0, 100.0, " %");
    num(ui, "Carrure", &mut l.build, 70.0..=170.0, 100.0, " %");
    (l.head, l.legs, l.build) = (l.head.within(0.5, 1.8), l.legs.within(0.4, 1.6), l.build.within(0.5, 2.2));
}

/// Des couleurs toutes prêtes, puis n'importe laquelle.
fn dots(ui: &mut Ui, name: &str, c: &mut Color, list: &[Color], sw: &[Color]) {
    ui.horizontal(|ui| {
        label(ui, name, LABEL);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for (i, x) in list.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                ui.painter().circle(r.center(), 8.0, c32(*x), Stroke::new(1.0, Color32::from_gray(90)));
                if *x == *c || resp.hovered() {
                    ui.painter().circle_stroke(r.center(), 9.5, Stroke::new(1.5, if *x == *c { LIME } else { WEAK }));
                }
                resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, *x == *c, format!("{name} {}", i + 1)));
                if resp.clicked() {
                    *c = *x;
                }
            }
            color_button(ui, c, sw, vec2(34.0, 20.0));
        });
    });
}

/// L'instant d'une ligne : clic pour y aller, glisser pour le changer.
fn moment(ui: &mut Ui, at: f32, lo: f32, hi: f32, go: &mut Option<f64>) -> Option<f32> {
    let mut x = at;
    let r = ui.add_sized([58.0, 24.0], DragValue::new(&mut x).speed(0.02).range(lo..=hi.max(lo)).max_decimals(2).min_decimals(1).suffix(" s"));
    if r.changed() {
        *go = Some(x as f64);
        return Some(x);
    }
    None
}

fn acts(ui: &mut Ui, p: &mut ToonProps, t: f32, long: f32, go: &mut Option<f64>) {
    let now = p.beat_at(t);
    let mut gone = None;
    for i in 0..p.acts.len() {
        let at = p.acts[i].at - p.skip;
        // Ce qui s'est joué avant le début du calque ne se voit plus.
        if p.acts.get(i + 1).is_some_and(|n| n.at - p.skip <= 0.0) {
            continue;
        }
        ui.push_id(("action", i), |ui| {
            ui.horizontal(|ui| {
                let r = Rect::from_min_size(ui.cursor().min, vec2(3.0, 24.0));
                if i == now {
                    ui.painter().rect_filled(r, 1, LIME);
                }
                ui.add_space(6.0);
                let (lo, hi) = (if i > 0 { p.acts[i - 1].at - p.skip + 0.05 } else { at.min(0.0) }, p.acts.get(i + 1).map_or(long, |n| n.at - p.skip - 0.05));
                if i == 0 {
                    ui.add_sized([58.0, 24.0], Label::new(weak("Début")));
                } else if let Some(x) = moment(ui, at, lo, hi, go) {
                    p.acts[i].at = x + p.skip;
                }
                let b = &mut p.acts[i];
                let side = b.act.sided();
                let w = (ui.available_width() - if side { 68.0 } else { 36.0 }).max(60.0);
                if b.act == Act::Own {
                    ui.add_sized([w, 24.0], Label::new(strong(format!("Mes poses ({})", b.poses.len()), 12.5)));
                } else {
                    ComboBox::from_id_salt("quoi").width(w).selected_text(b.act.label()).height(420.0).show_ui(ui, |ui| {
                        for (a, name) in Act::ALL {
                            ui.selectable_value(&mut b.act, a, name);
                        }
                    });
                }
                if side && icon_button(ui, Icon::Swap, if b.left { "Vers la gauche : clique pour changer de côté" } else { "Vers la droite : clique pour changer de côté" }).clicked() {
                    b.left = !b.left;
                }
                if p.acts.len() > 1 && icon_button(ui, Icon::Trash, "Retirer cette action").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        p.drop_act(i);
    }
    let mut new = None;
    menu(ui, "+ Une action ici", |ui| {
        for (a, name) in Act::ALL {
            if ui.button(name).clicked() {
                new = Some(a);
            }
        }
    });
    if let Some(a) = new {
        // Il continue du côté où il allait.
        let left = p.acts[p.beat_at(t)].left;
        p.put_act(t, Beat::new(0.0, a, left));
        *go = Some(t as f64 + 1e-4);
    }
}

/// Bouton large qui ouvre une liste.
fn menu(ui: &mut Ui, name: &str, f: impl FnOnce(&mut Ui)) {
    let r = ui.add(Button::new(name).min_size(vec2(ui.available_width(), 28.0)));
    Popup::menu(&r).show(|ui| {
        ScrollArea::vertical().max_height(330.0).show(ui, f);
    });
}

fn moods(ui: &mut Ui, p: &mut ToonProps, t: f32, long: f32, go: &mut Option<f64>) {
    let mut gone = None;
    for i in 0..p.moods.len() {
        let at = p.moods[i].at - p.skip;
        if p.moods.get(i + 1).is_some_and(|n| n.at - p.skip <= 0.0) {
            continue;
        }
        ui.push_id(("expression", i), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let (lo, hi) = (if i > 0 { p.moods[i - 1].at - p.skip + 0.05 } else { at.min(0.0) }, p.moods.get(i + 1).map_or(long, |n| n.at - p.skip - 0.05));
                if i == 0 {
                    ui.add_sized([58.0, 24.0], Label::new(weak("Début")));
                } else if let Some(x) = moment(ui, at, lo, hi, go) {
                    p.moods[i].at = x + p.skip;
                }
                let w = (ui.available_width() - 36.0).max(60.0);
                let m = &mut p.moods[i];
                ComboBox::from_id_salt("quoi").width(w).selected_text(m.mood.label()).height(420.0).show_ui(ui, |ui| {
                    for (a, name) in Mood::ALL {
                        ui.selectable_value(&mut m.mood, a, name);
                    }
                });
                if p.moods.len() > 1 && icon_button(ui, Icon::Trash, "Retirer cette expression").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        p.moods.remove(i);
    }
    let mut new = None;
    menu(ui, "+ Une expression ici", |ui| {
        for (a, name) in Mood::ALL {
            if ui.button(name).clicked() {
                new = Some(a);
            }
        }
    });
    if let Some(m) = new {
        p.put_mood(t, m);
    }
}

/// Réglages fins de la pose de cet instant. Vrai si on garde l'action.
fn pose(ui: &mut Ui, p: &mut ToonProps, t: f32, rig: &mut bool) -> bool {
    ui.label(weak("Tire ses mains, ses pieds, sa tête ou ses hanches sur l'image : une pose se note à cet instant. Avance, tire encore : il passe de l'une à l'autre.").size(12.0));
    switch(ui, "Montrer les poignées", rig);
    let here = p.stance_at(t);
    ui.horizontal(|ui| {
        if key_button(ui, p.acts[p.beat_at(t)].act == Act::Own, here.is_some()) {
            match here {
                Some((i, k)) => p.drop_stance(i, k),
                None => _ = p.seize(t),
            }
        }
        ui.label(if p.stance_at(t).is_some() { "Une pose est notée ici" } else { "Aucune pose notée ici" });
    });
    let old = p.stance(t);
    let mut q = old;
    num(ui, "Tourné", &mut q.turn, -100.0..=100.0, 100.0, " %");
    num(ui, "Penché", &mut q.lean, -75.0..=75.0, 1.0, "°");
    num(ui, "Tête", &mut q.head, -50.0..=50.0, 1.0, "°");
    num(ui, "Accroupi", &mut q.crouch, 0.0..=175.0, 1.0, "");
    let mut up = -q.y;
    if num(ui, "En l'air", &mut up, 0.0..=400.0, 1.0, "") {
        q.y = -up.max(0.0);
    }
    num(ui, "Bascule", &mut q.roll, -180.0..=180.0, 1.0, "°");
    for (i, name) in [(0, "Main gauche"), (1, "Main droite")] {
        let mut kind = q.fingers[i].round();
        if choice(ui, name, &mut kind, &[(0.0, "Au repos"), (1.0, "Ouverte"), (2.0, "Doigt tendu")]) {
            q.fingers[i] = kind;
        }
    }
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 6.0) / 2.0;
        if ui.add_sized([w, 28.0], Button::new("Inverser")).on_hover_text("La même pose, dans un miroir").clicked() {
            let x = q.x;
            q = mirrored(&q);
            q.x = x;
        }
        if ui.add_sized([w, 28.0], Button::new("Se tenir droit")).on_hover_text("Revient debout, les bras le long du corps").clicked() {
            q = motion_core::toon::Pose { x: q.x, ..ToonProps::new(p.looks.clone(), p.seed).stance(0.0) };
        }
    });
    if q != old {
        *p.seize(t) = q;
    }
    let i = p.beat_at(t);
    let b = &mut p.acts[i];
    if b.act != Act::Own {
        return false;
    }
    if b.poses.len() > 1 {
        switch(ui, "Recommencer en boucle", &mut b.again);
        ui.label(weak("Pour une boucle sans à-coup, finis sur la pose du début.").size(12.0));
    }
    wide_button(ui, "Garder dans « Mes actions »")
}

/// Une poignée tenue : la pose de départ et la partie du corps.
#[derive(Clone, Copy)]
pub(super) struct Hold {
    pub part: Part,
    pub from: toon::Pose,
}

/// Les poignées du squelette, dans le plan du calque.
pub(super) fn grips(l: &Layer, t: f64) -> Option<toon::Joints> {
    Some(toon(l)?.joints(t as f32))
}

pub(super) fn tip(p: Part) -> &'static str {
    match p {
        Part::Head => "Tête",
        Part::Chest => "Buste",
        Part::Hips => "Hanches : les pieds ne bougent pas",
        Part::Hand(_) => "Main",
        Part::Elbow(_) => "Coude",
        Part::Foot(_) => "Pied",
        Part::Whole => "Le corps entier",
    }
}

/// Repères des actions, des expressions et des poses sur la barre d'un personnage. Chacun se tire.
pub(super) fn marks(app: &mut App, ui: &mut Ui, l: &Layer, bar: Rect, zone: Rect, ax: Axis) {
    let Some(p) = toon(l) else { return };
    #[derive(Clone, Copy, PartialEq)]
    enum What {
        Act(usize),
        Mood(usize),
        Pose(usize, usize),
    }
    let mut all: Vec<(What, f32, String)> = Vec::new();
    all.extend(p.acts.iter().enumerate().skip(1).map(|(i, b)| (What::Act(i), b.at - p.skip, b.act.label().to_string())));
    all.extend(p.moods.iter().enumerate().skip(1).map(|(i, m)| (What::Mood(i), m.at - p.skip, m.mood.label().to_string())));
    all.extend(p.stances().into_iter().map(|(i, k, t)| (What::Pose(i, k), t, "Pose".to_string())));
    let paint = ui.painter().with_clip_rect(zone.intersect(bar).intersect(ui.clip_rect()));
    let mut change: Option<(What, f32)> = None;
    for (what, t, name) in &all {
        if *t < 0.0 || *t > l.len() as f32 {
            continue;
        }
        let x = ax.x(l.start + *t as f64);
        let pose = matches!(what, What::Pose(..));
        let c = match what {
            What::Act(_) => pos2(x, bar.center().y),
            What::Mood(_) => pos2(x, bar.top() + 6.0),
            What::Pose(..) => pos2(x, bar.bottom() - 6.0),
        };
        if !zone.contains(c) {
            continue;
        }
        let q = Rect::from_center_size(c, if let What::Act(_) = what { vec2(9.0, bar.height()) } else { Vec2::splat(13.0) });
        let key = match what {
            What::Act(i) => (0, *i, 0),
            What::Mood(i) => (1, *i, 0),
            What::Pose(i, k) => (2, *i, *k),
        };
        let k = ui.interact(q, ui.scope_id().with(("perso", l.id, key)), Sense::click_and_drag());
        let hot = k.hovered() || k.dragged();
        match what {
            What::Act(_) => {
                paint.vline(x, bar.y_range(), Stroke::new(if hot { 3.0 } else { 1.5 }, if hot { LIME } else { DARK }));
                paint.text(pos2(x + 5.0, bar.center().y), Align2::LEFT_CENTER, name, FontId::new(10.5, bold()), DARK);
            }
            What::Mood(_) => _ = paint.circle(c, if hot { 5.0 } else { 3.5 }, Color32::WHITE, Stroke::new(1.0, DARK)),
            What::Pose(..) => {
                let here = (app.time - l.start - *t as f64).abs() < 0.045;
                let q = Rect::from_center_size(c, Vec2::splat(if hot { 15.0 } else { 12.0 }));
                icon(&paint, q, Icon::DiamondFull, if here { LIME } else { Color32::WHITE });
                icon(&paint, q, Icon::Diamond, DARK);
            }
        }
        let mouse = ui.ctx().pointer_latest_pos().map_or(x, |m| m.x);
        if k.drag_started() {
            app.doc.commit();
            app.doc.choose(Some(l.id));
            let press = ui.input(|i| i.pointer.press_origin()).map_or(mouse, |m| m.x);
            ui.data_mut(|d| d.insert_temp(k.id, x - press));
        }
        if k.dragged() {
            let off = ui.data(|d| d.get_temp::<f32>(k.id)).unwrap_or_default();
            change = Some((*what, (ax.t(mouse + off) - l.start) as f32));
        }
        if k.clicked() {
            app.doc.choose(Some(l.id));
            app.seek(l.start + *t as f64 + if pose { 0.0 } else { 1e-3 });
        }
        k.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(format!("{name} : clic pour y aller, glisser pour décaler"));
    }
    let Some((what, t)) = change else { return };
    let long = l.len() as f32;
    let Some(p) = app.doc.scene_mut().layer_mut(l.id).and_then(toon_mut) else { return };
    let (skip, gap) = (p.skip, 0.05);
    // Deux repères ne se croisent pas.
    let keep = |t: f32, lo: Option<f32>, hi: Option<f32>| (t + skip).within(lo.map_or(skip, |v| v + gap), hi.map_or(long + skip, |v| v - gap));
    match what {
        What::Act(i) if i < p.acts.len() => p.acts[i].at = keep(t, Some(p.acts[i - 1].at), p.acts.get(i + 1).map(|b| b.at)),
        What::Mood(i) if i < p.moods.len() => p.moods[i].at = keep(t, Some(p.moods[i - 1].at), p.moods.get(i + 1).map(|b| b.at)),
        What::Pose(i, k) if p.acts.get(i).is_some_and(|b| k < b.poses.len()) => {
            let b = &mut p.acts[i];
            let lo = if k > 0 { b.at + b.poses[k - 1].at } else { b.at - gap };
            let hi = b.poses.get(k + 1).map(|s| b.at + s.at);
            b.poses[k].at = (keep(t, Some(lo), hi) - b.at).max(0.0);
            if k == 0 {
                b.ease = b.ease.min(b.poses[0].at);
            }
        }
        _ => {}
    }
}
