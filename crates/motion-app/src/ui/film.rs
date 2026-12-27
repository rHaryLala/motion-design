//! Vidéos dans l'interface : bande d'images et réglages du calque.

use super::{captions, care};
use super::inspector::{num, section};
use crate::app::App;
use crate::doc::{Drag, Effect};
use crate::theme::*;
use eframe::egui::{self, *};
use motion_core::{Fill, ImageProps, Kind, Layer, Pace, Project, Ramp, RampKind, SPEEDS, Scene, Source, Take, Video, vec2 as v2};
use std::sync::Arc;

/// Vignette d'une vidéo à l'instant `t`. Le dessin passe par le moteur de rendu, en arrière-plan.
pub fn frame(app: &mut App, v: &Arc<Video>, t: f64, height: f32) -> Option<TextureHandle> {
    let (w, h) = (v.width as f32, v.height as f32);
    let px = (height * app.ppp).ceil().max(8.0);
    let key = format!("film:{}:{t:.3}:{px}:{}", v.path.display(), v.is_lost());
    app.thumbs.get(&app.engine, &key, || {
        let mut p = Project::empty("film", v.width, v.height);
        let mut s = Scene::new(1, "film", 1.0, Fill::none());
        let take = Take { from: t, ..Take::default() };
        let size = v2(w, h);
        let kind = Kind::Image(ImageProps { video: Some(take), ..ImageProps::new(1, size) });
        let mut l = Layer::new(2, "film", kind, 0.0, 1.0);
        l.pos = v2(w / 2.0, h / 2.0).into();
        s.layers.push(l);
        p.scenes.push(s);
        p.videos.insert(1, v.clone());
        (Arc::new(p), 0.0, (px * w / h).round().max(4.0) as u32)
    })
}

/// Bande d'images d'une vidéo, dessinée dans `seen`. `zero` est la position de l'instant 0,
/// `rate` le nombre de secondes par pixel, `map` l'image à montrer pour un instant de la bande.
pub fn strip(app: &mut App, p: &Painter, v: &Arc<Video>, seen: Rect, zero: f32, rate: f64, map: impl Fn(f64) -> f64) {
    let ratio = v.width as f32 / v.height as f32;
    let h = seen.height();
    let step = (h * ratio).clamp(h * 1.25, h * 2.4);
    let cell = (step as f64 * rate).max(1e-3);
    // Les instants sont arrondis : en zoomant ou en tirant un bord, les mêmes vignettes resservent.
    let grid = 2f64.powf((cell / 2.0).log2().floor()).clamp(1.0 / 16.0, 64.0);
    // L'image remplit sa case : on rogne ce qui dépasse.
    let (k, m) = ((step / h / ratio).min(1.0) / 2.0, (ratio * h / step).min(1.0) / 2.0);
    let uv = Rect::from_min_max(pos2(0.5 - k, 0.5 - m), pos2(0.5 + k, 0.5 + m));
    let p = p.with_clip_rect(seen.intersect(p.clip_rect()));
    let mut i = ((p.clip_rect().left() - zero) / step).floor();
    while zero + i * step < p.clip_rect().right() {
        let q = Rect::from_min_size(pos2(zero + i * step, seen.top()), vec2(step, h));
        let t = ((map((i as f64 + 0.5) * cell) / grid).round() * grid).clamp(0.0, v.duration);
        // Une vidéo verticale dépasse en hauteur : il lui faut une vignette plus grande.
        if let Some(tex) = frame(app, v, t, h.max(step / ratio)) {
            p.image(tex.id(), q, uv, Color32::WHITE);
        }
        i += 1.0;
    }
}

pub enum Ask {
    Replace,
    Find,
    FitScene,
    Speed(f64),
    Ramp(Option<Ramp>),
    Apply(Drag),
}

/// Nombre écrit à la française, sans zéros inutiles.
fn number(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}

fn seconds(x: f64) -> String {
    format!("{x:.1} s").replace('.', ",")
}

/// « 0,5× »
pub fn times(speed: f64) -> String {
    format!("{}×", number(speed))
}

/// Réglages propres à une vidéo. `l` est la copie de travail du calque choisi.
pub fn panel(app: &mut App, ui: &mut Ui, l: &mut Layer) -> Option<Ask> {
    let v = app.doc.video()?.clone();
    let (id, total, len) = (l.id, v.duration, l.len());
    let (scene, end) = (app.doc.scene().duration, app.doc.film_end().map_or(0.0, |e| e.1));
    let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &mut l.kind else { return None };
    let asset = *asset;
    let mut ask = None;
    section(ui, "Vidéo", |ui| {
        let wide = vec2(ui.available_width(), 30.0);
        if v.is_lost() {
            ui.label(RichText::new("Fichier introuvable").color(REC).font(FontId::new(13.0, bold())));
            ui.label(weak(format!("« {} » a été déplacé, renommé ou supprimé.", v.name)));
            if primary(ui, "Retrouver le fichier…", 32.0).clicked() {
                ask = Some(Ask::Find);
            }
        }
        let b = ui.add(Button::new("Remplacer la vidéo…").min_size(wide));
        if b.on_hover_text("La nouvelle vidéo garde la place et les animations. Une photo convient aussi.").clicked() {
            ask = Some(Ask::Replace);
        }
        if let Some(x) = v.progress() {
            let text = format!("Préparation de l'aperçu… {:.0} %", x * 100.0);
            ui.add(ProgressBar::new(x).desired_height(18.0).fill(LIME.gamma_multiply(0.45)).text(weak(text).color(TEXT)));
        }
        window(app, ui, &v, t, len);
        if let Some(x) = speed(ui, t) {
            ask = Some(Ask::Speed(x));
        }
        ask = movement(app, ui, &v, t, len).or(ask.take());
        durations(ui, &v, t, len);
        let mut looped = t.looped;
        if switch(ui, "En boucle", &mut looped) {
            t.set_loop(looped, total);
        }
        let left = t.left(total);
        if (end - scene).abs() > 0.02 && end >= 0.2 {
            let b = Button::new(format!("Adapter la scène à la vidéo ({})", seconds(end))).min_size(wide);
            if ui.add(b).on_hover_text("La scène dure jusqu'à la fin de la vidéo").clicked() {
                ask = Some(Ask::FitScene);
            }
        }
        if !t.looped && left < len - 0.05 {
            ui.label(weak("Plus courte que son calque, elle reste ensuite sur sa dernière image."));
        }
    });
    section(ui, "Son de la vidéo", |ui| {
        if let Some(e) = v.sound_error() {
            ui.label(weak(format!("Ce son ne se lit pas ({e}). Tu peux l'ajouter à part, en MP3 ou WAV.")));
        } else if !v.has_sound() {
            ui.label(weak(if v.is_lost() { "Il reviendra avec le fichier." } else { "Cette vidéo n'a pas de son." }));
        } else {
            num(ui, "Volume", &mut t.volume, 0.0..=200.0, 100.0, " %");
            t.volume = t.volume.clamp(0.0, 4.0);
            switch(ui, "Couper le son", &mut t.muted);
            care::tools(app, ui, asset);
            ui.add_space(4.0);
            captions::button(app, ui, Source::Video(asset));
            let b = Button::new("Séparer le son").min_size(vec2(ui.available_width(), 30.0));
            if ui.add(b).on_hover_text("Le son descend sur sa piste, en bas : il se coupe et se déplace sans la vidéo").clicked() {
                app.take_sound(id, true, None);
            }
        }
    });
    ask
}

/// Vitesse de la vidéo. Renvoie celle qu'on vient de choisir.
fn speed(ui: &mut Ui, t: &Take) -> Option<f64> {
    let mut x = t.speed;
    ui.add_space(4.0);
    ui.label("Vitesse");
    segmented(ui, &mut x, &[(0.25, "¼×"), (0.5, "½×"), (1.0, "1×"), (2.0, "2×"), (4.0, "4×")]);
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(40.0);
        let tall = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 15.0);
        let r = ui.add(Slider::new(&mut x, SPEEDS).logarithmic(true).show_value(false));
        ui.spacing_mut().interact_size.y = tall;
        if r.changed() {
            // Les vitesses rondes s'attrapent facilement.
            let round = [0.1, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 8.0, 10.0];
            let near = round.into_iter().find(|r| (x / r).ln().abs() < 0.03);
            x = near.unwrap_or((x * 100.0).round() / 100.0);
        }
        r.widget_info(|| WidgetInfo::slider(true, x, "Vitesse"));
        let d = DragValue::new(&mut x)
            .speed(0.01)
            .range(SPEEDS)
            .custom_formatter(|x, _| times(x))
            .custom_parser(|s| s.trim().trim_end_matches(['×', 'x', 'X']).trim().replace(',', ".").parse().ok());
        ui.add_sized([62.0, 24.0], d);
    });
    (x != t.speed).then_some(x)
}

/// Ce que l'allure choisie donne à l'écran.
fn durations(ui: &mut Ui, v: &Video, t: &mut Take, len: f64) {
    if t.pace().is_plain() {
        return;
    }
    let (from, to) = t.passage(len, v.duration);
    let turn = if t.looped { "Un tour : " } else { "" };
    if to > from {
        let shown = t.between(from, to);
        ui.label(weak(format!("{turn}{} de vidéo → {} à l'écran", seconds(to - from), seconds(shown))));
    }
    let (slow, fast) = extremes(t, from, to);
    if t.ramp.is_some() {
        ui.label(weak(format!("Au plus lent {}, au plus vite {}", times(slow), times(fast))));
    }
    if slow < 1.0 {
        let shown = v.rate() * slow;
        if shown < 23.8 {
            switch(ui, "Adoucir", &mut t.smooth);
            let why = if t.smooth { "Les images se fondent entre elles" } else { "Chaque image reste à l'écran" };
            let when = if t.ramp.is_some() { "au plus lent" } else { "à cette vitesse" };
            ui.label(weak(format!("{why} : il n'y en a que {shown:.0} par seconde {when}.")));
        } else {
            ui.label(weak(format!("Filmée à {:.0} images par seconde, elle reste nette à l'export.", v.rate())));
        }
    }
}

/// Plus petite et plus grande vitesse d'un passage.
fn extremes(t: &Take, from: f64, to: f64) -> (f64, f64) {
    let c = t.pace().course();
    let all = (0..=400).map(|i| c.speed(from + (to - from) * i as f64 / 400.0));
    all.fold((f64::MAX, 0.0), |(a, b), v| (v.min(a), v.max(b)))
}

/// Courbe de vitesse dans `r`, entre deux abscisses. `at` donne la vitesse à une abscisse.
pub fn curve(p: &Painter, r: Rect, xs: Rangef, t: &Take, at: impl Fn(f32) -> f64) {
    let r = r.shrink2(vec2(0.0, 3.0));
    let y_of = |v: f64| r.bottom() - ((v / t.speed / 0.09).ln() / (3.2f64 / 0.09).ln()) as f32 * r.height();
    let n = (xs.span() / 2.0).ceil().clamp(1.0, 2000.0) as usize;
    let line = (0..=n).map(|i| xs.min + xs.span() * i as f32 / n as f32).map(|x| pos2(x, y_of(at(x)))).collect();
    p.add(Shape::line(line, Stroke::new(1.8, LIME)));
}

/// Mouvements de vitesse tout prêts, et leurs réglages.
fn movement(app: &mut App, ui: &mut Ui, v: &Arc<Video>, t: &Take, len: f64) -> Option<Ask> {
    let mut ask = None;
    ui.add_space(4.0);
    ui.label("Mouvement");
    let kinds = [None, Some(RampKind::Action), Some(RampKind::SlowStart), Some(RampKind::SlowEnd), Some(RampKind::Pulses)];
    let gap = 6.0;
    let w = ((ui.available_width() - 2.0 * gap) / 3.0).floor();
    for row in [&kinds[..2], &kinds[2..]] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for kind in row {
                let wide = if *kind == Some(RampKind::Action) { 2.0 * w + gap } else { w };
                let on = t.ramp.map(|r| r.kind) == *kind;
                if choice(ui, *kind, on, vec2(wide, 46.0)).clicked() && !on {
                    ask = Some(kind.map_or(Ask::Ramp(None), |k| Ask::Apply(Drag::Effect(Effect::Ramp(k)))));
                }
            }
        });
    }
    let Some(mut r) = t.ramp else { return ask };
    ui.add_space(2.0);
    if let Some(at) = action(app, ui, v, t, len) {
        r.at = at;
        ask = Some(Ask::Ramp(Some(r)));
    }
    let mut force = r.force as f32;
    if num(ui, "Force", &mut force, 0.0..=100.0, 100.0, " %") {
        r.force = force.clamp(0.0, 1.0) as f64;
        ask = Some(Ask::Ramp(Some(r)));
    }
    ask
}

/// Un mouvement, avec sa courbe et son nom.
fn choice(ui: &mut Ui, kind: Option<RampKind>, on: bool, size: Vec2) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let label = kind.map_or("Aucun", RampKind::label);
    let back = if on { Color32::from_rgb(0x3A, 0x3A, 0x44) } else { CARD };
    let p = ui.painter();
    p.rect_filled(r, 6, back);
    if on || resp.hovered() {
        let line = if on { LIME } else { WEAK };
        p.rect_stroke(r, 6, Stroke::new(1.5, line), StrokeKind::Inside);
    }
    let graph = Rect::from_min_max(r.min + vec2(9.0, 5.0), pos2(r.right() - 9.0, r.bottom() - 18.0));
    let ramp = kind.map(|k| Ramp { force: 0.6, ..Ramp::new(k, 0.0, 3.0, None) });
    let c = Pace { speed: 1.0, ramp }.course();
    curve(p, graph, graph.x_range(), &Take::default(), |x| c.speed(((x - graph.left()) / graph.width()) as f64 * 3.0));
    let ink = if on || resp.hovered() { TEXT } else { WEAK };
    p.text(pos2(r.center().x, r.bottom() - 10.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), ink);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Les images du passage, la courbe de vitesse, et le repère qu'on tire sur l'action.
/// Renvoie le nouvel instant de l'action.
fn action(app: &mut App, ui: &mut Ui, v: &Arc<Video>, t: &Take, len: f64) -> Option<f64> {
    let ramp = t.ramp?;
    let (from, to) = t.passage(len, v.duration);
    let long = (to - from).max(0.01);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 88.0), Sense::click_and_drag());
    let film = Rect::from_min_max(r.min + vec2(0.0, 2.0), pos2(r.right(), r.top() + 40.0));
    let graph = Rect::from_min_max(pos2(r.left(), film.bottom() + 2.0), pos2(r.right(), r.bottom() - 16.0));
    let p = ui.painter().clone();
    p.rect_filled(film, 4, CARD);
    p.rect_filled(graph, 4, ui.visuals().extreme_bg_color);
    strip(app, &p, v, film, film.left(), long / film.width() as f64, |s| from + s);
    let c = t.pace().course();
    curve(&p, graph, graph.x_range(), t, |x| c.speed(from + ((x - r.left()) / r.width()) as f64 * long));

    let at = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked());
    let moved = at.map(|m| from + ((m.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64 * long);
    let shown = ramp.shown_at(from, to);
    let u = moved.unwrap_or(shown).clamp(from, to);
    let x = r.left() + ((u - from) / long) as f32 * r.width();
    let hot = resp.hovered() || resp.dragged();
    // Après une coupe, le ralenti peut être dans l'autre morceau.
    let away = moved.is_none() && !(from - 0.02..=to + 0.02).contains(&shown);
    let ink = if hot { Color32::WHITE } else if away { WEAK } else { LIME };
    p.vline(x, film.top()..=graph.bottom(), Stroke::new(if hot { 2.5 } else { 2.0 }, ink));
    p.circle_filled(pos2(x, graph.bottom()), if hot { 5.5 } else { 4.5 }, ink);
    let name = match ramp.kind {
        _ if away => "dans un autre morceau",
        RampKind::Action => "action",
        RampKind::SlowStart => "accélère ici",
        RampKind::SlowEnd => "ralentit ici",
        RampKind::Pulses => "au ralenti",
    };
    let g = p.layout_no_wrap(name.into(), FontId::new(11.0, bold()), ink);
    let left = (x - g.size().x / 2.0).clamp(r.left(), r.right() - g.size().x);
    p.galley(pos2(left, r.bottom() - 13.0), g, ink);
    if resp.dragged() {
        zoom(app, ui, v, u, pos2(x, r.top()));
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Moment de l'action"));
    resp.on_hover_cursor(CursorIcon::ResizeHorizontal);
    moved
}

/// L'image de l'instant `u`, en grand au-dessus du repère : la scène ne la montre pas toujours.
fn zoom(app: &mut App, ui: &Ui, v: &Arc<Video>, u: f64, foot: Pos2) {
    let ratio = v.width as f32 / v.height as f32;
    let h = if ratio > 1.0 { 210.0 / ratio } else { 170.0 };
    let id = Id::unique("film-zoom");
    // En attendant la bonne image, la précédente reste.
    let ready = frame(app, v, ((u * 15.0).round() / 15.0).min(v.duration), h);
    if let Some(tex) = ready.or_else(|| ui.data(|d| d.get_temp::<TextureHandle>(id))) {
        let screen = ui.ctx().content_rect().shrink(8.0);
        let size = vec2(h * ratio, h);
        let x = (foot.x - size.x / 2.0).clamp(screen.left(), screen.right() - size.x);
        let q = Rect::from_min_size(pos2(x, (foot.y - size.y - 10.0).max(screen.top())), size);
        let p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, id));
        p.rect_filled(q.expand(3.0), 6, Color32::from_black_alpha(230));
        p.image(tex.id(), q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.data_mut(|d| d.insert_temp(id, tex));
    }
}

/// Le fichier entier en images, et le passage montré, qu'on fait glisser.
fn window(app: &mut App, ui: &mut Ui, v: &Arc<Video>, t: &mut Take, len: f64) {
    let total = v.duration.max(0.01);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click_and_drag());
    let film = r.shrink2(vec2(0.0, 4.0));
    let x_of = |s: f64| film.left() + (s / total) as f32 * film.width();
    let p = ui.painter().clone();
    p.rect_filled(film, 5, CARD);
    strip(app, &p, v, film, film.left(), total / film.width() as f64, |t| t);
    let begin = t.from;
    let long = t.source(len, f64::MAX) - begin;
    let end = if t.looped { total } else { (begin + long).min(total) };
    let q = Rect::from_x_y_ranges(x_of(begin)..=x_of(end).max(x_of(begin) + 6.0), r.y_range());
    for dark in [film.with_max_x(q.left()), film.with_min_x(q.right())] {
        if dark.width() > 0.0 {
            p.rect_filled(dark, 0, Color32::from_black_alpha(170));
        }
    }
    let hot = resp.hovered() || resp.dragged();
    p.rect_stroke(q, 5, Stroke::new(if hot { 3.0 } else { 2.0 }, LIME), StrokeKind::Inside);
    if resp.drag_started() {
        let at = resp.interact_pointer_pos().map_or(0.0, |m| m.x);
        // Saisi hors du passage, il vient d'abord sous la souris.
        let grab = if q.x_range().contains(at) { at - q.left() } else { q.width() / 2.0 };
        ui.data_mut(|d| d.insert_temp(resp.id, grab));
    }
    if resp.dragged() || resp.clicked() {
        let grab = ui.data(|d| d.get_temp(resp.id)).filter(|_| resp.dragged()).unwrap_or(q.width() / 2.0);
        if let Some(m) = resp.interact_pointer_pos() {
            let hi = (total - if t.looped { 0.2 } else { long }).max(0.0);
            t.move_to((((m.x - grab - film.left()) / film.width()) as f64 * total).clamp(0.0, hi), total);
        }
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Passage de la vidéo"));
    resp.on_hover_cursor(CursorIcon::Grab).on_hover_text("Glisse pour choisir le passage à montrer");
    let text = if end - begin > total - 0.05 {
        format!("Vidéo entière, {}", seconds(total))
    } else {
        format!("De {} à {}, sur {}", seconds(begin), seconds(end), seconds(total))
    };
    ui.label(weak(text));
}

/// Vignette d'une vidéo dans une liste, avec un triangle de lecture.
pub fn badge(p: &Painter, r: Rect) {
    let q = egui::Rect::from_center_size(r.center(), Vec2::splat(20.0));
    p.circle_filled(q.center(), 11.0, Color32::from_black_alpha(150));
    icon(p, q.shrink(3.5), Icon::Play, Color32::WHITE);
}
