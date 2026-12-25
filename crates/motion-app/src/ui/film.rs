//! Vidéos dans l'interface : bande d'images et réglages du calque.

use super::inspector::{num, section};
use crate::app::App;
use crate::theme::*;
use eframe::egui::{self, *};
use motion_core::{Fill, ImageProps, Kind, Layer, Project, SPEEDS, Scene, Take, Video, vec2 as v2};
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
        let size = v2(w, h).into();
        let kind = Kind::Image(ImageProps { asset: 1, size, radius: 0.0, look: Default::default(), video: Some(take) });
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
    let (total, len) = (v.duration, l.len());
    let (scene, end) = (app.doc.scene().duration, app.doc.film_end().map_or(0.0, |e| e.1));
    let t = l.take_mut()?;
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
        if let Some(x) = speed(ui, &v, t, len) {
            ask = Some(Ask::Speed(x));
        }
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
        }
    });
    ask
}

/// Vitesse de la vidéo. Renvoie celle qu'on vient de choisir.
fn speed(ui: &mut Ui, v: &Video, t: &mut Take, len: f64) -> Option<f64> {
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
    let shown = if t.looped { (v.duration - t.from) / t.speed } else { len.min(t.left(v.duration)) };
    let turn = if t.looped { "Un tour : " } else { "" };
    if t.speed != 1.0 && shown > 0.0 {
        ui.label(weak(format!("{turn}{} de vidéo → {} à l'écran", seconds(shown * t.speed), seconds(shown))));
    }
    if t.speed < 1.0 {
        let shown = v.rate() * t.speed;
        if shown < 23.8 {
            switch(ui, "Adoucir", &mut t.smooth);
            let why = if t.smooth { "Les images se fondent entre elles" } else { "Chaque image reste à l'écran" };
            ui.label(weak(format!("{why} : il n'y en a que {shown:.0} par seconde à cette vitesse.")));
        } else {
            ui.label(weak(format!("Filmée à {:.0} images par seconde, elle reste nette à l'export.", v.rate())));
        }
    }
    (x != t.speed).then_some(x)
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
    let long = len * t.speed;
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
            t.from = (((m.x - grab - film.left()) / film.width()) as f64 * total).clamp(0.0, hi);
            t.skip = 0.0;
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
