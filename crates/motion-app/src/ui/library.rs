//! Bibliothèque : tout ce qu'on peut glisser sur l'image ou dans la timeline.

use super::{captions, words};
use super::home::{round_corners, template_image};
use crate::app::{App, Pick, Then};
use crate::doc::{Doc, Drag, Effect, Element, Media};
use crate::keys::say;
use crate::mine::Shape;
use crate::theme::*;
use eframe::egui::*;
use motion_core::kit::FAMILIES;
use motion_core::presets::{LoopPreset, Preset};
use motion_core::toon::{self, Act, Looks, Mood, Stance, ToonProps};
use motion_core::{
    Aspect, BannerStyle, Camera, Color, DecorStyle, Fill, Hook, Kind, Move, Pace, PhotoLook, Pose, Project, Ramp, Scene, Sfx, ShapeKind, Transition, TransitionKind, templates,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    Scenes,
    #[default]
    Elements,
    Folk,
    Passes,
    Motion,
    Effects,
    Sounds,
    Captions,
    Words,
}

pub struct State {
    pub tab: Tab,
    moment: Moment,
    /// Dans l'onglet des sons : ceux du logiciel, ou les siens.
    pub own: bool,
    /// Ce qu'on y cherche, et la famille ouverte.
    asked: String,
    family: usize,
    /// Une transition arrive avec son bruitage.
    pub noisy: bool,
    /// Place du panneau à l'écran.
    pub area: Option<Rect>,
    demos: HashMap<String, Arc<Project>>,
}

impl Default for State {
    fn default() -> State {
        State { tab: Tab::default(), moment: Moment::default(), own: false, asked: String::new(), family: 0, noisy: true, area: None, demos: HashMap::new() }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Moment {
    #[default]
    Enter,
    Loop,
    Exit,
    Camera,
}

const TILE: (f32, f32) = (150.0, 104.0);
const FPS: f64 = 20.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    app.library.area = Some(area);
    Frame::new().inner_margin(Margin { left: 12, right: 6, top: 10, bottom: 0 }).show(ui, |ui| {
        // Ce qu'on pose dans la vidéo, ce qui l'anime et l'habille, et ce qui y est dit.
        let tabs: [&[(Tab, &str)]; 3] = [
            &[(Tab::Scenes, "Modèles"), (Tab::Elements, "Éléments"), (Tab::Folk, "Personnages"), (Tab::Sounds, "Sons")],
            &[(Tab::Motion, "Animer"), (Tab::Effects, "Effets"), (Tab::Passes, "Transitions")],
            &[(Tab::Captions, "Sous-titres"), (Tab::Words, "Paroles")],
        ];
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width() - 6.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            tabs.iter().for_each(|row| _ = segmented(ui, &mut app.library.tab, row));
        });
        if matches!(app.library.tab, Tab::Captions | Tab::Words) && app.doc.inside() {
            ui.add_space(8.0);
            hint(ui, "Les sous-titres et les paroles suivent toute la vidéo, pas un seul bloc.");
            if ui.button("Revenir à la vidéo").clicked() {
                app.outside();
            }
            return;
        }
        if app.library.tab == Tab::Captions {
            return captions::tab(app, ui);
        }
        if app.library.tab == Tab::Words {
            return words::tab(app, ui);
        }
        let part = (app.library.tab as u8, app.library.own);
        ScrollArea::vertical().id_salt(part).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            match app.library.tab {
                Tab::Scenes => scenes(app, ui),
                Tab::Elements => elements(app, ui),
                Tab::Folk => folk(app, ui),
                Tab::Passes => passes(app, ui),
                Tab::Motion => motion(app, ui),
                Tab::Effects => effects(app, ui),
                Tab::Sounds => sounds(app, ui),
                Tab::Captions | Tab::Words => {}
            }
            ui.add_space(12.0);
        });
    });
    if app.over_mine(ui.ctx()) && ui.input(|i| !i.raw.hovered_files.is_empty()) {
        app.library.own = true;
        let r = area.shrink(5.0);
        ui.painter().rect(r, 8, DARK.gamma_multiply(0.8), Stroke::new(2.0, LIME), StrokeKind::Inside);
        let f = FontId::new(14.0, bold());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Garder dans « Mes sons »", f, LIME);
    }
}

fn hint(ui: &mut Ui, s: &str) {
    ui.add(Label::new(weak(say(s)).size(12.0)).wrap());
}

fn scenes(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un modèle sur la timeline, ou clique : ses calques se posent à la tête de lecture, au-dessus du reste.");
    let a = app.doc.aspect();
    let cols = if a == Aspect::Wide { 2 } else { 3 };
    models(app, ui, a, cols);
    for g in templates::GROUPS {
        ui.add_space(4.0);
        ui.label(strong(g, 13.5));
        if g == templates::ON_FILM {
            hint(ui, "Place la tête de lecture au bon moment, puis clique ou glisse sur l'image : ta vidéo continue dessous.");
        }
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
                    let t = &templates::ALL[i];
                    let cut = caption(ui, r, img, t.name, resp.hovered());
                    let tip = if cut { format!("{}\n{}", t.name, t.about) } else { t.about.into() };
                    act(app, ui, &resp, Drag::Template(i), &tip);
                }
            });
        }
    }
}

/// Ses propres modèles, avant ceux du logiciel.
fn models(app: &mut App, ui: &mut Ui, a: Aspect, cols: usize) {
    app.open_models();
    ui.add_space(4.0);
    ui.label(strong("Mes modèles", 13.5));
    let some = app.doc.chosen().iter().any(|id| app.doc.project.layer(*id).is_some());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let tip = "Il servira dans tous tes projets, avec ses images, ses animations et ses bruitages";
        if ui.button(if some { "Garder ce qui est choisi" } else { "Garder tout ce montage" }).on_hover_text(tip).clicked() {
            app.keep_model(None);
        }
        if ui.button("Ajouter un modèle reçu…").on_hover_text("Un fichier .hetsika que quelqu'un t'a donné. Tu peux aussi le lâcher dans la fenêtre.").clicked() {
            app.ask_models();
        }
    });
    if app.own.list.is_empty() {
        return hint(ui, "Choisis des calques dans la timeline, puis «\u{a0}Garder\u{a0}» : ils resteront ici d'un projet à l'autre.");
    }
    let gap = 8.0;
    let w = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).floor();
    let h = (w * a.size().1 as f32 / a.size().0 as f32).round();
    let list: Vec<u64> = app.own.list.iter().map(|m| m.id).collect();
    for row in list.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &id in row {
                let (r, resp) = ui.allocate_exact_size(vec2(w, h + 18.0), Sense::click_and_drag());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let img = Rect::from_min_size(r.min, vec2(w, h));
                super::home::model_image(app, id, a, img, resp.hovered(), ui.painter());
                round_corners(ui.painter(), img, 6.0, PANEL);
                let name = app.item_name(Drag::Model(id));
                caption(ui, r, img, &name, resp.hovered());
                let tip = crate::own::about(app, id);
                act(app, ui, &resp, Drag::Model(id), &tip);
                resp.context_menu(|ui| crate::own::menu(app, ui, id));
            }
        });
    }
}

fn elements(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un élément sur l'image, ou clique pour le poser au centre.");
    ui.add_space(2.0);
    imports(app, ui);
    group(app, ui, templates::GROUPS[0], &[Drag::Element(Element::Logo)]);
    group(app, ui, "Texte", &[Element::Title, Element::Text, Element::List, Element::Label, Element::Ticker].map(Drag::Element));
    group(app, ui, "Couleurs", &[Drag::Element(Element::Adjust)]);
    let names: Vec<Drag> = BannerStyle::ALL.iter().map(|b| Drag::Element(Element::Banner(b.0))).collect();
    group(app, ui, "Bandeaux de nom", &names);
    for (name, detail) in [("Formes", false), ("Détails d'affiche", true)] {
        let list = ShapeKind::ALL.iter().filter(|s| s.0.is_detail() == detail);
        let list: Vec<Drag> = list.map(|s| Drag::Element(Element::Shape(s.0))).collect();
        group(app, ui, name, &list);
    }
    let mut decors: Vec<Drag> = DecorStyle::ALL.iter().filter(|d| !d.0.is_place()).map(|d| Drag::Element(Element::Decor(d.0))).collect();
    decors.push(Drag::Element(Element::Globe));
    decors.insert(0, Drag::Element(Element::Ground));
    group(app, ui, "Fond et décors animés", &decors);
    let objects: Vec<Drag> = (0..templates::OBJECTS.len()).map(|i| Drag::Element(Element::Object(i))).collect();
    group(app, ui, "Objets détourés", &objects);
}

/// Tout pour raconter une histoire en dessin animé : des gens, ce qu'ils font, ce qu'ils ressentent, et où.
fn folk(app: &mut App, ui: &mut Ui) {
    app.folk.open();
    hint(ui, "Clique sur quelqu'un pour le poser. Tout se change à droite : peau, yeux, cheveux, tenue, taille…");
    let people: Vec<Drag> = (0..toon::people().len()).map(|i| Drag::Element(Element::Toon(i))).collect();
    let mine: Vec<Drag> = app.folk.people.iter().map(|p| Drag::Folk(p.id)).collect();
    if !mine.is_empty() {
        group(app, ui, "Mes personnages", &mine);
    }
    group(app, ui, "Personnages", &people);
    ui.add_space(6.0);
    ui.label(strong("Actions", 13.5));
    hint(ui, "Place la tête de lecture, puis clique : ton personnage le fait à partir de là, jusqu'à l'action suivante. Pour inventer la tienne, tire ses mains et ses pieds sur l'image.");
    let own: Vec<Drag> = app.folk.acts.iter().map(|a| Drag::Own(a.id)).collect();
    if !own.is_empty() {
        group(app, ui, "Mes actions", &own);
    }
    group(app, ui, "", &Act::ALL.map(|a| Drag::Act(a.0)));
    group(app, ui, "Expressions", &Mood::ALL.map(|m| Drag::Mood(m.0)));
    let places: Vec<Drag> = DecorStyle::ALL.iter().filter(|d| d.0.is_place()).map(|d| Drag::Element(Element::Decor(d.0))).collect();
    group(app, ui, "Lieux", &places);
    hint(ui, "Une photo ou une vidéo à toi, une couleur ou un dégradé font aussi un arrière-plan : voir « Éléments ».");
    group(app, ui, "Pour raconter", &[Element::Bubble, Element::Strip].map(Drag::Element));
}

/// Ce qu'on fait d'un personnage ou d'une action qu'on a gardés.
fn folk_menu(app: &mut App, ui: &mut Ui, item: Drag) {
    ui.set_min_width(210.0);
    let key = ui.scope_id().with(("nom", item));
    let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| app.item_name(item));
    let r = ui.add(TextEdit::singleline(&mut name).desired_width(200.0));
    let done = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if ui.button("Renommer").clicked() || done {
        app.rename_folk(item, name);
        ui.data_mut(|d| d.remove::<String>(key));
        return ui.close();
    }
    ui.data_mut(|d| d.insert_temp(key, name));
    ui.separator();
    let sure = ui.scope_id().with(("retirer", item));
    let asked = ui.data(|d| d.get_temp(sure)).unwrap_or(false);
    let b = ui.button(if asked { "Oui, le retirer de la liste" } else { "Retirer de la liste…" });
    if b.on_hover_text("Tes projets ne changent pas").clicked() {
        if asked {
            app.forget_folk(item);
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(sure, true));
    }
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
            if resp.on_hover_text(say(&tip)).clicked() {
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
    let film = app.library.moment == Moment::Camera;
    hint(ui, match film {
        true => "Clique sur un mouvement, ou glisse-le sur la timeline, à la seconde de ton choix : la caméra filme les calques qui sont dessous.",
        false => "Glisse une animation sur un calque, dans l'image ou dans la timeline.",
    });
    let all = [(Moment::Enter, "Entrée"), (Moment::Loop, "Boucle"), (Moment::Exit, "Sortie"), (Moment::Camera, "Caméra")];
    segmented(ui, &mut app.library.moment, &all);
    let list: Vec<Drag> = match app.library.moment {
        Moment::Enter => Preset::ALL.iter().map(|p| Drag::Enter(*p)).collect(),
        Moment::Exit => Preset::ALL.iter().map(|p| Drag::Exit(*p)).collect(),
        Moment::Loop => LoopPreset::ALL.iter().map(|p| Drag::Loop(*p)).collect(),
        Moment::Camera => Move::ALL.iter().map(|m| Drag::Camera(Some(m.0))).chain([Drag::Camera(None)]).collect(),
    };
    group(app, ui, "", &list);
}

fn effects(app: &mut App, ui: &mut Ui) {
    hint(ui, "Glisse un effet sur un calque. Ses réglages apparaissent ensuite à droite.");
    let group_of = |e: Effect| match e {
        Effect::Neat | Effect::Fine | Effect::Steady | Effect::Center | Effect::Wipe | Effect::Cut => 0,
        Effect::Marker | Effect::Echo => 2,
        Effect::Depth | Effect::Behind | Effect::Flash | Effect::Print | Effect::Mono | Effect::Polaroid | Effect::Torn | Effect::Brush => 3,
        e if e.paces() => 4,
        _ => 1,
    };
    let titles = ["Corriger une photo ou une vidéo", "Pour tous les calques", "Pour les textes", "Pour les photos et les vidéos", "Pour les vidéos"];
    for (i, title) in titles.into_iter().enumerate() {
        let list: Vec<Drag> = Effect::ALL.iter().filter(|e| group_of(e.0) == i).map(|e| Drag::Effect(e.0)).collect();
        group(app, ui, title, &list);
    }
}

fn passes(app: &mut App, ui: &mut Ui) {
    hint(ui, "Clique, ou glisse une transition sur la timeline : sur la coupe entre deux clips. Elle va toute seule à l'endroit le plus proche.");
    ui.add_space(2.0);
    switch(ui, "Avec son bruitage", &mut app.library.noisy);
    for (name, list) in TransitionKind::GROUPS {
        let list: Vec<Drag> = list.iter().map(|k| Drag::Pass(*k)).collect();
        group(app, ui, name, &list);
    }
}

fn sounds(app: &mut App, ui: &mut Ui) {
    app.open_mine();
    hint(ui, "Clique pour écouter. Glisse sur un titre ou sur une transition : le bruitage tombe au bon moment et le suit.");
    let n = app.mine.list.len();
    let own = if n > 0 { format!("Mes sons ({n})") } else { "Mes sons".into() };
    segmented(ui, &mut app.library.own, &[(false, "Du logiciel"), (true, &own)]);
    if !app.library.own {
        kit(app, ui);
        return;
    }
    ui.add_space(4.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let hot = resp.hovered();
    ui.painter().rect_filled(r, 8, if hot { HOVER } else { CARD });
    ui.painter().rect_stroke(r, 8, Stroke::new(1.0, if hot { LIME } else { LINE }), StrokeKind::Inside);
    let c = if hot { LIME } else { TEXT };
    let g = ui.painter().layout_no_wrap("Importer mes sons…".into(), FontId::new(13.0, bold()), c);
    let x = r.center().x - (g.size().x + 26.0) / 2.0;
    icon(ui.painter(), Rect::from_center_size(pos2(x + 9.0, r.center().y), Vec2::splat(18.0)), Icon::Plus, c);
    ui.painter().galley(pos2(x + 26.0, r.center().y - g.size().y / 2.0), g, c);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Importer mes sons"));
    if resp.on_hover_text("MP3, WAV, M4A, OGG, FLAC. Tu peux en choisir plusieurs.").clicked() {
        app.ask_mine();
    }
    if n == 0 {
        ui.add_space(4.0);
        hint(ui, "Tes sons restent ici d'un projet à l'autre. Tu peux aussi glisser des fichiers, ou un dossier entier, de l'Explorateur sur ce panneau.");
        return;
    }
    let list: Vec<Drag> = app.mine.list.iter().map(|m| Drag::Mine(m.id)).collect();
    group(app, ui, "", &list);
}

/// Les bruitages du logiciel : une famille à la fois, ou ce qu'on cherche dans toutes.
fn kit(app: &mut App, ui: &mut Ui) {
    ui.add_space(4.0);
    let e = TextEdit::singleline(&mut app.library.asked).hint_text("Chercher : clic, argent, montée…").desired_width(f32::INFINITY);
    ui.add(e);
    let asked = app.library.asked.trim().to_string();
    if asked.is_empty() {
        let now = &mut app.library.family;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (i, (name, _)) in FAMILIES.iter().enumerate() {
                ui.selectable_value(now, i, *name);
            }
        });
    }
    let shelves = if asked.is_empty() { FAMILIES[app.library.family].1.to_vec() } else { FAMILIES.iter().flat_map(|f| f.1).copied().collect() };
    let mut any = false;
    for g in shelves {
        let list: Vec<Drag> = Sfx::all().filter(|s| s.group() == g && s.answers(&asked)).map(Drag::Sfx).collect();
        if !list.is_empty() {
            any = true;
            group(app, ui, g, &list);
        }
    }
    if !any {
        ui.add_space(6.0);
        hint(ui, "Aucun bruitage à ce nom. Essaie un mot plus court, ou plus simple.");
    }
}

/// Onde d'un son, bouton pour le poser, et avancée de l'écoute.
fn sound_tile(app: &mut App, ui: &mut Ui, item: Drag, size: Vec2) {
    let (r, resp) = ui.allocate_exact_size(size + vec2(0.0, 18.0), Sense::click_and_drag());
    if !ui.is_rect_visible(r) {
        return;
    }
    let img = Rect::from_min_size(r.min, size);
    let q = Rect::from_min_size(img.right_top() + vec2(-24.0, 2.0), Vec2::splat(22.0));
    let add = ui.interact(q, resp.id.with("poser"), Sense::click());
    let hot = resp.hovered() || add.hovered();
    let name = app.mine.name(item);
    let p = ui.painter();
    p.rect_filled(img, 6, if hot { HOVER } else { CARD });
    let part = app.mine.ear.filter(|e| e.0 == item).map(|(_, since, secs)| (since.elapsed().as_secs_f64() / secs) as f32);
    let shape = app.mine.shapes.get(&item);
    let lost = matches!(shape, Some(Err(_)));
    if let Some(Ok(Shape { bars, secs })) = shape {
        // La durée tient dessous.
        let wave = Rect::from_min_max(img.min + vec2(8.0, 3.0), img.max - vec2(8.0, 14.0));
        let step = wave.width() / bars.len() as f32;
        for (i, v) in bars.iter().enumerate() {
            let x = wave.left() + (i as f32 + 0.5) * step;
            let h = (v.powf(0.7) * wave.height() * 0.5).max(0.75);
            let c = if part.is_some_and(|k| i as f32 / bars.len() as f32 <= k) { LIME } else { SOUND };
            p.vline(x, Rangef::new(wave.center().y - h, wave.center().y + h), Stroke::new((step * 0.55).max(1.0), c));
        }
        let s = if *secs < 60.0 { format!("{secs:.1} s") } else { format!("{:.0} min {:02.0}", (secs / 60.0).floor(), secs % 60.0) };
        p.text(img.left_bottom() + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, s, FontId::proportional(9.5), WEAK);
    }
    if lost {
        p.text(img.center(), Align2::CENTER_CENTER, "Illisible", FontId::proportional(11.5), WEAK);
    }
    if hot {
        p.rect_filled(q, 5, if add.hovered() { LIME } else { CARD });
        icon(p, q.shrink(5.0), Icon::Plus, if add.hovered() { DARK } else { TEXT });
    }
    let cut = caption(ui, r, img, &name, hot);
    let tip = match shape {
        Some(Err(e)) => e.clone(),
        _ if cut => name.clone(),
        _ => String::new(),
    };
    add.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Poser {name}")));
    if add.on_hover_text("Poser à la tête de lecture").clicked() {
        app.sound_item(item, Then::Put(None, app.time));
    }
    act(app, ui, &resp, item, &tip);
    resp.context_menu(|ui| sound_menu(app, ui, item));
}

fn sound_menu(app: &mut App, ui: &mut Ui, item: Drag) {
    ui.set_min_width(210.0);
    let mut put = None;
    if ui.button("Poser à la tête de lecture").clicked() {
        put = Some(None);
    }
    if let Some(l) = app.doc.layer() {
        let id = l.id;
        for h in [Hook::Enter(id), Hook::Exit(id)] {
            if ui.button(format!("Poser {}", app.hook_name(h))).clicked() {
                put = Some(Some(h));
            }
        }
    }
    if let Some(on) = put {
        app.sound_item(item, Then::Put(on, app.time));
        ui.close();
    }
    if let Drag::Mine(id) = item {
        ui.separator();
        let key = ui.scope_id().with(("retirer", id));
        let sure = ui.data(|d| d.get_temp(key)).unwrap_or(false);
        let b = ui.button(if sure { "Oui, le retirer de la liste" } else { "Retirer de « Mes sons »…" });
        let b = b.on_hover_text("Ton fichier d'origine et tes projets ne changent pas");
        if b.clicked() && sure {
            app.forget_mine(id);
            ui.close();
        } else if b.clicked() {
            ui.data_mut(|d| d.insert_temp(key, true));
        }
    }
}

fn group(app: &mut App, ui: &mut Ui, title: &str, items: &[Drag]) {
    ui.add_space(4.0);
    if !title.is_empty() {
        ui.label(strong(title, 13.5));
    }
    let gap = 8.0;
    let sound = items.first().is_some_and(|i| i.is_sound());
    // Un bruitage se choisit à son nom, plus long que celui d'un effet.
    let cols = (ui.available_width() / if sound { 128.0 } else { 92.0 }).floor().clamp(2.0, 5.0);
    let w = ((ui.available_width() - gap * (cols - 1.0)) / cols).floor();
    let h = if sound { 46.0 } else { (w * TILE.1 / TILE.0).round() };
    for row in items.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in row {
                match item.is_sound() {
                    true => sound_tile(app, ui, *item, vec2(w, h)),
                    false => tile(app, ui, *item, vec2(w, h)),
                }
            }
        });
    }
}

/// Nom sous une vignette, abrégé s'il est trop long. Renvoie alors vrai : il se lit en entier dans la bulle.
fn caption(ui: &Ui, r: Rect, img: Rect, s: &str, on: bool) -> bool {
    if on {
        ui.painter().rect_stroke(img, 6, Stroke::new(1.5, LIME), StrokeKind::Inside);
    }
    let p = ui.painter().with_clip_rect(r.expand(3.0).intersect(ui.clip_rect()));
    let c = if on { TEXT } else { WEAK };
    let f = FontId::proportional(11.0);
    // Un nom à peine plus large que la vignette reste entier.
    let short = shorten(&p, s, &f, img.width() + 4.0);
    let cut = short != s;
    p.text(pos2(img.center().x, img.bottom() + 9.0), Align2::CENTER_CENTER, short, f, c);
    cut
}

/// Clic ou début de glissement sur une tuile.
fn act(app: &mut App, ui: &Ui, resp: &Response, item: Drag, tip: &str) {
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, app.item_name(item)));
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
    let label = app.item_name(item);
    let key = format!("demo:{item:?}");
    let own = match item {
        Drag::Folk(id) => app.folk.person(id).map(|p| acted(p.looks.clone(), p.main, item, &[])),
        Drag::Own(id) => app.folk.act(id).map(|a| {
            let (_, looks, main) = toon::people().swap_remove(0);
            acted(looks, main, item, &a.poses)
        }),
        _ => None,
    };
    let p = app.library.demos.entry(key.clone()).or_insert_with(|| Arc::new(own.unwrap_or_else(|| demo(item)))).clone();
    let w = (size.x * app.ppp) as u32;
    let mut tex = {
        let p = p.clone();
        app.thumbs.get(&app.engine, &format!("{key}:{w}"), || (p, still(item), w))
    };
    let moves = !matches!(item, Drag::Effect(e) if !matches!(e, Effect::Shine | Effect::Marker | Effect::Steady | Effect::Center | Effect::Wipe | Effect::Flash) && !e.paces())
        && !matches!(item, Drag::Element(Element::Shape(_) | Element::Object(_) | Element::Logo | Element::Title | Element::Text | Element::Toon(_) | Element::Strip) | Drag::Folk(_));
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
    let tip = match item {
        Drag::Camera(m) => m.map_or(super::camera::FREE, |m| Move::ALL.iter().find(|x| x.0 == m).unwrap().2),
        Drag::Pass(k) => super::passage::tip(k),
        Drag::Effect(Effect::Steady) => "Une vidéo filmée à la main ne tremble plus",
        Drag::Effect(Effect::Neat) => "Une vidéo filmée avec peu de lumière devient nette, sans être lissée",
        Drag::Effect(Effect::Fine) => "Une petite photo ou une vidéo HD garde des contours nets en 4K",
        Drag::Effect(Effect::Center) => "Une personne, ou ce que tu montres d'un clic, reste au milieu de l'écran",
        Drag::Effect(Effect::Behind) => "Sur une vidéo, une photo ou un titre : il passe derrière les immeubles, les arbres ou une personne",
        Drag::Effect(Effect::Flash) => "Une personne ou un bâtiment devient tout blanc, puis revient",
        Drag::Effect(Effect::Wipe) => "L'ombre d'un drone, un micro, une date : peins dessus, ça disparaît",
        _ => "",
    };
    act(app, ui, &resp, item, tip);
    if matches!(item, Drag::Folk(_) | Drag::Own(_)) {
        resp.context_menu(|ui| folk_menu(app, ui, item));
    }
}

const DEMO: f64 = 1.7;

/// Instant montré à l'arrêt : au milieu du mouvement pour une animation.
fn still(item: Drag) -> f64 {
    match item {
        Drag::Enter(Preset::Fade | Preset::Blur) => 0.42,
        Drag::Enter(_) => 0.3,
        Drag::Exit(_) => 1.35,
        Drag::Loop(_) => 0.35,
        Drag::Camera(_) => 0.25,
        Drag::Pass(k) => {
            use TransitionKind::*;
            let q = match k {
                Popup | Flash => 0.4,
                Photo | Burn => 0.36,
                Sheets | Bands => 0.28,
                Sketch | Tear | Unfold => 0.6,
                Rush => 0.34,
                Shake => 0.53,
                Disc | Zoom | Whip => 0.62,
                _ => 0.5,
            };
            LEAD + k.length() as f64 * q
        }
        Drag::Act(toon::Act::Walk) => 0.5,
        Drag::Act(toon::Act::Run) => 0.62,
        Drag::Act(toon::Act::Jump) => 0.48,
        Drag::Effect(Effect::Shine) => 0.45,
        Drag::Effect(Effect::Flash) => 0.52,
        Drag::Effect(Effect::Center | Effect::Wipe) => 0.25,
        Drag::Effect(Effect::Steady) => 0.17,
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

/// Une photo haute de `tall` fois la vignette, posée à cette place.
fn placed(d: &mut Doc, asset: Arc<motion_core::Asset>, (x, y): (f32, f32), tall: f32) -> u64 {
    let id = d.import(Media::Image(asset), None, None, 0.0);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Image(i) = &mut l.kind {
        let z = i.size.v;
        i.size = motion_core::vec2(z.x / z.y * h * tall, h * tall).into();
        i.look = PhotoLook::default();
    }
    l.pos = motion_core::vec2(x * w, y * h).into();
    (l.enter, l.exit) = (None, None);
    id
}

fn keyed<T: Clone>(list: &[(f64, T)]) -> Vec<motion_core::Key<T>> {
    list.iter().map(|(t, v)| motion_core::Key { t: *t, v: v.clone(), ease: motion_core::Ease::Smooth }).collect()
}

/// Un paysage qui ne bouge pas, et le cadre qui tremblait autour avant de se poser.
fn steadied(p: Project) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let [land, _] = templates::pair();
    placed(&mut d, land, (0.5, 0.5), 1.35);
    // Deux cadres qui tremblent s'effacent, le bon reste.
    for (k, c) in [(1.0f32, 0xFFFFFF), (-0.8, 0xFFFFFF), (0.0, 0xD8F20A)] {
        d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            (s.size, s.radius) = (motion_core::vec2(w * 0.7, h * 0.7).into(), 8.0);
        }
        l.fill.mode = motion_core::FillMode::None;
        l.stroke = Some(motion_core::Stroke { color: Color::hex(c), width: if k == 0.0 { 7.0 } else { 4.0 } });
        (l.enter, l.exit) = (None, None);
        l.pos = motion_core::vec2(w / 2.0, h / 2.0).into();
        if k != 0.0 {
            // Le tremblement s'éteint à la moitié.
            let step = |i: usize| {
                let (t, x) = (i as f64 * 0.085, i as f32);
                (t, k * (1.0 - x / 10.0).max(0.0) * 26.0, (x * 1.9).cos(), (x * 2.7 + 1.0).sin())
            };
            let all: Vec<_> = (0..=10).map(step).collect();
            l.pos.keys = keyed(&all.iter().map(|(t, z, x, y)| (*t, motion_core::vec2(w / 2.0 + z * x, h / 2.0 + z * y * 0.7))).collect::<Vec<_>>());
            l.rot.keys = keyed(&all.iter().map(|(t, z, x, y)| (*t, z * 0.17 * (x + y))).collect::<Vec<_>>());
            l.opacity.keys = keyed(&[(0.0, 0.75f32), (0.6, 0.6), (0.9, 0.0)]);
        }
    }
    d.project
}

/// Une personne qui reste au milieu pendant que son décor défile.
fn kept(p: Project) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let [land, face] = templates::pair();
    placed(&mut d, land, (0.5, 0.5), 1.5);
    let at = |x: f32| motion_core::vec2(x * w, h * 0.5);
    d.layer_mut().unwrap().pos.keys = keyed(&[(0.0, at(0.75)), (DEMO / 2.0, at(0.25)), (DEMO, at(0.75))]);
    placed(&mut d, face, (0.5, 0.62), 0.86);
    d.insert(Element::Shape(ShapeKind::Corners), None, 0.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Shape(s) = &mut l.kind {
        (s.size, s.inner) = (motion_core::vec2(w * 0.46, h * 0.86).into(), 0.3);
    }
    (l.pos, l.fill) = (motion_core::vec2(w / 2.0, h / 2.0).into(), Fill::solid(Color::hex(0xD8F20A)));
    (l.enter, l.exit) = (None, None);
    d.project
}

/// La même photo deux fois : à gauche pleine de grain, ou floue d'avoir été agrandie ; à droite, nette.
fn halved(mut p: Project, grown: bool) -> Project {
    let [_, face] = templates::pair();
    let (w, h) = (p.width as f32, p.height as f32);
    let src = &face.image;
    let part = [0.2, 0.05, 0.8, 0.05 + 0.6 * src.width() as f32 / src.height() as f32 * h / w];
    let (nw, nh) = if grown { (74, 74 * src.height() / src.width()) } else { (360, 360 * src.height() / src.width()) };
    let mut small = motion_core::tiny_skia::Pixmap::new(nw, nh).unwrap();
    small.fill(motion_core::tiny_skia::Color::from_rgba8(0x5A, 0x74, 0x96, 255));
    let fit = motion_core::tiny_skia::Transform::from_scale(nw as f32 / src.width() as f32, nh as f32 / src.height() as f32);
    let paint = motion_core::tiny_skia::PixmapPaint { quality: motion_core::tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    small.draw_pixmap(0, 0, src.as_ref(), &paint, fit, None);
    let mut rough = small.clone();
    if !grown {
        let mut seed = 7u32;
        for c in rough.data_mut().chunks_exact_mut(4) {
            for v in &mut c[..3] {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *v = (*v as i32 + (seed >> 24) as i32 * 2 / 5 - 51).clamp(0, 255) as u8;
            }
        }
    }
    for (k, image) in [rough, small].into_iter().enumerate() {
        let asset = p.keep_asset(Arc::new(motion_core::Asset::plain(image)));
        let mut i = motion_core::ImageProps::new(asset, motion_core::vec2(w / 2.0, h));
        let half = (part[0] + part[2]) / 2.0;
        i.view = Some(if k == 0 { [part[0], part[1], half, part[3]] } else { [half, part[1], part[2], part[3]] });
        i.look.fine = if grown && k == 1 { 0.8 } else { 0.0 };
        let mut l = motion_core::Layer::new(10 + k as u64, "photo", Kind::Image(i), 0.0, 9.0);
        l.pos = motion_core::vec2(w * (0.25 + 0.5 * k as f32), h / 2.0).into();
        p.scenes[0].layers.push(l);
    }
    p.next_id = 20;
    let mut d = Doc::new(p, None);
    d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Shape(s) = &mut l.kind {
        s.size = motion_core::vec2(4.0, h).into();
    }
    (l.pos, l.fill, l.enter, l.exit) = (motion_core::vec2(w / 2.0, h / 2.0).into(), Fill::solid(Color::WHITE), None, None);
    d.project
}

/// Une tache sombre sur un paysage, qui s'en va sous le pinceau.
fn rubbed(p: Project) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let [land, _] = templates::pair();
    placed(&mut d, land, (0.5, 0.5), 1.35);
    let mut round = |z: f32, ring: bool| {
        d.insert(Element::Shape(if ring { ShapeKind::Ring } else { ShapeKind::Ellipse }), None, 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            s.size = motion_core::vec2(h * z, h * z * if ring { 1.0 } else { 0.7 }).into();
            s.inner = 0.93;
        }
        l.pos = motion_core::vec2(w * 0.5, h * 0.6).into();
        (l.enter, l.exit) = (None, None);
        if ring {
            l.fill = Fill::solid(Color::hex(0xFF5A5A));
        } else {
            (l.fill, l.blur) = (Fill::solid(Color::hex(0x05070C)), 5.0.into());
            l.opacity.keys = keyed(&[(0.0, 0.72f32), (0.45, 0.72), (0.95, 0.0), (DEMO, 0.0)]);
        }
    };
    round(0.44, false);
    round(0.62, true);
    d.project
}

/// Un sujet devant son décor, avec ou sans titre entre les deux.
fn in_depth(p: Project, title: bool) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let put = |d: &mut Doc, k: ShapeKind, x: f32, y: f32, z: (f32, f32), f: Fill, away: f32| {
        d.insert(Element::Shape(k), None, 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            s.size = motion_core::vec2(z.0 * w, z.1 * h).into();
        }
        (l.pos, l.fill, l.away) = (motion_core::vec2(x * w, y * h).into(), f, away);
        (l.enter, l.exit) = (None, None);
    };
    let hill = |c| Fill::solid(Color::hex(c));
    put(&mut d, ShapeKind::Rect, 0.5, 0.5, (1.0, 1.0), Fill::linear(Color::hex(0x3C6CB4), Color::hex(0xF0B074), 90.0), 1.5);
    put(&mut d, ShapeKind::Ellipse, 0.2, 1.05, (1.1, 0.9), hill(0x49588C), 1.0);
    put(&mut d, ShapeKind::Ellipse, 0.85, 1.1, (1.0, 0.8), hill(0x35406C), 0.8);
    if title {
        d.insert(Element::Title, Some(motion_core::vec2(w / 2.0, h * 0.42)), 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Text(t) = &mut l.kind {
            *t = motion_core::TextProps::new("TITRE", "Anton", 400, 190.0);
        }
        (l.fill, l.away, l.enter) = (hill(0xFFFFFF), 0.4, None);
    }
    d.insert(Element::Object(5), Some(motion_core::vec2(w / 2.0, h * 0.62)), 0.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Image(i) = &mut l.kind {
        i.size.map(|s| *s = motion_core::vec2(s.x * 1.5, s.y * 1.5));
        i.look = PhotoLook::default();
    }
    l.away = 0.0;
    d.scene_mut().camera = Some(Camera::from(Move::Slide));
    d.project
}

/// Quelques cartes en profondeur, filmées par la caméra.
fn filmed(p: Project, m: Option<Move>) -> Project {
    let mut d = Doc::new(p, None);
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let at = |x: f32, y: f32| Some(motion_core::vec2(w * x, h * y));
    // Du plus loin au plus proche : le soleil, trois cartes, le titre, un premier plan.
    let cards = [(0.72, 0.3, 0.26, 0.38, 0xD8F20A, 1.8), (0.2, 0.42, 0.24, 0.6, 0x46506E, 0.9), (0.82, 0.62, 0.26, 0.5, 0x5A6BB0, 0.45)];
    let near = [(0.08, 0.98, 0.2, 0.34, 0xF0644B, -0.4)];
    let card = |d: &mut Doc, (x, y, cw, ch, c, away): (f32, f32, f32, f32, u32, f32)| {
        let kind = if away > 1.0 { ShapeKind::Ellipse } else { ShapeKind::Rect };
        d.insert(Element::Shape(kind), None, 0.0);
        let l = d.layer_mut().unwrap();
        if let Kind::Shape(s) = &mut l.kind {
            s.size = motion_core::vec2(if away > 1.0 { ch * h } else { cw * w }, ch * h).into();
            s.radius = 14.0;
        }
        (l.fill, l.away) = (Fill::solid(Color::hex(c)), away);
        l.pos = at(x, y).unwrap().into();
    };
    cards.into_iter().for_each(|c| card(&mut d, c));
    d.insert(Element::Title, at(0.5, 0.55), 0.0);
    let l = d.layer_mut().unwrap();
    if let Kind::Text(t) = &mut l.kind {
        (t.text, t.size) = ("Abc".into(), 120.0);
    }
    l.fill = Fill::solid(Color::hex(0xF4F4F6));
    near.into_iter().for_each(|c| card(&mut d, c));
    let mut c = m.map_or_else(Camera::default, Camera::from);
    c.make.iter_mut().for_each(|m| m.force = 0.75);
    if m.is_none() {
        let key = |t: f64, v: Pose| motion_core::Key { t, v, ease: motion_core::Ease::Smooth };
        c.path.keys = vec![key(0.0, Pose { z: -0.25, ..Pose::around(-28.0, 6.0) }), key(0.8, Pose { z: 0.3, x: 0.12, ..Pose::default() }), key(1.6, Pose::default())];
    }
    d.scene_mut().camera = Some(c);
    d.project
}

/// Un paysage, à moitié étalonné.
fn coloured(mut p: Project) -> Project {
    let [land, _] = templates::pair().map(|a| p.keep_asset(a));
    let (w, h) = (p.width as f32, p.height as f32);
    let size = p.assets[&land].image.width() as f32 / p.assets[&land].image.height() as f32;
    let hh = h.max(w / size);
    let mut l = motion_core::Layer::new(2, "photo", Kind::Image(motion_core::ImageProps::new(land, motion_core::vec2(hh * size, hh))), 0.0, 9.0);
    l.pos = motion_core::vec2(w / 2.0, h / 2.0).into();
    let mut g = motion_core::grade::looks::LOOKS[10].grade();
    g.steps[0].zone.shapes = vec![motion_core::grade::Shape { at: motion_core::vec2(0.75, 0.5), size: motion_core::vec2(0.25, 0.6), soft: 0.0, ..motion_core::grade::Shape::new(motion_core::grade::ShapeKind::Box) }];
    let a = motion_core::Layer::new(3, "couleurs", Kind::Adjust(Box::new(g)), 0.0, 9.0);
    p.scenes[0].layers.extend([l, a]);
    p.next_id = 4;
    p
}

/// Dans la vignette d'une transition : ce qu'on voit avant, et après.
const LEAD: f64 = 0.45;

/// D'un paysage à une personne, pour voir ce que fait une transition.
fn joined(mut p: Project, kind: TransitionKind) -> Project {
    let [land, face] = templates::pair().map(|a| p.keep_asset(a));
    let long = kind.length() as f64;
    let (w, h) = (p.width as f32, p.height as f32);
    let photo = |id: u64, asset: u64, tall: f32, wide: f32| {
        let size = p.assets[&asset].image.width() as f32 / p.assets[&asset].image.height() as f32;
        let hh = (h * tall).max(w * wide / size);
        let mut l = motion_core::Layer::new(id, "photo", Kind::Image(motion_core::ImageProps::new(asset, motion_core::vec2(hh * size, hh))), 0.0, 9.0);
        l.pos = motion_core::vec2(w / 2.0, (h / 2.0).max(h * 1.02 - hh / 2.0) + if tall > 1.0 { hh - h } else { 0.0 }).into();
        l
    };
    let (a, b) = (photo(2, land, 1.0, 1.0), photo(3, face, 1.12, 0.0));
    p.scenes[0].duration = LEAD + long;
    p.scenes[0].layers.push(a);
    p.scenes[0].transition = Transition::of(kind);
    let mut s = Scene::new(4, "demo", 0.8, Fill::linear(Color::hex(0xF7C52E), Color::hex(0xF08A24), 90.0));
    s.layers.push(b);
    p.scenes.push(s);
    p.next_id = 5;
    p
}

/// Petit projet qui montre un élément, une animation ou un effet.
/// Une vignette où quelqu'un joue : en pied, ou de près pour une expression.
fn acted(looks: Looks, main: Color, item: Drag, poses: &[Stance]) -> Project {
    let (w, h) = (TILE.0 * 3.0, TILE.1 * 3.0);
    let mut p = Project::empty("demo", w as u32, h as u32);
    p.scenes.push(Scene::new(1, "demo", DEMO, Fill::solid(Color::hex(0xBFDCE6))));
    p.next_id = 3;
    let near = matches!(item, Drag::Mood(_));
    // La tenue d'une grande coiffure ne sort pas de sa case.
    let k = if near { 0.62 } else { 0.335 };
    let mut t = ToonProps::new(looks, 5);
    let mut x = w / 2.0;
    match item {
        Drag::Act(a) => {
            t.acts[0].act = a;
            // Il traverse sa vignette.
            x += match a {
                Act::Walk => -95.0,
                Act::Run => -190.0,
                _ => 0.0,
            };
        }
        Drag::Mood(m) => t.moods[0].mood = m,
        Drag::Own(_) => {
            let from = poses.first().map_or(0.0, |s| s.at);
            let poses = poses.iter().map(|s| Stance { at: s.at - from, ..*s }).collect();
            t.acts[0] = toon::Beat { poses, again: true, ease: 0.0, ..toon::Beat::new(0.0, Act::Own, false) };
        }
        _ => {}
    }
    let mut l = motion_core::Layer::new(2, "demo", Kind::Toon(Box::new(t)), 0.0, DEMO);
    l.fill = Fill::solid(main);
    l.scale = motion_core::vec2(k, k).into();
    l.pos = motion_core::vec2(x, if near { h * 0.53 + 190.0 * k } else { h * 0.93 - 410.0 * k }).into();
    p.scenes[0].layers.push(l);
    p
}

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
    if item == Drag::Effect(Effect::Steady) {
        return steadied(p);
    }
    if let Drag::Effect(e @ (Effect::Neat | Effect::Fine)) = item {
        return halved(p, e == Effect::Fine);
    }
    if item == Drag::Effect(Effect::Center) {
        return kept(p);
    }
    if item == Drag::Effect(Effect::Wipe) {
        return rubbed(p);
    }
    if let Drag::Effect(e @ (Effect::Depth | Effect::Behind)) = item {
        return in_depth(p, e == Effect::Behind);
    }
    if item == Drag::Effect(Effect::Flash) {
        let mut p = in_depth(p, false);
        p.scenes[0].camera = None;
        if let Some(Kind::Image(i)) = p.scenes[0].layers.last_mut().map(|l| &mut l.kind) {
            i.flash = Some(motion_core::Flash { on: motion_core::FlashOn::All, at: 0.4, dur: 0.4, ..Default::default() });
        }
        return p;
    }
    if let Drag::Camera(m) = item {
        return filmed(p, m);
    }
    if let Drag::Pass(k) = item {
        return joined(p, k);
    }
    if item == Drag::Element(Element::Adjust) {
        return coloured(p);
    }
    if let Drag::Element(Element::Toon(i)) = item {
        let (_, looks, main) = toon::people().swap_remove(i);
        return acted(looks, main, item, &[]);
    }
    if let Drag::Act(_) | Drag::Mood(_) = item {
        let (_, looks, main) = toon::people().swap_remove(if let Drag::Mood(_) = item { 1 } else { 0 });
        return acted(looks, main, item, &[]);
    }
    let mut d = Doc::new(p, None);
    let photo = matches!(item, Drag::Effect(Effect::Print | Effect::Mono | Effect::Cutout));
    let el = match item {
        Drag::Element(e) => e,
        _ if photo => Element::Object(2),
        _ => Element::Title,
    };
    let id = match item {
        Drag::Effect(Effect::Polaroid | Effect::Torn | Effect::Brush) => d.import(Media::Image(templates::sample()), None, None, 0.0),
        _ => d.insert(el, None, 0.0),
    };
    let fixed = matches!(item, Drag::Element(_));
    let l = d.layer_mut().unwrap();
    match &mut l.kind {
        Kind::Ground | Kind::Camera(_) | Kind::Adjust(_) => {}
        Kind::Text(t) if !fixed => {
            t.text = "Abc".into();
            t.size = 130.0;
            if item == Drag::Effect(Effect::Echo) {
                (t.size, l.pos.v.y) = (100.0, h as f32 * 0.72);
            }
            // Le jaune du surligneur demande un texte sombre.
            let marked = item == Drag::Effect(Effect::Marker);
            l.fill = Fill::solid(Color::hex(if marked { 0x17130F } else { 0xF4F4F6 }));
        }
        Kind::Text(t) => t.size *= if t.ticker == 0.0 { 1.7 } else { 2.4 },
        Kind::Image(i) => {
            let k = if fixed { 1.45 } else { 1.35 };
            i.size.map(|s| *s = motion_core::vec2(s.x * k, s.y * k));
            if !fixed {
                i.look = PhotoLook::default();
            }
        }
        Kind::Shape(s) if el == Element::Strip => {
            s.size.map(|s| s.x = w as f32 * 0.8);
            l.pos.v = motion_core::vec2(w as f32 / 2.0, h as f32 / 2.0);
        }
        Kind::Shape(s) => {
            let k = if matches!(el, Element::Shape(ShapeKind::Cross)) { 2.6 } else { 1.5 };
            s.size.map(|s| *s = motion_core::vec2(s.x * k, s.y * k));
            if s.shape.is_detail() {
                s.inner = 0.36;
            }
            if el == Element::Shape(ShapeKind::Line) {
                s.size.map(|s| s.y = 8.0);
            }
            if let Some(o) = &mut l.stroke {
                o.width = 7.0;
            }
        }
        Kind::Globe(g) => g.radius *= 1.35,
        Kind::Label(k) => {
            l.pos.v = motion_core::vec2(w as f32 * 0.2, h as f32 * 0.76);
            (k.title, k.note) = ("Un titre".into(), "relié à un objet".into());
            (k.size, k.arm, k.left) = (h as f32 * 0.24, motion_core::vec2(w as f32 * 0.15, h as f32 * -0.29), false);
        }
        Kind::Banner(b) => {
            // Le bandeau remplit sa case, quel que soit son style.
            let a = b.area();
            b.size *= (w as f32 * 0.88 / a.w()).min(h as f32 * 0.62 / a.h());
            b.fit = 0.0;
            let a = b.area();
            l.pos.v = motion_core::vec2((w as f32 - a.w()) / 2.0, h as f32 / 2.0);
            (l.start, l.end) = (0.0, DEMO);
        }
        Kind::Decor(c) => match c.style {
            // Une matière et des hachures se reconnaissent à leur grain, pas à leur couleur.
            DecorStyle::Wall | DecorStyle::Plaster => c.scale = 0.5,
            DecorStyle::Hatch => c.count = 60,
            s if s.is_place() => {}
            DecorStyle::Dots => (c.count, c.scale) = (11, 1.6),
            _ => {
                (c.count, c.scale) = (c.count / 2 + 2, 2.2);
                l.fill = Fill::linear(Color::hex(0xFF5A2A), Color::hex(0xD8F20A), 0.0);
            }
        },
        Kind::Block(_) => {
            // Des lignes assez grandes pour se lire dans une vignette.
            let mut list = l.list().unwrap().clone();
            (list.zone, list.scale) = ([w as f32 * 0.16, h as f32 * 0.1, w as f32 * 0.95, h as f32 * 0.9], h as f32 / 330.0);
            (list.at, list.step) = (0.0, 0.08);
            list.items.iter_mut().zip(["Accueil", "Culte", "Repas"]).for_each(|(i, s)| i.text = s.into());
            let area = [(list.zone[0] + list.zone[2]) / 2.0, (list.zone[1] + list.zone[3]) / 2.0];
            l.pos.v = motion_core::vec2(area[0], area[1]);
            l.block_mut().unwrap().pivot = l.pos.v;
            d.project.set_list(id, list);
        }
        Kind::Pass(_) | Kind::Toon(_) => {}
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
    if let Some(m) = &mut l.marker {
        (m.delay, m.dur) = (0.1, 0.6);
    }
    if let Some(s) = &mut l.shine {
        (s.delay, s.sweep) = (0.1, 0.8);
    }
    // Le fond de la vignette passe sous le décor.
    if matches!(item, Drag::Element(Element::Decor(_) | Element::Ground)) {
        d.scene_mut().layers.sort_by_key(|l| l.id == id);
    }
    d.project
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un décor, un lieu ou un personnage se voit dans sa vignette, par-dessus son fond.
    #[test]
    fn a_person_and_a_place_fill_their_tile() {
        let places = DecorStyle::ALL.iter().map(|d| Element::Decor(d.0));
        for e in places.chain([Element::Ground, Element::Toon(0), Element::Bubble, Element::Strip]) {
            let p = demo(Drag::Element(e));
            let o = motion_core::render::Options::fit(&p, 160);
            let all = motion_core::render::render(&p, 1.2, &o);
            let ink = all.pixels().iter().filter(|q| q.red().abs_diff(0x26).max(q.green().abs_diff(0x26)) > 12).count();
            assert!(ink > 60, "{} : {ink}, {:?}", e.label(), p.scenes[0].layers.iter().map(|l| (&l.name, l.start, l.end)).collect::<Vec<_>>());
        }
    }
}
