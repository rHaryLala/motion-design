//! Les outils de l'étalonnage, un onglet à la fois.

use super::dials::{Line, bow, dial, wheel};
use super::mask::Drop;
use super::{Tab, pick_step};
use crate::app::App;
use crate::grade;
use crate::theme::*;
use eframe::egui::*;
use motion_core::grade::cameras::CAMERAS;
use motion_core::grade::looks::{EVERYDAY, LOOKS};
use motion_core::grade::{Curves, Finish, Grade, Pick, Recipe, SHAPES, Shape, ShapeKind, Step, Tone, Wheels, color, painted, subject};
use motion_core::video::For;
use motion_core::{CutMode, Kind};
use std::sync::Arc;

const TABS: [(Tab, &str); 7] = [
    (Tab::Base, "Bases"),
    (Tab::Wheels, "Roues"),
    (Tab::Curves, "Courbes"),
    (Tab::Pick, "Couleur visée"),
    (Tab::Zone, "Zones"),
    (Tab::Looks, "Styles"),
    (Tab::Finish, "Finition"),
];

pub fn show(app: &mut App, ui: &mut Ui, id: u64) {
    let locked = app.doc.scene().layer(id).is_none_or(|l| l.locked);
    let was = app.doc.grade_of(id);
    let mut g = was.clone();
    ui.horizontal(|ui| {
        ui.scope(|ui| {
            ui.set_max_width(700.0_f32.min(ui.available_width() - 200.0).max(420.0));
            if segmented(ui, &mut app.color.tab, &TABS) {
                (app.color.drop, app.color.drawing) = (None, None);
            }
        });
        let now = g.steps.get(app.color.step).map_or("Nouvelle correction", |s| s.name.as_str());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Label::new(weak(format!("Tu règles : {now}"))).truncate()));
    });
    ui.add_space(8.0);
    ui.add_enabled_ui(!locked, |ui| {
        app.color.step = app.color.step.min(g.steps.len().saturating_sub(1));
        let at = app.color.step;
        match app.color.tab {
            Tab::Looks => return looks(app, ui, id, &mut g),
            Tab::Finish => return finish(ui, &mut g.finish),
            _ => {}
        }
        let mut s = g.steps.get(at).cloned().unwrap_or_else(|| Step::new("Correction 1"));
        let old = s.clone();
        match app.color.tab {
            Tab::Base => base(app, ui, &mut s),
            Tab::Wheels => wheels(ui, &mut s.recipe),
            Tab::Curves => curves(app, ui, &mut s.recipe),
            Tab::Pick => target(app, ui, &mut s.recipe),
            Tab::Zone => zone(app, ui, id, at, &mut s),
            _ => {}
        }
        if s != old {
            match g.steps.get_mut(at) {
                Some(x) => *x = s,
                None => g.steps.push(s),
            }
        }
    });
    if g != was {
        app.doc.set_grade(id, g);
    }
}

fn column<R>(ui: &mut Ui, w: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        f(ui)
    })
    .inner
}

fn note(ui: &mut Ui, s: &str) {
    ui.add(Label::new(weak(s).size(12.0)).wrap());
}

fn drop_button(app: &mut App, ui: &mut Ui, d: Drop, name: &str, tip: &str, w: f32) {
    let on = app.color.drop == Some(d);
    let b = Button::new(if on { "Clique dans l'image…" } else { name }).selected(on).min_size(vec2(w, 30.0));
    if ui.add(b).on_hover_text(tip).clicked() {
        app.color.drop = (!on).then_some(d);
        app.color.drawing = None;
    }
}

fn reset(ui: &mut Ui, some: bool) -> bool {
    ui.add_enabled(some, Button::new("Remettre à zéro").min_size(vec2(ui.available_width().min(170.0), 28.0))).clicked()
}

fn base(app: &mut App, ui: &mut Ui, s: &mut Step) {
    let w = ((ui.available_width() - 250.0) / 2.0).min(420.0);
    let t = &mut s.recipe.tone;
    let full = -100.0..=100.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        column(ui, w, |ui| {
            dial(ui, "Exposition", &mut t.exposure, -4.0..=4.0, 1.0, "", "La lumière de toute l'image, comme le diaphragme d'un appareil photo");
            dial(ui, "Contraste", &mut t.contrast, full.clone(), 100.0, "", "Écarte ou rapproche le sombre et le clair");
            dial(ui, "Hautes lum.", &mut t.highs, full.clone(), 100.0, "", "Le ciel, les fenêtres, les chemises blanches");
            dial(ui, "Ombres", &mut t.lows, full.clone(), 100.0, "", "Les visages à contre-jour, les coins sombres");
            dial(ui, "Blancs", &mut t.whites, full.clone(), 100.0, "", "Le point le plus clair de l'image");
            dial(ui, "Noirs", &mut t.blacks, full.clone(), 100.0, "", "Le point le plus sombre de l'image");
        });
        column(ui, w, |ui| {
            dial(ui, "Température", &mut t.warmth, full.clone(), 100.0, "", "Vers le bleu, ou vers l'orange");
            dial(ui, "Teinte", &mut t.tint, full.clone(), 100.0, "", "Vers le vert, ou vers le magenta");
            dial(ui, "Saturation", &mut t.sat, full.clone(), 100.0, "", "Toutes les couleurs, plus vives ou plus ternes");
            dial(ui, "Vibrance", &mut t.vibrance, full, 100.0, "", "Ravive surtout les couleurs ternes, et ménage la peau");
        });
        column(ui, 180.0, |ui| {
            drop_button(app, ui, Drop::Gray, "Pipette du blanc", "Clique sur ce qui devrait être blanc ou gris, un mur ou une chemise : la dominante de couleur s'en va", 170.0);
            if reset(ui, *t != Tone::default()) {
                *t = Tone::default();
            }
        });
    });
}

fn wheels(ui: &mut Ui, r: &mut Recipe) {
    ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 34.0;
            let w = &mut r.wheels;
            wheel(ui, "Ombres", "Les parties sombres", &mut w.lows, 160.0);
            wheel(ui, "Tons moyens", "La peau, le décor", &mut w.mids, 160.0);
            wheel(ui, "Hautes lumières", "Le ciel, les reflets", &mut w.highs, 160.0);
            wheel(ui, "Ensemble", "Toute l'image", &mut w.all, 160.0);
            column(ui, 170.0, |ui| {
                ui.add_space(20.0);
                note(ui, "Un départ sûr : les ombres un peu vers le bleu, les hautes lumières un peu vers l'orange.");
                if reset(ui, *w != Wheels::default()) {
                    *w = Wheels::default();
                }
            });
        });
    });
}

fn curves(app: &mut App, ui: &mut Ui, r: &mut Recipe) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        column(ui, 180.0, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (line, name, tip) in Line::ALL {
                let bent = !line.of(&mut r.curves).is_empty();
                let text = if bent { format!("{name}  •") } else { name.into() };
                if ui.add(Button::new(text).selected(app.color.line == line).min_size(vec2(180.0, 27.0))).on_hover_text(tip).clicked() {
                    app.color.line = line;
                }
            }
        });
        let line = app.color.line;
        let n = match line {
            Line::Light => Some(0),
            Line::Red => Some(1),
            Line::Green => Some(2),
            Line::Blue => Some(3),
            _ => None,
        };
        let size = vec2((ui.available_width() - 210.0).clamp(200.0, 760.0), ui.available_height().min(230.0));
        let levels = n.map(|n| app.color.meter.now.levels[n].clone()).filter(|l| !l.is_empty());
        bow(ui, line, line.of(&mut r.curves), size, levels.as_deref());
        column(ui, 180.0, |ui| {
            note(ui, Line::ALL.iter().find(|l| l.0 == line).unwrap().2);
            note(ui, "Clique sur la courbe pour ajouter un point, glisse-le pour la plier. Double-clic sur un point : le retirer.");
            let own = line.of(&mut r.curves);
            if ui.add_enabled(!own.is_empty(), Button::new("Aplatir cette courbe")).clicked() {
                own.clear();
            }
            if ui.add_enabled(r.curves != Curves::default(), Button::new("Aplatir toutes les courbes")).clicked() {
                r.curves = Curves::default();
            }
        });
    });
}

/// Deux bornes, de 0 à 100.
fn span(ui: &mut Ui, name: &str, v: &mut [f32; 2], tip: &str) {
    let mut a = v[0];
    let mut b = v[1];
    dial(ui, &format!("{name} min"), &mut a, 0.0..=100.0, 100.0, "", tip);
    dial(ui, &format!("{name} max"), &mut b, 0.0..=100.0, 100.0, "", tip);
    if a != v[0] {
        *v = [a, b.max(a)];
    } else if b != v[1] {
        *v = [a.min(b), b];
    }
}

fn target(app: &mut App, ui: &mut Ui, r: &mut Recipe) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        column(ui, 230.0, |ui| {
            note(ui, "Cette correction ne touchera que les couleurs choisies ici.");
            drop_button(app, ui, Drop::Pick, "Pipette : choisir une couleur", "Clique dans l'image sur la couleur à changer", 230.0);
            if r.pick.is_some() {
                drop_button(app, ui, Drop::Widen, "Ajouter une nuance", "Clique sur un endroit oublié : la sélection s'étend jusqu'à lui", 230.0);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (name, p) in [("Peau", Pick::skin()), ("Ciel", Pick::sky()), ("Verdure", Pick::leaves())] {
                    if ui.add(Button::new(name).min_size(vec2(72.0, 28.0)).selected(r.pick == Some(p))).clicked() {
                        r.pick = Some(p);
                    }
                }
            });
            if r.pick.is_some() && ui.button("Toutes les couleurs à nouveau").clicked() {
                r.pick = None;
            }
        });
        let Some(p) = &mut r.pick else { return };
        let w = ((ui.available_width() - 30.0) / 2.0).min(380.0);
        column(ui, w, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            for i in 0..90 {
                let h = i as f32 / 90.0;
                let near = ((h - p.hue + 0.5).rem_euclid(1.0) - 0.5).abs() <= p.wide || p.wide >= 0.4999;
                let c = color::hue(h).map(|v| (v * if near { 255.0 } else { 70.0 }) as u8);
                let q = Rect::from_min_size(r.min + vec2(h * w, 0.0), vec2(w / 90.0 + 0.5, 14.0));
                ui.painter().rect_filled(q, 0, Color32::from_rgb(c[0], c[1], c[2]));
            }
            dial(ui, "Teinte", &mut p.hue, 0.0..=360.0, 360.0, "°", "La couleur au milieu de la sélection");
            dial(ui, "Largeur", &mut p.wide, 1.0..=50.0, 100.0, "", "Combien de nuances voisines sont prises. À 50, toutes.");
            dial(ui, "Bord doux", &mut p.soft, 0.0..=100.0, 100.0, "", "Un bord franc se voit ; un bord doux se fond");
            switch(ui, "Tout sauf ces couleurs", &mut p.flip);
        });
        column(ui, w, |ui| {
            span(ui, "Satur.", &mut p.sat, "Des couleurs ternes aux couleurs vives");
            span(ui, "Lumière", &mut p.light, "Des couleurs sombres aux couleurs claires");
            see(app, ui);
        });
    });
}

fn see(app: &mut App, ui: &mut Ui) {
    if switch(ui, "Voir ce qui est choisi", &mut app.color.seen) {
        app.color.before = false;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    All,
    Subject,
    Behind,
    Brush,
}

fn zone(app: &mut App, ui: &mut Ui, id: u64, at: usize, s: &mut Step) {
    let Some(l) = app.doc.scene().layer(id).cloned() else { return };
    let picture = match &l.kind {
        Kind::Image(i) => Some(i),
        _ => None,
    };
    let film = l.take().is_some();
    let now = app.time;
    let z = &mut s.zone;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        column(ui, 300.0, |ui| {
            if let Some(i) = picture {
                let was = match &z.who {
                    None => Who::All,
                    Some(c) if c.mode == CutMode::Paint => Who::Brush,
                    Some(_) if z.behind => Who::Behind,
                    Some(_) => Who::Subject,
                };
                let mut who = was;
                if segmented(ui, &mut who, &[(Who::All, "Tout"), (Who::Subject, "Sujet"), (Who::Behind, "Arrière-plan"), (Who::Brush, "Pinceau")]) {
                    z.behind = who == Who::Behind;
                    z.who = match who {
                        Who::All => None,
                        Who::Subject | Who::Behind => Some(z.who.take().filter(|c| c.mode == CutMode::Auto).unwrap_or_else(subject)),
                        Who::Brush => Some(painted()),
                    };
                }
                match who {
                    Who::Subject | Who::Behind => {
                        progress(app, ui, i);
                        if ui.add(Button::new("Retoucher au pinceau").min_size(vec2(300.0, 28.0))).clicked() {
                            app.brush_zone = Some((id, at));
                        }
                    }
                    Who::Brush => {
                        note(ui, "Peins ce que cette correction doit changer. Dans une vidéo, ton trait suit le mouvement.");
                        if ui.add(Button::new("Peindre la zone").min_size(vec2(300.0, 28.0))).clicked() {
                            app.brush_zone = Some((id, at));
                        }
                    }
                    Who::All => {}
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 6.0);
                ui.spacing_mut().button_padding.x = 7.0;
                let full = z.shapes.len() >= SHAPES;
                for (k, name) in [(ShapeKind::Oval, "Rond"), (ShapeKind::Box, "Rectangle"), (ShapeKind::Ramp, "Dégradé")] {
                    if ui.add_enabled(!full, Button::new(name).min_size(vec2(60.0, 28.0))).on_hover_text("Ajoute cette forme sur l'image").clicked() {
                        app.color.shape = grade::shape_new(z, Shape::new(k));
                        app.color.drawing = None;
                    }
                }
                let on = app.color.drawing.is_some();
                let b = Button::new("Tracé libre").selected(on).min_size(vec2(60.0, 28.0));
                if ui.add_enabled(!full, b).on_hover_text("Entoure ce que tu veux : glisse d'un trait, ou clique point par point").clicked() {
                    (app.color.drawing, app.color.drop) = ((!on).then(Vec::new), None);
                    app.color.shape = None;
                }
            });
            if !z.shapes.is_empty() {
                switch(ui, "À l'extérieur des formes", &mut z.outside);
            }
            see(app, ui);
        });
        column(ui, 210.0, |ui| {
            if z.shapes.is_empty() {
                note(ui, "Un rond sur un visage, un dégradé sur le ciel : la correction n'agit que là, et peut suivre ce qui bouge.");
            }
            let mut gone = None;
            ScrollArea::vertical().max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, x) in z.shapes.iter().enumerate() {
                    let name = match x.kind {
                        ShapeKind::Oval => "Rond",
                        ShapeKind::Box => "Rectangle",
                        ShapeKind::Ramp => "Dégradé",
                        ShapeKind::Free => "Tracé libre",
                    };
                    let name = format!("{}{name}{}", if x.minus { "− " } else { "" }, if x.marks.is_empty() { "" } else { "  (suit)" });
                    ui.horizontal(|ui| {
                        if ui.add(Button::new(name).selected(app.color.shape == Some(i)).min_size(vec2(150.0, 27.0))).clicked() {
                            app.color.shape = Some(i);
                        }
                        if icon_button(ui, Icon::Close, "Retirer cette forme").clicked() {
                            gone = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = gone {
                z.shapes.remove(i);
                app.color.shape = None;
            }
        });
        let Some((n, x)) = app.color.shape.and_then(|n| Some((n, z.shapes.get_mut(n)?))) else { return };
        let w = ui.available_width().clamp(220.0, 380.0);
        column(ui, w, |ui| {
            if x.kind != ShapeKind::Ramp {
                dial(ui, "Bord doux", &mut x.soft, 0.0..=100.0, 100.0, "", "Largeur du fondu autour de la forme");
            }
            dial(ui, "Rotation", &mut x.angle, -180.0..=180.0, 1.0, "°", "Tourne la forme. Sur l'image, tire le petit rond au-dessus d'elle");
            switch(ui, "Retirer au lieu d'ajouter", &mut x.minus);
            if !film {
                return;
            }
            if x.marks.is_empty() {
                if ui.add(Button::new("Suivre ce qu'il y a dessous").min_size(vec2(w, 30.0))).on_hover_text("La forme suivra l'objet ou le visage sur lequel elle est posée, avant et après cet instant").clicked() {
                    app.follow_zone = Some((id, at, n));
                }
                return;
            }
            let v = app.doc.video_of(&l);
            match v.and_then(|v| v.paths_progress(For::Preview)) {
                Some(f) => _ = ui.add(ProgressBar::new(f).desired_width(w).text("Je suis l'objet…")),
                None => note(ui, "Si elle s'écarte, va à cet endroit, glisse-la sur l'objet, puis :"),
            }
            if ui.add(Button::new("L'objet est ici").min_size(vec2(w, 28.0))).on_hover_text("Reprend le suivi à partir de cette position").clicked() {
                app.follow_zone = Some((id, at, n));
            }
            if ui.button("Ne plus suivre").clicked() {
                grade::let_go(&app.doc.project, &l, now, x);
            }
        });
    });
}

/// Où en est la recherche du sujet, ou pourquoi elle n'aboutit pas.
fn progress(app: &App, ui: &mut Ui, i: &motion_core::ImageProps) {
    let photo = app.doc.project.assets.get(&i.asset).filter(|_| i.video.is_none());
    let film = app.doc.project.videos.get(&i.asset).filter(|_| i.video.is_some());
    if let Some(e) = photo.and_then(|a| a.mask_error()).or_else(|| film.and_then(|v| v.people_error())) {
        ui.add(Label::new(RichText::new(e).color(REC)).wrap());
    } else if photo.is_some_and(|a| !a.mask_done()) {
        ui.horizontal(|ui| {
            ui.add(Spinner::new().size(16.0).color(LIME));
            ui.label("Je cherche le sujet…");
        });
    } else if let Some(f) = film.and_then(|v| v.people_progress(For::Preview)) {
        ui.add(ProgressBar::new(f).desired_width(300.0).text("Je cherche les personnes…"));
    } else if film.is_some() {
        note(ui, "Dans une vidéo, seules les personnes sont reconnues.");
    }
}

fn looks(app: &mut App, ui: &mut Ui, id: u64, g: &mut Grade) {
    let (l, now) = (app.doc.scene().layer(id).cloned(), app.time);
    let Some(l) = l else { return };
    let from = grade::camera_of(g);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        let w = ui.available_width() - 210.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Le même instant sert un moment : ces petites images ne se refont pas à chaque seconde.
                let t = (((now - l.start) / 2.0).round() * 2.0).clamp(0.0, (l.len() - 0.05).max(0.0)) + l.start;
                mine(app, ui, id, g, from, t);
                ui.label(strong("Tous les jours", 12.5));
                tiles(app, ui, id, g, from, t, 0..EVERYDAY);
                ui.add_space(6.0);
                ui.label(strong("Cinéma", 12.5));
                tiles(app, ui, id, g, from, t, EVERYDAY..LOOKS.len());
            });
        });
        column(ui, 180.0, |ui| side(app, ui, g, from));
    });
}

/// L'appareil qui a filmé, la force du style et les fichiers.
fn side(app: &mut App, ui: &mut Ui, g: &mut Grade, from: From) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let mut new = from;
    ui.label(strong("Filmé avec", 12.5));
    let shown = from.map_or("Choisir l'appareil", |f| CAMERAS[f.0].name);
    let r = ComboBox::from_id_salt("appareil").width(172.0).height(320.0).selected_text(shown).show_ui(ui, |ui| {
        ui.selectable_value(&mut new, None, "Aucun réglage");
        for (i, c) in CAMERAS.iter().enumerate() {
            if ui.selectable_label(from.is_some_and(|f| f.0 == i), c.name).on_hover_text(c.menu).clicked() && from.is_none_or(|f| f.0 != i) {
                new = Some((i, 0));
            }
        }
    });
    r.response.on_hover_text("Prépare l'image de cet appareil : les styles donnent alors le même rendu avec chacun. Dis ensuite le réglage d'image choisi au tournage.");
    if let Some((c, p)) = from {
        let cam = &CAMERAS[c];
        let r = ComboBox::from_id_salt("profil").width(172.0).height(320.0).selected_text(format!("Profil : {}", cam.profiles[p].name)).show_ui(ui, |ui| {
            for (i, k) in cam.profiles.iter().enumerate() {
                if ui.selectable_label(i == p, k.name).on_hover_text(k.about).clicked() {
                    new = Some((c, i));
                }
            }
        });
        r.response.on_hover_text(format!("{}\nDans l'appareil : « {} ».", cam.profiles[p].about, cam.menu));
    }
    if new != from {
        match grade::set_camera(g, new) {
            Ok(()) => pick_step(app, g.steps.len().saturating_sub(1)),
            Err(why) => app.fail(why),
        }
    }
    if let Some(s) = g.steps.iter_mut().find(|s| s.recipe.lut.is_some() || LOOKS.iter().any(|l| l.name == s.name)) {
        ui.label(strong("Force du style", 12.5));
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = 110.0;
            let mut k = s.recipe.force * 100.0;
            ui.add(Slider::new(&mut k, 0.0..=100.0).max_decimals(0).suffix(" %"));
            s.recipe.force = (k / 100.0).clamp(0.0, 1.0);
        });
    }
    if ui.add(Button::new("Importer des LUT (.cube)").min_size(vec2(180.0, 26.0))).on_hover_text("Les LUT vendues ou offertes pour Premiere Pro et DaVinci Resolve, une seule ou tout un pack. Tu peux aussi lâcher leur dossier sur la fenêtre.").clicked() {
        app.ask_cube();
    }
    let all = g.steps.iter().any(|s| s.on && s.zone.is_whole() && !s.recipe.is_idle());
    if ui.add_enabled(all, Button::new("Enregistrer le mien").min_size(vec2(180.0, 26.0))).on_hover_text("Garde ces couleurs dans un fichier .cube, pour un autre projet ou un autre logiciel. Les zones et la finition n'y vont pas.").clicked() {
        app.save_cube(g);
    }
}

/// Une vignette de style, avec son nom. Dessinée par `make` si elle ne l'est pas encore.
fn tile(app: &mut App, ui: &mut Ui, key: &str, t: f64, name: &str, on: bool, make: impl FnOnce(&App) -> Option<motion_core::Project>) -> Option<Response> {
    let (r, resp) = ui.allocate_exact_size(vec2(128.0, 92.0), Sense::click());
    if !ui.is_rect_visible(r) {
        return None;
    }
    let pic = Rect::from_min_size(r.min, vec2(128.0, 72.0));
    ui.painter().rect_filled(pic, 6, CARD);
    let made = if app.thumbs.has(key) { None } else { make(app) };
    let tex = if app.thumbs.has(key) || made.is_some() { app.thumbs.get(&app.engine, key, || (Arc::new(made.unwrap()), t, 256)) } else { None };
    if let Some(tex) = tex {
        let s = tex.resolution_vec2();
        let k = (pic.width() / s.x).max(pic.height() / s.y);
        Image::from_texture(&tex).uv(Rect::from_center_size(pos2(0.5, 0.5), pic.size() / (s * k))).corner_radius(6).paint_at(ui, pic);
    }
    if on || resp.hovered() {
        ui.painter().rect_stroke(pic, 6, Stroke::new(2.0, if on { LIME } else { TEXT }), StrokeKind::Inside);
    }
    let f = FontId::new(12.0, bold());
    let short = shorten(ui.painter(), name, &f, 126.0);
    ui.painter().text(pos2(r.center().x, r.bottom() - 9.0), Align2::CENTER_CENTER, short, f, if on { LIME } else { TEXT });
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    Some(resp)
}

type From = Option<(usize, usize)>;

fn tiles(app: &mut App, ui: &mut Ui, id: u64, g: &mut Grade, from: From, t: f64, range: std::ops::Range<usize>) {
    let worn = grade::style_at(g).map(|i| g.steps[i].name.clone());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        for i in range {
            let look = &LOOKS[i];
            let on = worn.as_deref() == Some(look.name);
            let resp = tile(app, ui, &format!("style:{i}:{from:?}:{id}:{t:.1}"), t, look.name, on, |app| {
                let mut p = app.doc.alone_for_colours(id);
                let x = p.scenes[0].layer_mut(id)?.grade_mut()?;
                *x = look.grade();
                _ = grade::set_camera(x, from);
                Some(p)
            });
            if !resp.is_some_and(|r| r.on_hover_text(look.about).clicked()) {
                continue;
            }
            if on {
                grade::undress(g);
                pick_step(app, g.steps.len().saturating_sub(1));
            } else {
                match grade::dress(g, i) {
                    Some(i) => pick_step(app, i),
                    None => app.fail(super::FULL),
                }
            }
        }
    });
}

/// Les styles « .cube » gardés pour tous les projets.
fn mine(app: &mut App, ui: &mut Ui, id: u64, g: &mut Grade, from: From, t: f64) {
    if !std::mem::replace(&mut app.color.listed, true) {
        let known: Vec<_> = app.color.mine.iter().map(|s| s.path.clone()).collect();
        let new = grade::cubes(&[grade::styles_dir()]).into_iter().filter(|p| !known.contains(p));
        app.color.mine.extend(new.map(|p| grade::Style::new(p, None)));
        app.color.mine.sort_by_cached_key(|s| s.name.to_lowercase());
    }
    if app.color.mine.is_empty() {
        return;
    }
    ui.label(strong("Mes styles", 12.5));
    let worn = grade::style_at(g).map(|i| g.steps[i].name.clone());
    let mut gone = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        for i in 0..app.color.mine.len() {
            let s = &app.color.mine[i];
            let (name, cube, path) = (s.name.clone(), s.cube.clone(), s.path.clone());
            let on = worn.as_ref() == Some(&name);
            let resp = tile(app, ui, &format!("mien:{name}:{from:?}:{id}:{t:.1}"), t, &name, on, |app| {
                let mut p = app.doc.alone_for_colours(id);
                let lut = p.keep_lut((*cube.clone()?).clone());
                let x = p.scenes[0].layer_mut(id)?.grade_mut()?;
                *x = Grade::default();
                grade::dress_lut(x, &name, lut);
                _ = grade::set_camera(x, from);
                Some(p)
            });
            let Some(resp) = resp else { continue };
            if cube.is_none() && !std::mem::replace(&mut app.color.reading, true) {
                let p = path.clone();
                app.in_background(move |tx| {
                    let c = grade::read_cube(&p);
                    _ = tx.send(crate::app::FileMsg::Cube(p, c));
                });
            }
            resp.context_menu(|ui| {
                if ui.button("Retirer de « Mes styles »").clicked() {
                    gone = Some(i);
                    ui.close();
                }
            });
            if resp.on_hover_text(&name).clicked() {
                if on {
                    grade::undress(g);
                    pick_step(app, g.steps.len().saturating_sub(1));
                } else {
                    app.wear_mine(i, g);
                }
            }
        }
    });
    if let Some(i) = gone {
        // Une copie rangée par le logiciel ; les projets qui s'en servent ont la leur.
        let s = app.color.mine.remove(i);
        _ = std::fs::remove_file(s.path);
    }
    ui.add_space(6.0);
}

fn finish(ui: &mut Ui, f: &mut Finish) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 30.0;
        column(ui, 420.0, |ui| {
            dial(ui, "Netteté", &mut f.sharp, -100.0..=100.0, 100.0, "", "À gauche, une image plus douce");
            dial(ui, "Halo", &mut f.halo, 0.0..=100.0, 100.0, "", "Les lumières débordent un peu, comme au cinéma");
            dial(ui, "Grain", &mut f.grain, 0.0..=100.0, 100.0, "", "La matière d'une pellicule");
            dial(ui, "Vignettage", &mut f.vignette, -100.0..=100.0, 100.0, "", "Assombrit les bords, ou les éclaircit à gauche");
            if reset(ui, *f != Finish::default()) {
                *f = Finish::default();
            }
        });
        column(ui, 260.0, |ui| note(ui, "La finition passe après toutes les corrections, sur toute l'image."));
    });
}
