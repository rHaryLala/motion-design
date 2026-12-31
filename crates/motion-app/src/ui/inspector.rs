//! À droite : les réglages du calque ou du son choisi, ou ceux de toute la vidéo si rien n'est choisi.

use motion_core::Within;
use super::{group, camera, captions, film, listing, passage, screens, sounds};
use crate::ui::spell;
use crate::app::{App, Pick};
use crate::doc::{Drag, Effect, Element};
use crate::join::spread;
use crate::keys::say;
use crate::theme::*;
use crate::tie;
use eframe::egui::{self, *};
use motion_core::presets::{LoopPreset, Motion, Preset, Unit};
use motion_core::follow;
use motion_core::text::fonts;
use motion_core::video::For;
use motion_core::{
    Align as TextAlign, Anim, Asset, BannerProps, BannerStyle, Blend, Color, CutMode, DecorStyle, Dir, Ease, Echo, Fill, FillMode, FlashOn, GlobeStyle, Hook, ImageProps, Kind, LabelProps, MountStyle,
    Layer, Next, PhotoTone, Prop, Punch, Ramp, SPOKEN_GAP, ShapeKind, Tally, TextProps, Transition, Tuck, cloud, vec2 as v2,
};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Instant;

/// Instant et mode d'édition des réglages animables.
#[derive(Clone, Copy)]
pub(super) struct At {
    pub t: f64,
    pub rec: bool,
}

/// Action à lancer une fois le calque relâché.
enum Act {
    /// Rejouer la transition.
    Joined,
    /// Passer dans l'espace d'étalonnage.
    Colors,
    Apply(Drag),
    Mount(Option<MountStyle>),
    Replace,
    /// Donner un autre style au bandeau de nom.
    Restyle(BannerStyle),
    /// Choisir le logo du bandeau.
    Logo,
    /// L'aligner de l'autre côté.
    Flip,
    Find,
    Speed(f64),
    Ramp(Option<Ramp>),
    Cut(CutMode),
    Pick,
    Brush,
    /// Garder le sujet au milieu, ou plus.
    Center(bool),
    /// Montrer ce sujet d'un clic. Vrai : le même, à un autre instant.
    Subject(bool),
    /// Peindre ce qu'on efface.
    Wipe,
    Delete,
    Duplicate,
    See(f64, f64),
    Chase(Chase),
    Voice,
    Open,
    Unmerge,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let id = Id::unique(SOUGHT);
    if let Some(names) = app.show.take() {
        ui.data_mut(|d| d.insert_temp(id, (names, Instant::now())));
    } else if sought(ui).is_some_and(|x| x.1.elapsed().as_secs_f32() > 1.6) {
        ui.data_mut(|d| d.remove::<Sought>(id));
    }
    Frame::new().inner_margin(Margin { left: 14, right: 4, top: 10, bottom: 0 }).show(ui, |ui| {
        let id = app.doc.sel;
        ScrollArea::vertical().id_salt(("reglages", id)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let before = spoken_text(app);
            if app.doc.crowd() {
                return group::panel(app, ui);
            }
            group::linked_line(app, ui);
            // Ses lignes, avant tout le reste.
            let list = app.doc.layer().filter(|l| l.list().is_some()).map(|l| l.id);
            if let Some(id) = list {
                listing::show(app, ui, Some(&[id]));
            }
            // Les points d'une suite d'écrans, dès qu'on touche à l'un d'eux.
            let suite = app.doc.layer().map(|l| l.id).and_then(|id| screens::of(app, id));
            suite.into_iter().for_each(|i| screens::panel(app, ui, i));
            // Un modèle qu'on vient de poser : ses textes d'abord, tous ensemble.
            if let Some(l) = app.doc.layer().filter(|l| l.text().is_none()) {
                let mut ids = app.doc.project.linked(l.id).to_vec();
                ids.retain(|id| Some(*id) != list);
                if ids.len() > 2 {
                    let all: Vec<usize> = ids.iter().filter_map(|id| screens::of(app, *id)).collect();
                    let more = all.first().copied().filter(|i| Some(*i) != suite);
                    more.into_iter().for_each(|i| screens::panel(app, ui, i));
                    let known = &app.doc.project.series;
                    ids.retain(|id| !all.iter().any(|i| known.get(*i).is_some_and(|s| s.holds(*id))));
                    texts(app, ui, Some(&ids));
                    listing::show(app, ui, Some(&ids));
                }
            }
            match id {
                Some(_) if app.doc.sound().is_some() => sounds::panel(app, ui),
                Some(_) if app.doc.layer().is_some() => layer(app, ui),
                Some(_) if app.doc.caption().is_some() => captions::panel(app, ui),
                _ if app.doc.inside() => group::inside(app, ui),
                _ => film(app, ui),
            }
            // Un texte changé dans l'image ou dans ses réglages se remet en page aussi.
            app.doc.project.settle_series();
            giant(app, ui, before);
            ui.add_space(24.0);
        });
    });
}

/// La phrase de l'affiche ouverte, avec son calque.
fn spoken_text(app: &App) -> Option<(u64, String)> {
    let l = app.doc.scene().phrase()?;
    Some((l.id, l.text()?.text.clone()))
}

/// Quand la phrase vient d'être réécrite, le mot géant qui répète sa fin la suit.
fn giant(app: &mut App, ui: &Ui, before: Option<(u64, String)>) {
    let (Some((id, mut old)), Some((now, new))) = (before, spoken_text(app)) else { return };
    if id != now || old == new {
        return;
    }
    // Un champ vidé avant d'être réécrit ne fait pas oublier le mot à remplacer.
    let kept = Id::unique(("phrase effacée", id));
    if old.trim().is_empty() {
        old = ui.data_mut(|d| d.remove_temp(kept)).unwrap_or(old);
    }
    if new.trim().is_empty() {
        ui.data_mut(|d| d.insert_temp(kept, old));
        return;
    }
    let w = app.doc.project.width as f32;
    app.doc.scene_mut().follow(&old, &new, w);
}

// ---------------------------------------------------------------- briques

pub(super) fn section<R>(ui: &mut Ui, title: &str, f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    ui.add_space(3.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE));
    ui.add_space(5.0);
    // Le réglage demandé au clavier est dans une de ces parties : on l'ouvre.
    let whole = sought(ui).filter(|x| x.0.contains(&title));
    let asked = whole.is_some() || sought(ui).is_some() && ["Position", "Place", "Écriture"].contains(&title);
    if let Some((_, since)) = whole {
        // Une partie entière est demandée : elle vient en haut, et son titre s'éclaire un instant.
        let age = since.elapsed().as_secs_f32();
        let row = Rect::from_min_size(ui.cursor().min, vec2(r.width(), 22.0));
        if age < 0.4 {
            ui.scroll_to_rect(row.expand(6.0), Some(Align::TOP));
        }
        ui.painter().rect_filled(row, 5, LIME.gamma_multiply(0.28 * (1.0 - age / 1.6).clamp(0.0, 1.0)));
        ui.ctx().request_repaint();
    }
    CollapsingHeader::new(strong(title, 13.5)).default_open(true).open(asked.then_some(true)).show_unindented(ui, f).body_returned
}

/// Réglages à montrer, et depuis quand.
type Sought = (&'static [&'static str], Instant);
const SOUGHT: &str = "réglage demandé";

fn sought(ui: &Ui) -> Option<Sought> {
    ui.data(|d| d.get_temp(Id::unique(SOUGHT)))
}

pub(super) fn label(ui: &mut Ui, s: &str, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let p = ui.painter_at(r);
    if let Some((_, since)) = sought(ui).filter(|x| x.0.contains(&s)) {
        // Il vient à l'écran, et sa ligne s'éclaire un instant.
        let age = since.elapsed().as_secs_f32();
        if age < 0.3 {
            ui.scroll_to_rect(r.expand(30.0), None);
        }
        let row = r.with_max_x(ui.max_rect().right()).expand2(vec2(3.0, 1.0));
        ui.painter().rect_filled(row, 5, LIME.gamma_multiply(0.28 * (1.0 - age / 1.6).clamp(0.0, 1.0)));
        ui.ctx().request_repaint();
    }
    p.text(r.left_center(), Align2::LEFT_CENTER, s, FontId::proportional(12.5), Color32::from_rgb(0xC9, 0xC9, 0xD2));
}

pub(super) const LABEL: f32 = 92.0;

pub(super) fn wide_button(ui: &mut Ui, name: &str) -> bool {
    ui.add(Button::new(name).min_size(vec2(ui.available_width(), 30.0))).clicked()
}

/// Curseur et valeur sur une ligne. `k` : facteur entre valeur stockée et valeur affichée.
pub(super) fn num(ui: &mut Ui, name: &str, v: &mut f32, range: RangeInclusive<f32>, k: f32, unit: &str) -> bool {
    ui.horizontal(|ui| {
        label(ui, name, LABEL);
        slider(ui, name, v, range, k, unit)
    })
    .inner
}

fn slider(ui: &mut Ui, name: &str, v: &mut f32, range: RangeInclusive<f32>, k: f32, unit: &str) -> bool {
    let mut x = *v * k;
    let before = x;
    let span = range.end() - range.start();
    let dec = if span <= 3.0 {
        2
    } else if span <= 30.0 {
        1
    } else {
        0
    };
    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(40.0);
    let s = Slider::new(&mut x, range).show_value(false).clamping(SliderClamping::Never);
    let tall = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 15.0);
    ui.add(s).widget_info(|| WidgetInfo::slider(true, before as f64, name));
    ui.spacing_mut().interact_size.y = tall;
    let d = DragValue::new(&mut x).speed(span / 250.0).max_decimals(dec).suffix(unit);
    ui.add_sized([62.0, 24.0], d);
    let changed = x != before;
    if changed {
        *v = x / k;
    }
    changed
}

/// Instant dans la vidéo, en secondes, gardé entre deux bornes.
pub(super) fn slide64(ui: &mut Ui, name: &str, v: &mut f64, lo: f64, hi: f64) -> bool {
    let mut x = *v as f32;
    let changed = num(ui, name, &mut x, lo as f32..=hi as f32, 1.0, " s");
    if changed {
        *v = (x as f64).within(lo, hi);
    }
    changed
}

/// Losange qui pose ou retire une image clé.
pub(super) fn key_button(ui: &mut Ui, animated: bool, here: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(17.0, 24.0), Sense::click());
    let c = match (animated, resp.hovered()) {
        (_, true) => Color32::WHITE,
        (true, _) => LIME,
        _ => Color32::from_gray(105),
    };
    let q = Rect::from_center_size(r.center(), Vec2::splat(15.0));
    icon(ui.painter(), q, if here { Icon::DiamondFull } else { Icon::Diamond }, c);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Image clé"));
    let tip = if here { "Retirer l'image clé" } else { "Poser une image clé ici" };
    resp.on_hover_text(tip).clicked()
}

fn key_of<T: motion_core::Lerp>(ui: &mut Ui, a: &mut Anim<T>, at: At) {
    if key_button(ui, a.animated(), a.key_index(at.t).is_some()) {
        a.toggle_key(at.t);
    }
}

fn anum(ui: &mut Ui, name: &str, a: &mut Anim<f32>, at: At, range: RangeInclusive<f32>, k: f32, unit: &str) {
    ui.horizontal(|ui| {
        key_of(ui, a, at);
        label(ui, name, LABEL - 23.0);
        let mut v = a.at(at.t);
        if slider(ui, name, &mut v, range, k, unit) {
            a.set(at.t, v, at.rec);
        }
    });
}

/// Volume d'un son ou d'une vidéo, qui peut changer en cours de route.
pub(super) fn volume(ui: &mut Ui, a: &mut Anim<f32>, at: At) {
    anum(ui, "Volume", a, at, 0.0..=200.0, 100.0, " %");
    a.map(|v| *v = v.clamp(0.0, 4.0));
    let text = if a.animated() {
        "Place la tête de lecture, puis règle le volume : une image clé se pose toute seule."
    } else {
        "Pour qu'il change en cours de route, clique sur le losange."
    };
    ui.label(weak(text));
}

/// Deux valeurs liées à une même image clé : position, taille.
fn apair(ui: &mut Ui, name: &str, a: &mut Anim<motion_core::Vec2>, at: At, tags: [&str; 2], keep: bool) {
    ui.horizontal(|ui| {
        key_of(ui, a, at);
        label(ui, name, LABEL - 23.0);
        let old = a.at(at.t);
        let mut v = old;
        let w = ((ui.available_width() - 6.0) / 2.0).max(40.0);
        ui.add_sized([w, 24.0], DragValue::new(&mut v.x).speed(1.0).max_decimals(0).prefix(tags[0]));
        ui.add_sized([w, 24.0], DragValue::new(&mut v.y).speed(1.0).max_decimals(0).prefix(tags[1]));
        if v != old {
            if keep {
                // Proportions gardées : l'autre côté suit.
                if v.x != old.x {
                    v.y = old.y * v.x.max(1.0) / old.x.max(1.0);
                } else {
                    v.x = old.x * v.y.max(1.0) / old.y.max(1.0);
                }
                v = v2(v.x.max(1.0), v.y.max(1.0));
            }
            a.set(at.t, v, at.rec);
        }
    });
}

fn acolor(ui: &mut Ui, name: &str, a: &mut Anim<Color>, at: At, sw: &[Color]) {
    ui.horizontal(|ui| {
        key_of(ui, a, at);
        label(ui, name, LABEL - 23.0);
        let mut c = a.at(at.t);
        let w = ui.available_width();
        if color_button(ui, &mut c, sw, vec2(w, 24.0)) {
            a.set(at.t, c, at.rec);
        }
    });
}

pub(super) fn color_row(ui: &mut Ui, name: &str, c: &mut Color, sw: &[Color]) {
    ui.horizontal(|ui| {
        label(ui, name, LABEL);
        let w = ui.available_width();
        color_button(ui, c, sw, vec2(w, 24.0));
    });
}

pub(super) fn choice<T: PartialEq + Copy>(ui: &mut Ui, name: &str, v: &mut T, list: &[(T, &str)]) -> bool {
    ui.horizontal(|ui| {
        label(ui, name, LABEL);
        let now = list.iter().find(|x| x.0 == *v).map_or("", |x| x.1);
        let before = *v;
        ComboBox::from_id_salt(name).width(ui.available_width()).selected_text(now).show_ui(ui, |ui| {
            for (x, n) in list {
                ui.selectable_value(v, *x, *n);
            }
        });
        *v != before
    })
    .inner
}

fn fill(ui: &mut Ui, f: &mut Fill, at: At, sw: &[Color], none: &str) {
    let modes = [
        (FillMode::Solid, "Uni"),
        (FillMode::Linear, "Dégradé"),
        (FillMode::Radial, "Halo"),
        (FillMode::None, none),
    ];
    let old = f.mode;
    if segmented(ui, &mut f.mode, &modes) && old == FillMode::Solid && f.c1 == f.c2 {
        // Deux couleurs identiques ne feraient pas de dégradé.
        f.c2 = f.c1.v.shade(0.55).into();
    }
    match f.mode {
        FillMode::None => {}
        FillMode::Solid => acolor(ui, "Couleur", &mut f.c1, at, sw),
        m => {
            let (a, b) = if m == FillMode::Linear { ("Début", "Fin") } else { ("Centre", "Bords") };
            acolor(ui, a, &mut f.c1, at, sw);
            acolor(ui, b, &mut f.c2, at, sw);
            if m == FillMode::Linear {
                num(ui, "Angle", &mut f.angle, 0.0..=360.0, 1.0, "°");
            }
        }
    }
}

/// Ligne de titre d'un effet, avec sa croix. Renvoie vrai si on le retire.
fn effect_head(ui: &mut Ui, name: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(strong(name, 12.5));
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            icon_button(ui, Icon::Close, &format!("Retirer : {name}")).clicked()
        })
        .inner
    })
    .inner
}

// ---------------------------------------------------------------- calque

fn layer(app: &mut App, ui: &mut Ui) {
    let sw = app.doc.project.palette();
    let mut l = app.doc.layer().unwrap().clone();
    let before = l.clone();
    let at = At { t: (app.time - l.start).max(0.0), rec: app.rec };
    let mut act: Option<Act> = None;

    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 28.0), Sense::hover());
        icon(ui.painter(), r.shrink2(vec2(1.0, 4.0)), kind_icon(&l.kind), kind_color(&l.kind));
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::Trash, "Supprimer (Suppr)").clicked() {
                act = Some(Act::Delete);
            }
            if icon_button(ui, Icon::Copy, &say("Dupliquer (Ctrl+D)")).clicked() {
                act = Some(Act::Duplicate);
            }
            let e = TextEdit::singleline(&mut l.name)
                .desired_width(ui.available_width() - 8.0)
                .font(FontId::new(14.0, bold()))
                .background_color(PANEL);
            ui.add(e).on_hover_text("Nom du calque");
        });
    });
    if l.locked {
        ui.horizontal(|ui| {
            ui.label(weak("Calque verrouillé"));
            if ui.button("Déverrouiller").clicked() {
                l.locked = false;
            }
        });
    }
    let free = !before.locked;
    let shot = matches!(l.kind, Kind::Camera(_));
    if shot {
        // Ses réglages changent aussi les calques qu'elle filme : ils agissent directement sur le projet.
        if l != before {
            *app.doc.layer_mut().unwrap() = l;
        }
        ui.add_enabled_ui(free, |ui| {
            camera::panel(app, ui);
            journey(app, ui);
        });
        match act {
            Some(Act::Delete) => app.doc.delete(app.time),
            Some(Act::Duplicate) => app.doc.duplicate(),
            _ => {}
        }
        return;
    }
    ui.add_enabled_ui(free, |ui| {
        if matches!(l.kind, Kind::Ground) {
            section(ui, "Fond", |ui| {
                fill(ui, &mut l.fill, at, &sw, "Vide");
                ui.label(weak("Il remplit l'image derrière ce qui est sur les pistes plus hautes. Sans lui, on voit la vidéo du dessous, ou du noir.").size(12.0));
            });
            return;
        }
        if let Kind::Pass(t) = &l.kind {
            // Sa durée est celle de sa barre.
            let was = Transition { dur: l.len() as f32, ..t.clone() };
            let (mut t, on) = (was.clone(), Hook::Enter(l.id));
            section(ui, "Transition", |ui| {
                ui.label(weak("Elle passe de ce qu'on voit avant la coupe à ce qu'on voit après.").size(12.0));
                let r = passage::controls(app, ui, &mut t, on);
                if r || ui.button("Voir la transition").clicked() {
                    act = Some(Act::Joined);
                }
            });
            if t != was {
                if t.dur != was.dur {
                    spread(&mut l, t.dur as f64, app.doc.project.duration());
                }
                if l.name == was.kind.label() {
                    l.name = t.kind.label().into();
                }
                l.kind = Kind::Pass(t);
            }
            return;
        }
        if let Kind::Adjust(g) = &mut l.kind {
            section(ui, "Étalonnage", |ui| {
                ui.label(weak("Il change les couleurs de tout ce qui est sur les pistes plus basses, le temps de sa barre.").size(12.0));
                if grading(ui, Some(g)) {
                    act = Some(Act::Colors);
                }
            });
            section(ui, "Place", |ui| anum(ui, "Opacité", &mut l.opacity, at, 0.0..=100.0, 100.0, " %"));
            return;
        }
        key_section(ui, &mut l, at, app.frame_len());
        match film::panel(app, ui, &mut l, at) {
            None => {}
            Some(film::Ask::Replace) => act = Some(Act::Replace),
            Some(film::Ask::Find) => act = Some(Act::Find),
            Some(film::Ask::Speed(x)) => act = Some(Act::Speed(x)),
            Some(film::Ask::Ramp(r)) => act = Some(Act::Ramp(r)),
            Some(film::Ask::Apply(d)) => act = Some(Act::Apply(d)),
        }
        match &mut l.kind {
            Kind::Pass(_) | Kind::Camera(_) | Kind::Ground | Kind::Adjust(_) => {}
            Kind::Toon(_) => super::folk::panel(app, ui, &mut l, at.t, &sw),
            Kind::Block(b) if b.list.is_some() => {
                ui.add_space(4.0);
                if wide_button(ui, &say("Séparer en calques (Ctrl+Maj+G)")) {
                    act = Some(Act::Unmerge);
                }
                ui.label(weak("Chaque texte se place alors à la main ; la mise en page n'est plus automatique.").size(12.0));
            }
            Kind::Block(b) => {
                section(ui, "Bloc", |ui| {
                    let n = b.layers.len();
                    let s = if n > 1 { "s" } else { "" };
                    ui.label(weak(format!("{n} calque{s} fusionné{s}. Les effets et les animations ci-dessous s'appliquent à l'ensemble.")).size(12.0));
                    if wide_button(ui, "Ouvrir le bloc") {
                        act = Some(Act::Open);
                    }
                    if wide_button(ui, &say("Défusionner (Ctrl+Maj+G)")) {
                        act = Some(Act::Unmerge);
                    }
                });
            }
            Kind::Text(t) => {
                section(ui, "Texte", |ui| text(ui, t, &mut app.focus_text, &mut l.name));
                if t.ticker == 0.0 {
                    let voice = section(ui, "Mot par mot", |ui| spoken(ui, t, &mut l.enter, l.end - l.start));
                    if voice == Some(true) {
                        act = Some(Act::Voice);
                    }
                    section(ui, "Compteur", |ui| {
                        climbing(ui, t, l.end - l.start);
                        turning(ui, t, at.t, l.end - l.start);
                    });
                }
            }
            Kind::Label(k) => {
                let own = before.enter.is_none() || before.exit.is_none();
                let turn = section(ui, "Étiquette", |ui| tag(ui, k, &mut l.name, &mut app.focus_text, own, &sw));
                if turn == Some(true) {
                    act = Some(Act::Chase(Chase::Pin(k.pin.is_none())));
                }
            }
            Kind::Banner(b) => {
                let own = before.enter.is_none() || before.exit.is_none();
                let logo = b.logo.and_then(|id| app.doc.project.assets.get(&id)).cloned();
                let ask = section(ui, "Bandeau de nom", |ui| banner(ui, b, &mut l.name, &mut app.focus_text, own, logo, &sw));
                if let Some(a) = ask.flatten() {
                    act = Some(a);
                }
            }
            Kind::Shape(s) => {
                section(ui, "Forme", |ui| {
                    let detail = s.shape.is_detail();
                    let list: Vec<_> = ShapeKind::ALL.into_iter().filter(|k| k.0.is_detail() == detail).collect();
                    choice(ui, "Type", &mut s.shape, &list);
                    apair(ui, "Taille", &mut s.size, at, ["L  ", "H  "], false);
                    match s.shape {
                        ShapeKind::Rect => {
                            num(ui, "Coins ronds", &mut s.radius, 0.0..=200.0, 1.0, "");
                            num(ui, "Biseau", &mut s.slant, -200.0..=200.0, 1.0, "");
                        }
                        ShapeKind::Polygon | ShapeKind::Star => {
                            let mut n = s.sides as f32;
                            let name = if s.shape == ShapeKind::Star { "Branches" } else { "Côtés" };
                            if num(ui, name, &mut n, 3.0..=24.0, 1.0, "") {
                                s.sides = n.round().clamp(3.0, 60.0) as u32;
                            }
                        }
                        _ => {}
                    }
                    if matches!(s.shape, ShapeKind::Star | ShapeKind::Ring | ShapeKind::Cross | ShapeKind::Arrow | ShapeKind::Corner) {
                        let name = match s.shape {
                            ShapeKind::Star | ShapeKind::Ring => "Creux",
                            _ => "Épaisseur",
                        };
                        if num(ui, name, &mut s.inner, 2.0..=99.0, 100.0, " %") {
                            s.inner = s.inner.clamp(0.02, 0.995);
                        }
                    }
                    if s.shape == ShapeKind::Barcode {
                        if ui.button("Autre code").clicked() {
                            s.sides = s.sides.wrapping_add(1);
                        }
                    } else if detail && num(ui, "Épaisseur", &mut s.inner, 1.0..=20.0, 20.0, "") {
                        s.inner = s.inner.clamp(0.03, 1.0);
                    }
                    if s.shape == ShapeKind::Paper {
                        if num(ui, "Déchirure", &mut s.inner, 2.0..=100.0, 100.0, " %") {
                            s.inner = s.inner.clamp(0.02, 1.0);
                        }
                        if ui.button("Autre déchirure").clicked() {
                            s.sides = s.sides.wrapping_add(1);
                        }
                    }
                    if s.shape == ShapeKind::Bubble {
                        num(ui, "Pointe", &mut s.slant, -100.0..=100.0, 100.0, " %");
                    }
                    if s.shape == ShapeKind::Ring {
                        anum(ui, "Tracé", &mut s.sweep, at, 0.0..=100.0, 100.0, " %");
                    }
                });
            }
            Kind::Image(i) => {
                let video = i.video.is_some();
                let picture = app.doc.media_of(&before).map(|m| m.size());
                let logo = !video && app.doc.project.assets.get(&i.asset).is_some_and(|a| a.bright().is_some());
                section(ui, if video { "Image" } else { "Photo" }, |ui| {
                    let b = Button::new("Remplacer la photo…").min_size(vec2(ui.available_width(), 30.0));
                    let tip = "La nouvelle image garde la place et les animations. Une vidéo convient aussi.";
                    if !video && ui.add(b).on_hover_text(tip).clicked() {
                        act = Some(Act::Replace);
                    }
                    // Dans un cadre, l'image se recadre au lieu de se déformer.
                    apair(ui, "Taille", &mut i.size, at, ["L  ", "H  "], i.mount.is_none());
                    if i.mount.as_ref().is_none_or(|m| m.style == MountStyle::Full) {
                        num(ui, "Coins ronds", &mut i.radius, 0.0..=300.0, 1.0, "");
                    }
                    if logo {
                        switch(ui, "Logo en clair", &mut i.light);
                    }
                    let k = &mut i.look;
                    segmented(
                        ui,
                        &mut k.tone,
                        &[
                            (PhotoTone::Original, "Couleurs"),
                            (PhotoTone::Mono, "Noir et blanc"),
                            (PhotoTone::Duo, "Deux tons"),
                        ],
                    );
                    if k.tone == PhotoTone::Duo {
                        color_row(ui, "Ombres", &mut k.dark, &sw);
                        color_row(ui, "Lumières", &mut k.light, &sw);
                    }
                    num(ui, "Contraste", &mut k.contrast, 0.0..=100.0, 100.0, " %");
                    num(ui, "Trame", &mut k.halftone, 0.0..=100.0, 100.0, " %");
                    if k.halftone > 0.0 {
                        num(ui, "Points", &mut k.dot, 3.0..=40.0, 1.0, "");
                        k.dot = k.dot.max(2.0);
                    }
                });
                section(ui, "Cadre", |ui| mount(ui, i, picture, at, &sw, &mut act));
                if i.video.is_some() {
                    section(ui, "Enlever le grain", |ui| neat(ui, i));
                }
                section(ui, "Agrandir en qualité", |ui| fine(app, ui, &before, i, at.t));
                if i.video.is_some() {
                    section(ui, "Stabiliser", |ui| steadied(app, ui, &before, i));
                }
                section(ui, "Étalonnage", |ui| {
                    if grading(ui, i.grade.as_deref_mut()) {
                        act = Some(Act::Colors);
                    }
                });
                section(ui, "Garder au centre", |ui| centered(app, ui, &before, i, &mut act));
                section(ui, "Effacer au pinceau", |ui| erased(app, ui, i, &mut act));
                section(ui, "Fond", |ui| background(app, ui, i, &sw, &mut act));
            }
            Kind::Globe(g) => {
                section(ui, "Globe", |ui| {
                    segmented(ui, &mut g.style, &[(GlobeStyle::Dots, "Points"), (GlobeStyle::Solid, "Plein")]);
                    if num(ui, "Rayon", &mut g.radius, 20.0..=1200.0, 1.0, "") {
                        g.radius = g.radius.max(5.0);
                    }
                    num(ui, "Rotation", &mut g.speed, -120.0..=120.0, 1.0, "°/s");
                    num(ui, "Longitude", &mut g.longitude, -180.0..=180.0, 1.0, "°");
                    num(ui, "Inclinaison", &mut g.latitude, -80.0..=80.0, 1.0, "°");
                    color_row(ui, "Océan", &mut g.ocean, &sw);
                    color_row(ui, "Grille", &mut g.grid, &sw);
                });
            }
            Kind::Decor(d) => {
                section(ui, "Décor", |ui| {
                    choice(ui, "Type", &mut d.style, &DecorStyle::ALL);
                    if d.style.is_place() {
                        return;
                    }
                    let mut n = d.count as f32;
                    if !d.style.is_matter() && num(ui, "Quantité", &mut n, 1.0..=200.0, 1.0, "") {
                        d.count = n.round().clamp(1.0, 600.0) as u32;
                    }
                    if num(ui, "Taille", &mut d.scale, 10.0..=400.0, 100.0, " %") {
                        d.scale = d.scale.max(0.05);
                    }
                    num(ui, "Vitesse", &mut d.speed, 0.0..=400.0, 100.0, " %");
                    if !matches!(d.style, DecorStyle::Wall | DecorStyle::Plaster | DecorStyle::Dots | DecorStyle::Diamonds) {
                        num(ui, "Angle", &mut d.angle, -180.0..=180.0, 1.0, "°");
                    }
                    if ui.button("Autre disposition").clicked() {
                        d.seed = d.seed.wrapping_add(1);
                    }
                });
            }
        }
        if l.follow.is_some() || app.doc.has_ground(l.id) {
            section(ui, "Suivre un objet", |ui| chase(app, ui, &mut l, at, &mut act));
        }
        if !matches!(l.kind, Kind::Image(_) | Kind::Block(_) | Kind::Toon(_)) {
            let name = match l.kind {
                Kind::Label(_) => "Bandeau",
                Kind::Banner(_) => "Couleur du bandeau",
                _ => "Couleur",
            };
            section(ui, name, |ui| fill(ui, &mut l.fill, at, &sw, "Vide"));
        }

        section(ui, "Animations", |ui| {
            motions(ui, &mut l, &mut act);
        });
        section(ui, "Effets", |ui| effects(ui, &mut l, at, &sw, &mut act));
        // Ce que fait la caméra qui le filme, s'il y en a une à cet instant.
        let now = (at.t + l.start).within(l.start, l.end - 1e-3);
        let over = app.doc.scene().camera_over(&before, now).and_then(Layer::filming).filter(|_| l.follow.is_none());
        if let Some(f) = over.filter(|f| f.travel > 0.0) {
            section(ui, "Profondeur", |ui| depth(ui, &mut l, &f, now));
        } else if over.is_some_and(|f| f.eye().is_some()) {
            section(ui, "Profondeur", |ui| camera::depth(ui, &mut l));
        }
        section(ui, "Position", |ui| place(ui, &mut l, at));
    });

    if l != before {
        *app.doc.layer_mut().unwrap() = l;
    }
    match act {
        None => {}
        Some(Act::Delete) => app.doc.delete(app.time),
        Some(Act::Duplicate) => app.doc.duplicate(),
        Some(Act::Replace) => app.ask_media(app.doc.sel, Pick::Both),
        Some(Act::Restyle(style)) => app.doc.restyle(before.id, style),
        Some(Act::Flip) => app.doc.flip(before.id),
        Some(Act::Logo) => app.ask_media(app.doc.sel, Pick::Photo),
        Some(Act::Find) => {
            if let Some(v) = app.doc.video().cloned() {
                app.ask_lost(v);
            }
        }
        Some(Act::Speed(x)) => app.doc.set_speed(before.id, x),
        Some(Act::Ramp(r)) => {
            app.doc.set_ramp(before.id, r);
            if let Some(r) = r {
                app.show_film(r.at);
            }
        }
        Some(Act::Cut(mode)) => {
            let t = app.time;
            app.doc.set_cut(before.id, mode, t);
        }
        Some(Act::Mount(style)) => app.doc.set_mount(before.id, style),
        Some(Act::Pick) => app.stage.pick = if app.stage.pick.is_some() { None } else { Some(before.id) },
        Some(Act::Brush) => app.open_retouch(before.id),
        Some(Act::Wipe) => app.open_wipe(before.id),
        Some(Act::Subject(fix)) => app.ask_subject(before.id, fix),
        Some(Act::Center(on)) => match on {
            true => app.drop_on(before.id, Drag::Effect(Effect::Center)),
            false => _ = app.doc.set_center(before.id, false),
        },
        Some(Act::Apply(d)) => app.drop_on(before.id, d),
        Some(Act::See(a, b)) => app.preview(a, b),
        Some(Act::Joined) => app.show_join(Hook::Enter(before.id)),
        Some(Act::Colors) => app.grade_space(true),
        Some(Act::Voice) => app.open_voice(None),
        Some(Act::Open) => app.open_block(before.id),
        Some(Act::Unmerge) => app.unmerge(),
        Some(Act::Chase(c)) => {
            let (id, now) = (before.id, app.time);
            match c {
                Chase::Choose => app.ask_object(id),
                Chase::Here => {
                    if let Some(at) = tie::dot(&app.doc.project, &before, at.t) {
                        app.tie(id, at);
                    }
                }
                Chase::Release => app.doc.release(id, now),
                Chase::Forget => app.doc.forget_fixes(id),
                Chase::See(t) => app.seek(t),
                Chase::Pin(on) => app.doc.pin(id, on, now),
            }
        }
    }
}

/// Papier autour d'une photo ou d'une vidéo, et partie montrée.
fn mount(ui: &mut Ui, i: &mut ImageProps, picture: Option<(f32, f32)>, at: At, sw: &[Color], act: &mut Option<Act>) {
    let mut style = i.mount.as_ref().map(|m| m.style);
    let mut list = vec![(None, "Sans cadre")];
    list.extend(MountStyle::ALL.map(|(s, n)| (Some(s), if s == MountStyle::Full { "Recadrée" } else { n })));
    if choice(ui, "Style", &mut style, &list) {
        *act = Some(Act::Mount(style));
    }
    let Some(m) = &mut i.mount else { return };
    if !matches!(m.style, MountStyle::Full | MountStyle::Brush) {
        color_row(ui, "Papier", &mut m.color, sw);
        if num(ui, "Épaisseur", &mut m.border, 0.0..=20.0, 100.0, " %") {
            m.border = m.border.clamp(0.0, 0.3);
        }
    }
    switch(ui, "Scotch", &mut m.tape);
    if num(ui, "Zoom", &mut m.zoom, 100.0..=500.0, 100.0, " %") {
        m.zoom = m.zoom.clamp(1.0, 20.0);
    }
    // Rien à déplacer dans le sens où la photo se voit déjà en entier.
    let z = i.size.at(at.t);
    let window = m.window(motion_core::geom::Box2::centered(z.x, z.y));
    let part = picture.map_or([0.0; 4], |(w, h)| m.part(window, w, h));
    let hidden = [part[2] - part[0] < 0.995, part[3] - part[1] < 0.995];
    for ((name, v), some) in [("Cadrage X", &mut m.x), ("Cadrage Y", &mut m.y)].into_iter().zip(hidden) {
        if some && num(ui, name, v, -100.0..=100.0, 100.0, " %") {
            *v = v.clamp(-1.0, 1.0);
        }
    }
}

/// Résumé d'un étalonnage. Vrai si on veut le régler.
fn grading(ui: &mut Ui, g: Option<&mut motion_core::Grade>) -> bool {
    if let Some(g) = g.filter(|g| !g.is_empty()) {
        let n = g.steps.len();
        let s = if n > 1 { "s" } else { "" };
        let mut on = g.on;
        if switch(ui, &format!("{n} correction{s}"), &mut on) {
            g.on = on;
        }
    }
    wide_button(ui, "Régler les couleurs")
}

/// Ce qu'on retire d'une photo ou d'une vidéo.
fn background(app: &App, ui: &mut Ui, i: &mut ImageProps, sw: &[Color], act: &mut Option<Act>) {
    let mut mode = i.cut.mode;
    let modes = [(CutMode::Keep, "Garder"), (CutMode::Auto, "Supprimer"), (CutMode::Key, "Couleur unie"), (CutMode::Sky, "Ciel")];
    if segmented(ui, &mut mode, &modes) {
        *act = Some(Act::Cut(mode));
    }
    let photo = app.doc.project.assets.get(&i.asset).filter(|_| i.video.is_none());
    let film = app.doc.project.videos.get(&i.asset).filter(|_| i.video.is_some());
    if photo.is_some_and(|a| !a.has_holes()) && i.back_of.is_none() {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 6.0) / 2.0;
            let list = [("En profondeur", Effect::Depth, "Le sujet passe devant, le décor se rebouche derrière lui"), ("Titre derrière", Effect::Behind, "Un grand titre se glisse entre le sujet et son décor")];
            for (name, e, tip) in list {
                if ui.add(Button::new(name).min_size(vec2(w, 28.0))).on_hover_text(tip).clicked() {
                    *act = Some(Act::Apply(Drag::Effect(e)));
                }
            }
        });
    }
    match i.cut.mode {
        CutMode::Keep | CutMode::Paint => return,
        CutMode::Auto => {
            let fault = photo.and_then(|a| a.mask_error()).or_else(|| film.and_then(|v| v.people_error()));
            if let Some(e) = fault {
                ui.add(Label::new(RichText::new(e).color(REC)).wrap());
                return;
            }
            if photo.is_some_and(|a| !a.mask_done()) {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(16.0).color(LIME));
                    ui.label("Détourage en cours…");
                });
                return;
            }
            if let Some(f) = film.and_then(|v| v.people_progress(For::Preview)) {
                progress(ui, "Détourage", f);
            }
            if film.is_some() {
                let s = "Dans une vidéo, seules les personnes sont reconnues. Pour un objet, filme-le devant un fond uni.";
                ui.add(Label::new(weak(s).size(12.0)).wrap());
            }
        }
        CutMode::Sky => {
            let s = "Le ciel s'en va, les immeubles et les arbres restent : pose un autre ciel dessous, ou un titre.";
            ui.add(Label::new(weak(s).size(12.0)).wrap());
        }
        CutMode::Key => {
            color_row(ui, "Couleur", &mut i.cut.key, sw);
            let on = app.stage.pick.is_some();
            let name = if on { "Clique sur le fond, dans l'image" } else { "Choisir la couleur dans l'image" };
            let b = Button::new(name).selected(on).min_size(vec2(ui.available_width(), 28.0));
            if ui.add(b).clicked() {
                *act = Some(Act::Pick);
            }
            num(ui, "Tolérance", &mut i.cut.tol, 0.0..=100.0, 100.0, " %");
            i.cut.tol = i.cut.tol.clamp(0.0, 1.0);
        }
    }
    num(ui, "Bord", &mut i.cut.edge, -100.0..=100.0, 100.0, " %");
    i.cut.edge = i.cut.edge.clamp(-1.0, 1.0);
    ui.horizontal(|ui| {
        ui.add_space(LABEL + 6.0);
        ui.label(weak("← plus serré   plus large →").size(11.0));
    });
    if photo.is_some() || film.is_some_and(|v| !v.is_lost()) {
        let b = Button::new("Retoucher au pinceau…").min_size(vec2(ui.available_width(), 30.0));
        let tip = if film.is_some() {
            "Peins ce qu'il faut garder ou effacer sur une image : ton trait suit dans les autres"
        } else {
            "Peins ce qu'il faut garder ou effacer"
        };
        if ui.add(b).on_hover_text(tip).clicked() {
            *act = Some(Act::Brush);
        }
    }
    if let Some(v) = film.filter(|_| !i.cut.touches.is_empty()) {
        if let Some(e) = v.trail_error() {
            ui.add(Label::new(RichText::new(e).color(REC)).wrap());
        } else if let Some(f) = v.trail_progress(For::Preview) {
            progress(ui, "Suivi des coups de pinceau", f);
        }
    }
}

/// Une vidéo pleine de grain, rendue nette.
fn neat(ui: &mut Ui, i: &mut ImageProps) {
    let note = |ui: &mut Ui, s: &str| ui.add(Label::new(weak(s).size(12.0)).wrap());
    let mut on = i.neat.is_some();
    if switch(ui, "Enlever le grain", &mut on) {
        i.neat = on.then(motion_core::Neat::default);
    }
    let Some(s) = &mut i.neat else {
        note(ui, "Pour une vidéo filmée avec peu de lumière. Chaque détail est cherché dans les images voisines : l'image devient nette, elle n'est pas lissée.");
        return;
    };
    num(ui, "Force", &mut s.force, 0.0..=100.0, 100.0, " %");
    num(ui, "Détails", &mut s.detail, 0.0..=100.0, 100.0, " %");
    s.sanitize();
    note(ui, "« Force » : 50 % retire juste le grain trouvé dans ta vidéo. « Détails » rend du piqué aux contours et aux matières. L'export est plus soigné que l'aperçu, et prend plus de temps.");
}

/// Une image plus petite que l'écran, agrandie sans devenir floue.
fn fine(app: &App, ui: &mut Ui, l: &Layer, i: &mut ImageProps, t: f64) {
    let note = |ui: &mut Ui, s: &str| ui.add(Label::new(weak(s).size(12.0)).wrap());
    let mut on = i.look.fine > 0.0;
    if switch(ui, "Agrandir en qualité", &mut on) {
        i.look.fine = if on { crate::doc::FINE } else { 0.0 };
    }
    if on {
        num(ui, "Netteté", &mut i.look.fine, 1.0..=100.0, 100.0, " %");
        i.look.fine = i.look.fine.within(0.01, 1.0);
    }
    // Pixels d'écran en 4K pour un pixel de l'image.
    let p = &app.doc.project;
    let wide = match i.video {
        Some(_) => p.videos.get(&i.asset).map(|v| v.width as f32),
        None => p.assets.get(&i.asset).map(|a| a.image.width() as f32),
    };
    let Some(wide) = wide.filter(|w| *w > 0.0) else { return };
    let zoom = i.size.at(t).x * l.scale.at(t).x.abs() / wide * 2160.0 / p.width.min(p.height).max(1) as f32;
    let zoom = format!("{zoom:.1}").replace('.', ",");
    note(ui, &if zoom == "1,0" || zoom.starts_with("0,") {
        "Dans une vidéo 4K, cette image n'est pas agrandie : elle est déjà nette.".into()
    } else if on {
        format!("Agrandie {zoom} fois dans une vidéo 4K. Les contours restent nets, sans marches d'escalier. Aucun détail n'est inventé.")
    } else {
        format!("Agrandie {zoom} fois dans une vidéo 4K. Active-le pour des contours nets au lieu d'une image un peu floue.")
    });
}

/// Une vidéo qui tremble, rendue calme.
fn steadied(app: &App, ui: &mut Ui, l: &Layer, i: &mut ImageProps) {
    let note = |ui: &mut Ui, s: &str| ui.add(Label::new(weak(s).size(12.0)).wrap());
    let mut on = i.steady.is_some();
    if switch(ui, "Stabiliser la vidéo", &mut on) {
        i.steady = on.then(motion_core::Steady::default);
    }
    let Some(s) = &mut i.steady else {
        note(ui, "Filmée à la main, elle ne tremble plus. L'image est un peu agrandie, pour que ses bords ne se voient jamais.");
        return;
    };
    segmented(ui, &mut s.still, &[(false, "Mouvement doux"), (true, "Plan fixe")]);
    if !s.still {
        num(ui, "Force", &mut s.force, 0.0..=100.0, 100.0, " %");
        s.force = s.force.clamp(0.0, 1.0);
    }
    let Some(v) = app.doc.project.videos.get(&i.asset) else { return };
    if let Some(e) = v.sway_error() {
        ui.add(Label::new(RichText::new(e).color(REC)).wrap());
    } else if let Some(c) = motion_core::steady::plan(&app.doc.project, l) {
        // Ce que donne le réglage d'avant ce geste : l'image suivante le met à jour.
        let was = matches!(&l.kind, Kind::Image(i) if i.steady.is_some_and(|s| s.still));
        if was && !c.still {
            ui.add(Label::new(RichText::new("La caméra bouge trop pour un plan fixe : son mouvement est seulement adouci.").color(TEXT).size(12.5)).wrap());
        }
        let more = ((c.zoom - 1.0) * 100.0).round();
        note(ui, &if more < 1.0 { "Image presque pas agrandie.".into() } else { format!("Image agrandie de {more:.0} % pour cacher les bords.") });
    } else if let Some(f) = v.sway_progress(For::Preview) {
        progress(ui, "Étude de la caméra", f);
    }
}

/// Le sujet qui reste au milieu de l'écran.
fn centered(app: &App, ui: &mut Ui, l: &Layer, i: &mut ImageProps, act: &mut Option<Act>) {
    let note = |ui: &mut Ui, s: &str| ui.add(Label::new(weak(s).size(12.0)).wrap());
    let mut on = i.center.is_some();
    if switch(ui, "Garder le sujet au milieu", &mut on) {
        *act = Some(Act::Center(on));
    }
    let photo = app.doc.project.assets.get(&i.asset).filter(|_| i.video.is_none());
    let film = app.doc.project.videos.get(&i.asset).filter(|_| i.video.is_some());
    let Some(c) = &mut i.center else {
        note(ui, "L'image glisse et grossit juste ce qu'il faut pour qu'une personne, ou ce que tu montres d'un clic, reste au milieu de l'écran.");
        return;
    };
    let auto = c.marks.is_empty();
    let plan = motion_core::center::plan(&app.doc.project, l);
    let fault = match film {
        Some(v) if auto => v.people_error(),
        Some(v) => v.paths_error(),
        None => photo.filter(|_| auto).and_then(|a| a.mask_error()),
    };
    let late = photo.is_some_and(|a| auto && !a.has_holes() && !a.mask_done());
    if let Some(e) = fault {
        ui.add(Label::new(RichText::new(e).color(REC)).wrap());
    } else if let Some(f) = app.doc.project.center_progress(l) {
        progress(ui, if auto { "Recherche des personnes" } else { "Suivi du sujet" }, f);
    } else if late {
        ui.horizontal(|ui| {
            ui.add(Spinner::new().size(16.0).color(LIME));
            ui.label("Recherche du sujet…");
        });
    } else if plan.as_ref().is_some_and(|p| p.done && !p.found) {
        let s = if film.is_some() { "Aucune personne trouvée dans cette vidéo. Montre ton sujet d'un clic :" } else { "Aucun sujet trouvé dans cette photo. Montre-le d'un clic :" };
        ui.add(Label::new(RichText::new(s).color(TEXT).size(12.5)).wrap());
    } else if auto {
        note(ui, if film.is_some() { "Les personnes sont trouvées toutes seules." } else { "Le sujet est trouvé tout seul." });
    } else {
        note(ui, "Le sujet que tu as montré reste au milieu.");
    }
    if app.stage.star.is_some() {
        note(ui, "Dans l'image, clique sur un détail net de ton sujet\u{a0}: un visage, un logo, un phare. Échap pour annuler.");
    } else {
        ui.horizontal(|ui| {
            let w = if auto { ui.available_width() } else { (ui.available_width() - 6.0) / 2.0 };
            let name = if auto { "Choisir le sujet…" } else { "Autre sujet…" };
            if ui.add_sized([w, 28.0], Button::new(name)).on_hover_text("Un animal, une voiture, un ballon : clique dessus dans l'image").clicked() {
                *act = Some(Act::Subject(false));
            }
            if !auto && ui.add_sized([w, 28.0], Button::new("Automatique")).on_hover_text("Trouver les personnes toutes seules").clicked() {
                c.marks.clear();
            }
        });
        if !auto && film.is_some() {
            if ui.add_sized([ui.available_width(), 28.0], Button::new("Corriger ici…")).on_hover_text("S'il a glissé à cet instant, remontre-le").clicked() {
                *act = Some(Act::Subject(true));
            }
        }
    }
    let mut own = c.zoom.is_none();
    if switch(ui, "Zoom automatique", &mut own) {
        let now = plan.as_ref().map_or(1.2, |p| (p.zoom * 20.0).round() / 20.0);
        c.zoom = (!own).then_some(now);
    }
    if let Some(z) = &mut c.zoom {
        num(ui, "Zoom", z, 100.0..=400.0, 100.0, " %");
        *z = z.clamp(1.0, 4.0);
    }
    if film.is_some() {
        num(ui, "Douceur", &mut c.calm, 0.0..=100.0, 100.0, " %");
        c.calm = c.calm.clamp(0.0, 1.0);
    }
}

/// Ce qu'on efface de l'image au pinceau.
fn erased(app: &App, ui: &mut Ui, i: &mut ImageProps, act: &mut Option<Act>) {
    let film = app.doc.project.videos.get(&i.asset).filter(|_| i.video.is_some());
    let photo = app.doc.project.assets.get(&i.asset).filter(|_| i.video.is_none());
    match i.wipe.as_ref().filter(|w| !w.is_idle()) {
        None => {
            let s = "L'ombre d'un drone, un micro, une date, une poussière\u{a0}: peins dessus une seule fois, ça disparaît, et le décor autour prend sa place.";
            ui.add(Label::new(weak(s).size(12.0)).wrap());
        }
        Some(w) => {
            let fault = film.and_then(|v| v.wipe_error()).or_else(|| photo.and_then(|a| a.wipe_error(w)));
            if let Some(e) = fault {
                ui.add(Label::new(RichText::new(e).color(REC)).wrap());
            } else if let Some(f) = film.and_then(|v| v.wipe_progress(For::Preview)) {
                progress(ui, "Effacement", f);
            } else if photo.is_some_and(|a| !a.wipe_done(w)) {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(16.0).color(LIME));
                    ui.label("Effacement en cours…");
                });
            }
        }
    }
    let some = i.wipe.is_some();
    if film.is_some_and(|v| v.is_lost()) {
        return;
    }
    ui.horizontal(|ui| {
        let w = if some { (ui.available_width() - 6.0) / 2.0 } else { ui.available_width() };
        if ui.add_sized([w, 30.0], Button::new(if some { "Modifier…" } else { "Peindre ce qui doit disparaître…" })).clicked() {
            *act = Some(Act::Wipe);
        }
        if some && ui.add_sized([w, 30.0], Button::new("Tout remettre")).on_hover_text("L'image revient telle qu'elle était").clicked() {
            i.wipe = None;
        }
    });
}

fn progress(ui: &mut Ui, name: &str, part: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3, ui.visuals().extreme_bg_color);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * part, r.height())), 3, LIME);
    ui.label(format!("{name}… {:.0} %", part * 100.0));
}

fn text(ui: &mut Ui, t: &mut TextProps, focus: &mut bool, name: &mut String) {
    let old = t.text.replace('\n', " ");
    let mut lay = spell::lay(Some(15.0), true);
    let e = TextEdit::multiline(&mut t.text).desired_rows(2).desired_width(f32::INFINITY).font(FontId::proportional(15.0)).layouter(&mut lay);
    let out = e.show(ui);
    if (spell::under(ui, &mut t.text) || out.response.changed()) && *name == old {
        // Le calque porte le nom de son texte tant qu'on ne l'a pas renommé.
        *name = t.text.replace('\n', " ");
    }
    if std::mem::take(focus) {
        select_all(ui, out, &t.text);
    }
    face(ui, &mut t.font, &mut t.weight);
    if num(ui, "Taille", &mut t.size, 10.0..=700.0, 1.0, "") {
        t.size = t.size.max(4.0);
        // Un réglage voulu l'emporte sur la réduction automatique.
        let w = motion_core::text::layout(&TextProps { fit: 0.0, ..t.clone() }).area.map_or(0.0, |a| a.w());
        if t.fit > 0.0 && w > t.fit {
            t.fit = w;
        }
    }
    num(ui, "Espacement", &mut t.tracking, -120.0..=400.0, 1.0, "");
    if t.text.contains('\n') {
        num(ui, "Interligne", &mut t.line_height, 60.0..=200.0, 100.0, " %");
    }
    segmented(ui, &mut t.align, &[(TextAlign::Left, "Gauche"), (TextAlign::Center, "Centre"), (TextAlign::Right, "Droite")]);
    switch(ui, "Majuscules", &mut t.caps);
    let mut roll = t.ticker != 0.0;
    if switch(ui, "Texte défilant", &mut roll) {
        t.ticker = if roll { 190.0 } else { 0.0 };
    }
    if !roll {
        switch(ui, "Curseur qui clignote", &mut t.caret);
    }
    if roll {
        num(ui, "Vitesse", &mut t.ticker, 20.0..=800.0, 1.0, "");
        t.ticker = t.ticker.max(1.0);
        num(ui, "Largeur", &mut t.ticker_width, 100.0..=2200.0, 1.0, "");
    }
}

/// Un texte dit par une voix : ses mots arrivent un à un. Renvoie vrai pour ouvrir « Ma voix ».
fn spoken(ui: &mut Ui, t: &mut TextProps, enter: &mut Option<Motion>, len: f64) -> bool {
    let mut on = !t.spoken.is_empty();
    if switch(ui, "Un mot après l'autre", &mut on) {
        let n = motion_core::text::words(&t.text).len().max(1);
        // Même un long texte est dit avant la fin du calque.
        let gap = SPOKEN_GAP.min((len as f32 - 0.6).max(0.1) / n as f32);
        t.spoken = if on { (0..n).map(|i| 0.1 + i as f32 * gap).collect() } else { Vec::new() };
        if on && enter.is_none() {
            *enter = Some(Motion::new(Preset::Blur, 0.4).smooth());
        }
    }
    let mut voice = false;
    if on {
        ui.label(weak("Tire les repères des mots sur la barre du calque pour changer leur moment.").size(12.0));
        voice = wide_button(ui, "Caler les mots sur ma voix…");
    }
    if t.text.contains('\n') || t.punch.is_some() {
        let mut big = t.punch.is_some();
        if switch(ui, "Dernière ligne à part", &mut big) {
            t.punch = big.then(|| Punch { scale: 1.5, weight: t.weight.max(800) });
        }
    }
    if let Some(p) = &mut t.punch {
        num(ui, "Sa taille", &mut p.scale, 50.0..=400.0, 100.0, " %");
        p.scale = p.scale.clamp(0.2, 8.0);
        heavy(ui, "Sa graisse", &t.font, &mut p.weight);
    }
    voice
}

/// Le nombre d'un texte qui monte depuis zéro.
fn climbing(ui: &mut Ui, t: &mut TextProps, len: f64) {
    if !Tally::suits(&t.text) || t.ticker != 0.0 {
        return;
    }
    let mut on = t.tally.is_some();
    if switch(ui, "Compter jusqu'au nombre", &mut on) {
        t.tally = on.then(|| Tally { at: 0.1, dur: 1.4f32.min(len as f32 * 0.5) });
    }
    let Some(n) = &mut t.tally else { return };
    num(ui, "Commence à", &mut n.at, 0.0..=len as f32, 1.0, " s");
    n.at = n.at.within(0.0, len as f32);
    num(ui, "Durée", &mut n.dur, 0.1..=5.0, 1.0, " s");
    n.dur = n.dur.clamp(0.05, 60.0);
}

/// Le texte qui en devient un autre : 2026, puis 2027.
fn turning(ui: &mut Ui, t: &mut TextProps, now: f64, len: f64) {
    let mut on = t.next.is_some();
    if switch(ui, "Devient un autre texte", &mut on) {
        // Tout au début ou tout à la fin, on n'en verrait rien.
        let at = if now > 0.3 && now < len - 1.5 { now } else { (len / 2.0 - 0.6).max(0.0) };
        t.next = on.then(|| Next::after(&t.text, at as f32));
    }
    let Some(n) = &mut t.next else {
        ui.label(weak("Une année ou un nombre qui tourne, comme un compteur.").size(12.0));
        return;
    };
    ui.add(TextEdit::singleline(&mut n.text).desired_width(f32::INFINITY).layouter(&mut spell::lay(None, false)));
    spell::under(ui, &mut n.text);
    num(ui, "Commence à", &mut n.at, 0.0..=len as f32, 1.0, " s");
    n.at = n.at.within(0.0, len as f32);
    num(ui, "Durée", &mut n.dur, 0.1..=5.0, 1.0, " s");
    n.dur = n.dur.clamp(0.05, 60.0);
}

/// Police et graisse.
pub(super) fn face(ui: &mut Ui, font: &mut String, heavy: &mut u16) {
    ui.horizontal(|ui| {
        label(ui, "Police", LABEL);
        font_picker(ui, font);
    });
    self::heavy(ui, "Graisse", font, heavy);
}

/// Graisses que possède la police.
fn heavy(ui: &mut Ui, name: &str, font: &str, now: &mut u16) {
    let Some(f) = fonts().families.iter().find(|f| f.name == *font).filter(|f| f.weights.len() > 1) else { return };
    let mut w = f.weights.iter().copied().min_by_key(|x| x.abs_diff(*now)).unwrap_or(*now);
    let list: Vec<(u16, &str)> = f.weights.iter().map(|w| (*w, weight(*w))).collect();
    if choice(ui, name, &mut w, &list) {
        *now = w;
    }
}

/// Textes et allure d'une étiquette. Renvoie vrai quand son titre doit devenir immobile, ou cesser de l'être.
fn tag(ui: &mut Ui, k: &mut LabelProps, name: &mut String, focus: &mut bool, own: bool, sw: &[Color]) -> bool {
    let old = k.title.replace('\n', " ");
    let first = Element::Label.label();
    let e = TextEdit::multiline(&mut k.title).desired_rows(1).desired_width(f32::INFINITY).font(FontId::proportional(15.0));
    let out = e.hint_text("Titre").layouter(&mut spell::lay(Some(15.0), true)).show(ui);
    if (spell::under(ui, &mut k.title) || out.response.changed()) && (*name == old || name == first) {
        *name = k.title.replace('\n', " ");
    }
    if std::mem::take(focus) {
        select_all(ui, out, &k.title);
    }
    let e = TextEdit::singleline(&mut k.note).desired_width(f32::INFINITY).font(FontId::proportional(13.5));
    ui.add(e.hint_text("Seconde ligne").layouter(&mut spell::lay(Some(13.5), false)));
    spell::under(ui, &mut k.note);
    face(ui, &mut k.font, &mut k.weight);
    if num(ui, "Taille", &mut k.size, 10.0..=300.0, 1.0, "") {
        k.size = k.size.max(4.0);
    }
    switch(ui, "Majuscules", &mut k.caps);
    color_row(ui, "Titre", &mut k.ink, sw);
    color_row(ui, "Trait", &mut k.line, sw);
    if own {
        for (name, v) in [("Se dessine en", &mut k.draw_in), ("Se retire en", &mut k.draw_out)] {
            if num(ui, name, v, 0.0..=3.0, 1.0, " s") {
                *v = v.max(0.0);
            }
        }
    }
    let mut still = k.pin.is_some();
    switch(ui, "Titre immobile", &mut still)
}

/// Réglages d'un bandeau de nom : on écrit, il se met en place tout seul.
fn banner(ui: &mut Ui, b: &mut BannerProps, name: &mut String, focus: &mut bool, own: bool, logo: Option<Arc<Asset>>, sw: &[Color]) -> Option<Act> {
    let mut act = None;
    let live = b.style == BannerStyle::Live;
    let old = b.name.clone();
    let e = TextEdit::singleline(&mut b.name).desired_width(f32::INFINITY).font(FontId::proportional(15.0));
    let out = e.hint_text(if live { "Titre" } else { "Prénom Nom" }).layouter(&mut spell::lay(Some(15.0), false)).show(ui);
    if (spell::under(ui, &mut b.name) || out.response.changed()) && *name == old {
        *name = b.name.clone();
    }
    if std::mem::take(focus) {
        select_all(ui, out, &b.name);
    }
    let line = |ui: &mut Ui, s: &mut String, hint: &str| {
        let e = TextEdit::singleline(s).desired_width(f32::INFINITY).font(FontId::proportional(13.5));
        let out = e.hint_text(hint).layouter(&mut spell::lay(Some(13.5), false)).show(ui);
        spell::under(ui, s);
        // On passe d'une ligne à l'autre avec Tab, et on écrit aussitôt à la place de l'exemple.
        if out.response.gained_focus() && ui.input(|i| i.key_pressed(Key::Tab)) {
            select_all(ui, out, s);
        }
    };
    line(ui, &mut b.role, if live { "Phrase" } else { "Fonction" });
    if live {
        line(ui, &mut b.tag, "Mention, par exemple : En direct");
    }
    if b.style == BannerStyle::Offset {
        line(ui, &mut b.tag, "Organisation, par exemple : Zurcher");
    }
    let mut style = b.style;
    choice(ui, "Style", &mut style, &BannerStyle::ALL);
    if style != b.style {
        act = Some(Act::Restyle(style));
    }
    if b.style == BannerStyle::Emblem {
        ui.horizontal(|ui| {
            label(ui, "Logo", LABEL);
            let s = if logo.is_some() { "Changer le logo…" } else { "Choisir un logo…" };
            if ui.add(Button::new(s).min_size(vec2(ui.available_width(), 28.0))).on_hover_text("Tu peux aussi lâcher une image sur le bandeau.").clicked() {
                act = Some(Act::Logo);
            }
        });
    }
    face(ui, &mut b.font, &mut b.weight);
    if num(ui, "Taille", &mut b.size, 10.0..=300.0, 1.0, "") {
        b.size = b.size.max(4.0);
    }
    switch(ui, "Majuscules", &mut b.caps);
    let mut right = b.right;
    if switch(ui, "Aligné à droite", &mut right) {
        act = Some(Act::Flip);
    }
    color_row(ui, "Clair", &mut b.paper, sw);
    color_row(ui, "Foncé", &mut b.ink, sw);
    if own {
        for (name, v) in [("Entre en", &mut b.draw_in), ("Sort en", &mut b.draw_out)] {
            if num(ui, name, v, 0.0..=3.0, 1.0, " s") {
                *v = v.max(0.0);
            }
        }
    }
    act
}

/// Donne le clavier à un champ et choisit tout son texte.
fn select_all(ui: &Ui, out: text_edit::TextEditOutput, s: &str) {
    out.response.request_focus();
    let mut st = out.state;
    let all = text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(s.chars().count()));
    st.cursor.set_char_range(Some(all));
    st.store(ui.ctx(), out.response.id);
}

/// Ce qu'on peut demander au suivi d'un objet.
enum Chase {
    /// Choisir l'objet d'un clic dans l'image.
    Choose,
    /// Suivre ce qui est sous le point de l'étiquette.
    Here,
    Release,
    Forget,
    See(f64),
    Pin(bool),
}

/// Accrocher le calque à un objet d'une vidéo ou d'une photo.
fn chase(app: &App, ui: &mut Ui, l: &mut Layer, at: At, act: &mut Option<Act>) {
    let wide = |ui: &Ui, s: &str| Button::new(s.to_string()).min_size(vec2(ui.available_width(), 30.0));
    let note = |ui: &mut Ui, s: &str| ui.add(Label::new(weak(s).size(12.0)).wrap());
    let choosing = app.stage.aim == Some(l.id);
    let p = &app.doc.project;
    let Some(f) = l.follow.clone() else {
        let tag = matches!(l.kind, Kind::Label(_));
        if choosing {
            note(ui, "Clique sur l'objet, dans l'image. Échap pour annuler.");
        } else if tag {
            note(ui, "Pose le point sur l'objet, puis :");
        } else {
            note(ui, "Ce calque restera collé à l'objet que tu choisis dans une vidéo ou une photo.");
        }
        let (name, what) = if tag { ("Suivre", Chase::Here) } else { ("Choisir l'objet…", Chase::Choose) };
        if !choosing && ui.add(wide(ui, name)).clicked() {
            *act = Some(Act::Chase(what));
        }
        return;
    };
    let on = app.doc.scene().layer(f.on);
    let film = on.and_then(|o| app.doc.video_of(o));
    ui.horizontal(|ui| {
        label(ui, "Suit", LABEL);
        ui.add(Label::new(strong(on.map_or("", |o| o.name.as_str()), 12.5)).truncate());
    });
    if let Some(e) = film.and_then(|v| v.paths_error()) {
        ui.add(Label::new(RichText::new(e).color(REC)).wrap());
    }
    match film.and_then(|v| v.paths_progress(For::Preview)) {
        Some(part) => progress(ui, "Suivi de l'objet", part),
        None if film.is_some() => {
            let t = follow::trace(p, l);
            let step = app.frame_len();
            // Le prochain passage perdu, ou le premier. On va juste au bord, là où l'objet se voit encore.
            let next = t.gaps.iter().find(|g| g.0 > at.t + step).or(t.gaps.first());
            if let Some(g) = next {
                let n = t.gaps.len();
                let s = if n > 1 { format!("L'objet ne se voit plus à {n} moments : ce calque s'efface.") } else { "L'objet ne se voit plus à un moment : ce calque s'efface.".into() };
                note(ui, &s);
                let to = if g.0 > step { g.0 } else { (g.1 - step).max(0.0) };
                if ui.add(wide(ui, "Aller à l'endroit perdu")).clicked() {
                    *act = Some(Act::Chase(Chase::See(l.start + to + step * 0.5)));
                }
            }
            note(ui, "S'il glisse, remets le point sur l'objet, à n'importe quelle image.");
            if f.marks.len() > 1 && ui.add(wide(ui, &format!("Effacer mes corrections ({})", f.marks.len() - 1))).clicked() {
                *act = Some(Act::Chase(Chase::Forget));
            }
            let mut grow = f.grow;
            if switch(ui, "Grandit avec l'objet", &mut grow) {
                l.follow.as_mut().unwrap().grow = grow;
            }
        }
        None => {}
    }
    if choosing {
        note(ui, "Clique sur l'objet, dans l'image. Échap pour annuler.");
    } else {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 6.0) / 2.0;
            if ui.add_sized([w, 28.0], Button::new("Autre objet…")).clicked() {
                *act = Some(Act::Chase(Chase::Choose));
            }
            if ui.add_sized([w, 28.0], Button::new("Ne plus suivre")).clicked() {
                *act = Some(Act::Chase(Chase::Release));
            }
        });
    }
}

fn weight(w: u16) -> &'static str {
    match w {
        0..=250 => "Très fin",
        251..=349 => "Fin",
        350..=449 => "Normal",
        450..=549 => "Moyen",
        550..=649 => "Demi-gras",
        650..=749 => "Gras",
        750..=849 => "Très gras",
        _ => "Noir",
    }
}

pub(super) fn font_picker(ui: &mut Ui, font: &mut String) {
    let known = fonts().has(font);
    let shown = if known { font.clone() } else { format!("{} (absente)", *font) };
    let w = ui.available_width();
    ComboBox::from_id_salt("police")
        .width(w)
        .height(320.0)
        .selected_text(shown)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let id = ui.scope_id().with("cherche");
            let mut q = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            ui.add(TextEdit::singleline(&mut q).hint_text("Chercher une police").desired_width(f32::INFINITY));
            let low = q.to_lowercase();
            ui.data_mut(|d| d.insert_temp(id, q));
            let mut own = true;
            for f in fonts().families.iter().filter(|f| f.name.to_lowercase().contains(&low)) {
                if own && !f.embedded {
                    ui.label(weak("Polices de ton ordinateur").small());
                    own = false;
                }
                if ui.selectable_label(f.name == *font, &f.name).clicked() {
                    *font = f.name.clone();
                    ui.close();
                }
            }
        });
}

fn place(ui: &mut Ui, l: &mut Layer, at: At) {
    let tag = matches!(l.kind, Kind::Label(_));
    match l.follow.is_some() {
        // Son point est sur l'objet.
        true if tag => {}
        true => apair(ui, "Écart", &mut l.pos, at, ["X  ", "Y  "], false),
        false => apair(ui, "Position", &mut l.pos, at, ["X  ", "Y  "], false),
    }
    // Une seule valeur suffit presque toujours : la largeur mène, la hauteur suit.
    ui.horizontal(|ui| {
        key_of(ui, &mut l.scale, at);
        label(ui, "Échelle", LABEL - 23.0);
        let old = l.scale.at(at.t);
        let mut x = old.x;
        if slider(ui, "Échelle", &mut x, 1.0..=300.0, 100.0, " %") {
            let x = if x.abs() < 0.001 { 0.001 } else { x };
            let r = if old.x.abs() < 1e-4 { 1.0 } else { old.y / old.x };
            l.scale.set(at.t, v2(x, x * r), at.rec);
        }
    });
    anum(ui, "Rotation", &mut l.rot, at, -180.0..=180.0, 1.0, "°");
    anum(ui, "Opacité", &mut l.opacity, at, 0.0..=100.0, 100.0, " %");
    anum(ui, "Bascule 3D", &mut l.tilt_x, at, -80.0..=80.0, 1.0, "°");
    anum(ui, "Pivot 3D", &mut l.tilt_y, at, -80.0..=80.0, 1.0, "°");
    choice(ui, "Fusion", &mut l.blend, &Blend::ALL);
}

fn motions(ui: &mut Ui, l: &mut Layer, act: &mut Option<Act>) {
    let is_text = matches!(l.kind, Kind::Text(_));
    // Les mots d'une phrase dite arrivent à leur instant : ni attente, ni cascade.
    let said = l.speech().is_some();
    let len = l.len() as f32;
    let (start, end, rest) = (l.start, l.end, l.rest_time());
    for exit in [false, true] {
        let m = if exit { &mut l.exit } else { &mut l.enter };
        let name = if exit { "Sortie" } else { "Entrée" };
        ui.push_id(name, |ui| {
            let mut see = None;
            ui.horizontal(|ui| {
                label(ui, name, LABEL - 34.0);
                let now = m.map_or("Aucune", |m| m.preset.label());
                let w = ui.available_width() - if m.is_some() { 68.0 } else { 0.0 };
                ComboBox::from_id_salt("choix").width(w).height(380.0).selected_text(now).show_ui(ui, |ui| {
                    if ui.selectable_label(m.is_none(), "Aucune").clicked() {
                        *m = None;
                    }
                    for p in Preset::ALL {
                        if ui.selectable_label(m.is_some_and(|m| m.preset == p), p.label()).clicked() {
                            *act = Some(Act::Apply(if exit { Drag::Exit(p) } else { Drag::Enter(p) }));
                        }
                    }
                });
                if let Some(x) = m {
                    if icon_button(ui, Icon::Play, "Voir l'animation").clicked() {
                        see = Some(if exit { (end - x.dur as f64 - 0.3, end) } else { (start, rest + 0.35) });
                    }
                    if icon_button(ui, Icon::Close, &format!("Retirer : {name}")).clicked() {
                        *m = None;
                    }
                }
            });
            if let Some((a, b)) = see {
                *act = Some(Act::See(a, b));
            }
            let Some(m) = m else { return };
            num(ui, if said && !exit { "Par mot" } else { "Durée" }, &mut m.dur, 0.1..=3.0, 1.0, " s");
            m.dur = m.dur.within(0.05, len);
            if !exit && !said {
                num(ui, "Attente", &mut m.delay, 0.0..=4.0, 1.0, " s");
                m.delay = m.delay.within(0.0, (len - 0.05).max(0.0));
            }
            if is_text && (exit || !said) {
                choice(ui, "Par", &mut m.unit, &Unit::ALL);
                if m.unit != Unit::Whole {
                    num(ui, "Cascade", &mut m.stagger, 0.0..=100.0, 100.0, " %");
                    m.stagger = m.stagger.clamp(0.0, 1.0);
                }
            }
            if m.preset.has_direction() {
                segmented(ui, &mut m.dir, &Dir::ALL);
            }
            num(ui, "Ampleur", &mut m.amount, 10.0..=400.0, 100.0, " %");
            m.amount = m.amount.max(0.0);
            if !matches!(m.preset, Preset::Typewriter | Preset::Flash | Preset::Bounce | Preset::Wipe | Preset::Draw) {
                switch(ui, "Mouvement fluide", &mut m.glide);
            }
            ui.add_space(4.0);
        });
    }
    ui.push_id("boucle", |ui| {
        ui.horizontal(|ui| {
            label(ui, "Boucle", LABEL - 34.0);
            let now = l.repeat.map_or("Aucune", |m| m.preset.label());
            let w = ui.available_width() - if l.repeat.is_some() { 34.0 } else { 0.0 };
            ComboBox::from_id_salt("choix").width(w).selected_text(now).show_ui(ui, |ui| {
                if ui.selectable_label(l.repeat.is_none(), "Aucune").clicked() {
                    l.repeat = None;
                }
                for p in LoopPreset::ALL {
                    if ui.selectable_label(l.repeat.is_some_and(|m| m.preset == p), p.label()).clicked() {
                        *act = Some(Act::Apply(Drag::Loop(p)));
                    }
                }
            });
            if l.repeat.is_some() && icon_button(ui, Icon::Close, "Retirer : Boucle").clicked() {
                l.repeat = None;
            }
        });
        if let Some(m) = &mut l.repeat {
            num(ui, "Rythme", &mut m.speed, 0.02..=3.0, 1.0, " /s");
            m.speed = m.speed.max(0.0);
            num(ui, "Ampleur", &mut m.amount, 0.0..=400.0, 100.0, " %");
            if m.preset.by_letter() {
                let mut n = m.times as f32;
                num(ui, "Tours", &mut n, 0.0..=8.0, 1.0, "");
                m.times = n.round().max(0.0) as u32;
                ui.label(weak(if m.times == 0 { "0 : sans s'arrêter" } else { "Puis les lettres gardent leur couleur" }).size(12.0));
            }
        }
    });
    switch(ui, "Flou de vitesse", &mut l.motion_blur);
}

fn effects(ui: &mut Ui, l: &mut Layer, at: At, sw: &[Color], act: &mut Option<Act>) {
    if let Some(s) = &mut l.shadow {
        let off = effect_head(ui, "Ombre");
        color_row(ui, "Couleur", &mut s.color, sw);
        num(ui, "Flou", &mut s.blur, 0.0..=120.0, 1.0, "");
        s.blur = s.blur.max(0.0);
        num(ui, "Décalage X", &mut s.offset.x, -120.0..=120.0, 1.0, "");
        num(ui, "Décalage Y", &mut s.offset.y, -120.0..=120.0, 1.0, "");
        if off {
            l.shadow = None;
        }
    }
    if let Some(g) = &mut l.glow {
        let off = effect_head(ui, "Lueur");
        color_row(ui, "Couleur", &mut g.color, sw);
        num(ui, "Étendue", &mut g.radius, 2.0..=250.0, 1.0, "");
        g.radius = g.radius.max(0.0);
        num(ui, "Force", &mut g.strength, 0.0..=200.0, 100.0, " %");
        g.strength = g.strength.max(0.0);
        if off {
            l.glow = None;
        }
    }
    if let Some(s) = &mut l.shine {
        let off = effect_head(ui, "Reflet");
        color_row(ui, "Couleur", &mut s.color, sw);
        num(ui, "Départ", &mut s.delay, 0.0..=5.0, 1.0, " s");
        num(ui, "Passage", &mut s.sweep, 0.2..=3.0, 1.0, " s");
        s.sweep = s.sweep.max(0.05);
        num(ui, "Tous les", &mut s.every, 0.5..=10.0, 1.0, " s");
        s.every = s.every.max(0.1);
        if off {
            l.shine = None;
        }
    }
    if let Kind::Image(ImageProps { flash: slot @ Some(_), video, .. }) = &mut l.kind {
        let f = slot.as_mut().unwrap();
        let off = effect_head(ui, "Éclair du sujet");
        let who = if video.is_some() { "La personne" } else { "Le sujet" };
        segmented(ui, &mut f.on, &[(FlashOn::Subject, who), (FlashOn::Scenery, "Le décor"), (FlashOn::All, "Tout")]);
        num(ui, "Premier", &mut f.at, 0.0..=10.0, 1.0, " s");
        num(ui, "Durée", &mut f.dur, 0.1..=1.5, 1.0, " s");
        num(ui, "Tous les", &mut f.every, 0.0..=5.0, 1.0, " s");
        (f.at, f.dur, f.every) = (f.at.max(0.0), f.dur.max(0.02), f.every.max(0.0));
        switch(ui, "Par tranches", &mut f.slices);
        let s = match f.on {
            FlashOn::Subject => "« Tous les » à 0 : un seul éclair. Si rien ne s'allume, personne n'est reconnu : choisis « Le décor » ou « Tout ».",
            FlashOn::Scenery => "« Tous les » à 0 : un seul éclair. Tout ce qui se découpe sur le ciel s'allume, le ciel reste comme il est.",
            FlashOn::All => "« Tous les » à 0 : un seul éclair.",
        };
        ui.add(Label::new(weak(s).size(12.0)).wrap());
        if off {
            *slot = None;
        }
    }
    if let Some(t) = &mut l.tuck {
        let off = effect_head(ui, "Dans le décor");
        segmented(ui, t, &[(Tuck::Sky, "Derrière le décor"), (Tuck::Subject, "Derrière la personne")]);
        let s = match t {
            Tuck::Sky => "Les immeubles, les arbres et les collines passent devant. Il faut un ciel dans l'image.",
            Tuck::Subject => "La personne filmée passe devant, ou le sujet d'une photo.",
        };
        ui.add(Label::new(weak(s).size(12.0)).wrap());
        if off {
            l.tuck = None;
        }
    }
    if let Some(m) = &mut l.marker {
        let off = effect_head(ui, "Surligneur");
        color_row(ui, "Couleur", &mut m.color, sw);
        num(ui, "Départ", &mut m.delay, 0.0..=5.0, 1.0, " s");
        m.delay = m.delay.max(0.0);
        num(ui, "Durée", &mut m.dur, 0.1..=3.0, 1.0, " s");
        m.dur = m.dur.max(0.05);
        if off {
            l.marker = None;
        }
    }
    if let Kind::Text(TextProps { echo: Some(e), .. }) = &mut l.kind {
        let off = effect_head(ui, "Mots découpés");
        let mut n = e.count as f32;
        if num(ui, "Copies", &mut n, 1.0..=6.0, 1.0, "") {
            e.count = (n.round() as u32).within(*Echo::COUNTS.start(), *Echo::COUNTS.end());
        }
        num(ui, "Part visible", &mut e.cut, 20.0..=100.0, 100.0, " %");
        e.cut = e.cut.within(*Echo::CUTS.start(), *Echo::CUTS.end());
        if off && let Kind::Text(t) = &mut l.kind {
            t.echo = None;
        }
    }
    if let Some(s) = &mut l.stroke {
        let off = effect_head(ui, "Contour");
        color_row(ui, "Couleur", &mut s.color, sw);
        num(ui, "Épaisseur", &mut s.width, 0.5..=40.0, 1.0, "");
        s.width = s.width.max(0.1);
        if off {
            l.stroke = None;
        }
    }
    if let Some(s) = &mut l.cutout {
        let off = effect_head(ui, "Papier découpé");
        color_row(ui, "Couleur", &mut s.color, sw);
        num(ui, "Épaisseur", &mut s.width, 1.0..=60.0, 1.0, "");
        s.width = s.width.clamp(0.5, 200.0);
        if off {
            l.cutout = None;
        }
    }
    let lit = matches!(&l.kind, Kind::Image(i) if i.relief.is_some());
    if l.extrude.is_some() || lit {
        let off = effect_head(ui, "Relief 3D");
        if let Some(e) = &mut l.extrude {
            color_row(ui, if lit { "Tranche" } else { "Couleur" }, &mut e.color, sw);
            num(ui, "Profondeur", &mut e.depth, 5.0..=250.0, 1.0, "");
            e.depth = e.depth.clamp(1.0, 600.0);
        }
        if let Kind::Image(ImageProps { relief: Some(r), .. }) = &mut l.kind {
            anum(ui, "Lumière", &mut r.angle, at, -180.0..=180.0, 1.0, "°");
            color_row(ui, "Sa couleur", &mut r.light, sw);
            for (name, v, most) in [("Bords", &mut r.height, 2.0), ("Brillance", &mut r.gloss, 2.0), ("Pénombre", &mut r.dim, 1.0)] {
                num(ui, name, v, 0.0..=most * 100.0, 100.0, " %");
                *v = v.within(0.0, most);
            }
        }
        if off {
            l.extrude = None;
            if let Kind::Image(i) = &mut l.kind {
                i.relief = None;
            }
        }
    }
    if l.blur.animated() || l.blur.v > 0.0 {
        let off = effect_head(ui, "Flou");
        anum(ui, "Force", &mut l.blur, at, 0.0..=100.0, 1.0, "");
        if off {
            l.blur = 0.0.into();
        }
    }
    let kind = l.kind.clone();
    let has = |e: Effect| match e {
        Effect::Shadow => l.shadow.is_some(),
        Effect::Glow => l.glow.is_some(),
        Effect::Shine => l.shine.is_some(),
        Effect::Outline => l.stroke.is_some(),
        Effect::Cutout => l.cutout.is_some(),
        Effect::Relief => l.extrude.is_some() || matches!(&l.kind, Kind::Image(i) if i.relief.is_some()),
        Effect::Blur => l.blur.animated() || l.blur.v > 0.0,
        Effect::MotionBlur => l.motion_blur,
        Effect::Gradient => matches!(l.fill.mode, FillMode::Linear | FillMode::Radial),
        Effect::Print | Effect::Mono => false,
        Effect::Marker => l.marker.is_some(),
        // Les autres cadres ont leur place dans la section « Cadre ».
        Effect::Polaroid | Effect::Torn | Effect::Brush => matches!(&l.kind, Kind::Image(i) if i.mount.is_some()),
        Effect::Echo => l.text().is_some_and(|t| t.echo.is_some() || t.ticker != 0.0),
        Effect::Cut => matches!(&l.kind, Kind::Image(i) if !i.cut.is_none()),
        Effect::Steady => matches!(&l.kind, Kind::Image(i) if i.steady.is_some()),
        Effect::Neat => matches!(&l.kind, Kind::Image(i) if i.neat.is_some()),
        Effect::Fine => matches!(&l.kind, Kind::Image(i) if i.look.fine > 0.0),
        Effect::Center => matches!(&l.kind, Kind::Image(i) if i.center.is_some()),
        Effect::Wipe => matches!(&l.kind, Kind::Image(i) if i.wipe.is_some()),
        Effect::Flash => matches!(&l.kind, Kind::Image(i) if i.flash.is_some()),
        Effect::Behind if l.tuck.is_some() => true,
        Effect::Depth | Effect::Behind => matches!(&l.kind, Kind::Image(i) if i.back_of.is_some()),
        // La vitesse a sa place dans la section « Vidéo ».
        Effect::Slow | Effect::Fast | Effect::Ramp(_) => true,
    };
    let b = Button::new("Ajouter un effet").min_size(vec2(ui.available_width(), 28.0));
    let r = ui.add(b);
    Popup::menu(&r).show(|ui| {
        for (e, name) in Effect::ALL {
            if e.suits(&kind) && !has(e) && ui.button(name).clicked() {
                *act = Some(Act::Apply(Drag::Effect(e)));
                ui.close();
            }
        }
    });
}

/// Accélération de l'image clé sur laquelle se trouve la tête de lecture.
fn key_section(ui: &mut Ui, l: &mut Layer, at: At, frame: f64) {
    let near = |p: Prop| l.key_times(p).into_iter().find(|t| (t - at.t).abs() < frame * 0.6).map(|t| (p, t));
    let here: Vec<(Prop, f64)> = Prop::ALL.into_iter().filter_map(near).collect();
    if here.is_empty() {
        return;
    }
    let names: Vec<&str> = here.iter().map(|(p, _)| p.label()).collect();
    section(ui, "Image clé", |ui| {
        ui.label(weak(names.join(", ")).size(12.0));
        if let Some(e) = ease_grid(ui, l.key_ease(here[0].0, here[0].1)) {
            here.iter().for_each(|(p, t)| l.set_key_ease(*p, *t, e));
        }
        if ui.button("Retirer cette image clé").clicked() {
            for (p, t) in &here {
                l.remove_key(*p, *t);
            }
        }
    });
}

/// Les allures possibles entre deux images clés. Rend celle qu'on choisit.
pub(super) fn ease_grid(ui: &mut Ui, now: Option<Ease>) -> Option<Ease> {
    let cols = 6.0;
    let w = ((ui.available_width() - 6.0 * (cols - 1.0)) / cols).floor();
    let mut new = None;
    for row in Ease::ALL.chunks(cols as usize) {
        ui.horizontal(|ui| {
            for e in row {
                if ease_tile(ui, *e, now == Some(*e), w) {
                    new = Some(*e);
                }
            }
        });
    }
    new
}

fn ease_tile(ui: &mut Ui, e: Ease, on: bool, w: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
    let bg = if on || resp.hovered() { HOVER } else { ui.visuals().extreme_bg_color };
    ui.painter().rect_filled(r, 6, bg);
    let q = r.shrink2(vec2(9.0, 11.0));
    let pts = (0..=24)
        .map(|i| {
            let p = i as f32 / 24.0;
            pos2(q.left() + q.width() * p, q.bottom() - q.height() * e.apply(p))
        })
        .collect();
    let c = if on { LIME } else { Color32::from_gray(190) };
    ui.painter_at(r).add(Shape::line(pts, Stroke::new(1.8, c)));
    if on {
        ui.painter().rect_stroke(r, 6, Stroke::new(1.5, LIME), StrokeKind::Inside);
    }
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, e.label()));
    resp.on_hover_text(e.label()).clicked()
}

// ---------------------------------------------------------------- le film

/// Au-delà, on ne montre que ce qui est près de la tête de lecture.
const MANY: usize = 14;
const NEAR: f64 = 6.0;

/// Rien n'est choisi : ce qui se règle pour toute la vidéo, et de quoi personnaliser vite un modèle.
fn film(app: &mut App, ui: &mut Ui) {
    let sw = app.doc.project.palette();
    ui.label(strong("Toute la vidéo", 15.0));
    let now = app.time;
    let near = |l: &Layer| l.start < now + NEAR && l.end > now - NEAR;

    let suites = screens::near(app);
    suites.iter().for_each(|i| screens::panel(app, ui, *i));
    let held: Vec<u64> = {
        let s = &app.doc.project.series;
        app.doc.scene().layers.iter().map(|l| l.id).filter(|id| suites.iter().any(|i| s.get(*i).is_some_and(|s| s.holds(*id)))).collect()
    };
    let free: Vec<u64> = app.doc.scene().layers.iter().map(|l| l.id).filter(|id| !held.contains(id)).collect();
    texts(app, ui, (!held.is_empty()).then_some(&free[..]));
    listing::show(app, ui, None);
    if app.doc.scene().phrase().is_some() {
        section(ui, "Ma voix", |ui| {
            ui.label(weak("Importe ton enregistrement et écris ta phrase : chaque mot apparaît quand tu le dis.").size(12.0));
            if wide_button(ui, "Caler les mots sur ma voix…") {
                app.open_voice(None);
            }
        });
    }
    let mut photos: Vec<(u64, u64, bool)> = app
        .doc
        .scene()
        .layers
        .iter()
        // Un décor rebouché suit la photo de son sujet : c'est elle qu'on remplace.
        .filter_map(|l| if let Kind::Image(p) = &l.kind && p.back_of.is_none() { Some((l.id, p.asset, p.video.is_some())) } else { None })
        .collect();
    if photos.len() > MANY {
        photos.retain(|p| app.doc.scene().layer(p.0).is_some_and(near));
    }
    let here = app.doc.filming().map(|l| l.id);
    if !app.doc.travels() && !app.doc.scene().layers.is_empty() {
        section(ui, "Caméra", |ui| {
            if here.is_none() {
                ui.label(weak("Choisis un mouvement : une caméra se pose à la tête de lecture, au-dessus des calques qu'elle filme.").size(12.0));
            }
            camera::moves(app, ui);
            if here.is_some() && wide_button(ui, "Régler la caméra") {
                app.doc.choose(here);
            }
        });
    }
    journey(app, ui);
    if !photos.is_empty() {
        section(ui, "Photos et vidéos", |ui| {
            ui.label(weak("Clique sur une image pour la remplacer par ta photo ou ta vidéo.").size(12.0));
            ui.horizontal_wrapped(|ui| {
                for (id, asset, video) in photos {
                    photo_tile(app, ui, id, asset, video);
                }
            });
        });
    }
    model_colour(app, ui);
    if !sw.is_empty() {
        section(ui, "Couleurs du projet", |ui| {
            ui.label(weak("Changer une couleur ici la change partout.").size(12.0));
            let mut swap = None;
            ui.horizontal_wrapped(|ui| {
                // Les teintes translucides (ombres, voiles) suivent leur couleur pleine.
                for (c, mut x) in app.doc.colours() {
                    if color_button(ui, &mut x, &[], vec2(32.0, 32.0)) {
                        swap = Some((c, x));
                    }
                }
            });
            if let Some((a, b)) = swap {
                app.doc.recolour(a, b);
            }
        });
    }
    section(ui, "Projet", |ui| {
        num(ui, "Grain papier", &mut app.doc.project.grain, 0.0..=100.0, 100.0, " %");
        app.doc.project.grain = app.doc.project.grain.clamp(0.0, 1.0);
        let (w, h) = (app.doc.project.width, app.doc.project.height);
        ui.label(weak(format!("{w} × {h}, {:.1} s", app.doc.project.duration()).replace('.', ",")));
    });
}

/// Les textes à écrire. `of` : seulement ceux de ces calques, sinon ceux de toute la vidéo.
fn texts(app: &mut App, ui: &mut Ui, of: Option<&[u64]>) {
    let now = app.time;
    let near = |l: &Layer| l.start < now + NEAR && l.end > now - NEAR;
    let ours = |l: &Layer| of.is_none_or(|ids| ids.contains(&l.id));
    // Tous les textes au même endroit : le moyen le plus rapide de personnaliser un modèle.
    // La phrase d'une affiche passe avant ses petites mentions.
    let mut texts: Vec<&Layer> = app.doc.scene().layers.iter().filter(|l| l.text().is_some() && !l.locked && ours(l)).collect();
    let few = texts.len() > MANY;
    if few {
        texts.retain(|l| near(l));
    }
    texts.sort_by(|a, b| (a.speech().is_none(), a.start).partial_cmp(&(b.speech().is_none(), b.start)).unwrap());
    // Un mot répété s'écrit une seule fois et change partout. La phrase, elle, reste toujours à part.
    let mut groups: Vec<(Vec<u64>, &str)> = Vec::new();
    for l in texts {
        let t = l.text().unwrap();
        let alone = l.speech().is_some() || t.next.is_some() || t.text.trim().is_empty();
        match groups.iter_mut().find(|g| !alone && g.1 == t.text) {
            Some(g) => g.0.push(l.id),
            None => groups.push((vec![l.id], if alone { "" } else { &t.text })),
        }
    }
    let texts: Vec<Vec<u64>> = groups.into_iter().map(|g| g.0).collect();
    let people: Vec<u64> = app.doc.scene().layers.iter().filter(|l| matches!(l.kind, Kind::Banner(_)) && !l.locked && ours(l) && (!few || near(l))).map(|l| l.id).collect();
    if !texts.is_empty() || !people.is_empty() {
        let title = if few { "Textes près de la tête de lecture" } else if of.is_some() { "Textes du modèle" } else { "Textes" };
        section(ui, title, |ui| {
            for ids in texts {
                let id = ids[0];
                let l = app.doc.scene_mut().layer_mut(id).unwrap();
                let Kind::Text(t) = &mut l.kind else { continue };
                let old = t.text.replace('\n', " ");
                let rows = t.text.lines().count().max(1);
                let e = TextEdit::multiline(&mut t.text).id_salt(id).desired_rows(rows).desired_width(f32::INFINITY);
                let typed = ui.add(e.layouter(&mut spell::lay(None, true))).changed();
                let new = (spell::under(ui, &mut t.text) || typed).then(|| t.text.clone());
                if new.is_some() && l.name == old {
                    l.name = t.text.replace('\n', " ");
                }
                if let Some(n) = &mut t.next {
                    ui.horizontal(|ui| {
                        label(ui, "devient", LABEL - 30.0);
                        ui.add(TextEdit::singleline(&mut n.text).id_salt((id, "ensuite")).desired_width(f32::INFINITY));
                    });
                }
                for (twin, new) in ids[1..].iter().zip(std::iter::repeat(new)) {
                    if let (Some(Kind::Text(t)), Some(new)) = (app.doc.scene_mut().layer_mut(*twin).map(|l| &mut l.kind), new) {
                        t.text = new;
                    }
                }
            }
            for id in people {
                let l = app.doc.scene_mut().layer_mut(id).unwrap();
                let Kind::Banner(b) = &mut l.kind else { continue };
                let old = b.name.clone();
                let typed = ui.add(TextEdit::singleline(&mut b.name).id_salt(id).desired_width(f32::INFINITY).layouter(&mut spell::lay(None, false))).changed();
                if (spell::under(ui, &mut b.name) || typed) && l.name == old {
                    l.name = b.name.clone();
                }
                ui.add(TextEdit::singleline(&mut b.role).id_salt((id, "fonction")).desired_width(f32::INFINITY).layouter(&mut spell::lay(None, false)));
                spell::under(ui, &mut b.role);
            }
        });
    }
}

/// La couleur du modèle entier, en un clic.
fn model_colour(app: &mut App, ui: &mut Ui) {
    let p = &app.doc.project;
    let Some(now) = p.accent() else { return };
    let first = p.tint.as_ref().map_or(now, |t| t.from);
    section(ui, "Couleur du modèle", |ui| {
        ui.label(weak("Un clic change toute la vidéo, photos teintées comprises.").size(12.0));
        let mut to = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            let known = TINTS.iter().any(|t| Color::hex(t.0) == first);
            let own = (!known).then_some((first, "Couleur d'origine"));
            for (c, name) in own.into_iter().chain(TINTS.iter().map(|t| (Color::hex(t.0), t.1))) {
                if color_dot(ui, c, name, c == now) {
                    to = Some(c);
                }
            }
            let mut other = now;
            if color_button(ui, &mut other, &[], vec2(28.0, 28.0)) {
                to = Some(other);
            }
        });
        if let Some(c) = to {
            app.doc.tint(c);
        }
    });
}

/// La caméra qui avance dans un nuage de photos, et son avancée lente.
fn journey(app: &mut App, ui: &mut Ui) {
    let on = app.doc.travels();
    if app.doc.layer().is_some_and(|l| matches!(l.kind, Kind::Camera(_))) && !on && app.doc.camera().is_none() {
        section(ui, "Mouvement", |ui| {
            camera::moves(app, ui);
            if let Some(Kind::Camera(r)) = app.doc.layer_mut().map(|l| &mut l.kind) {
                num(ui, "Zoom lent", &mut r.drift, -20.0..=20.0, 100.0, " %");
            }
        });
    }
    // Une ou deux photos ne font pas un nuage : on ne le propose pas.
    if !on && app.doc.loose().len() < 3 {
        return;
    }
    section(ui, "Traversée", |ui| {
        if !on {
            ui.label(weak("La caméra peut avancer à travers les photos qu'on voit maintenant.").size(12.0));
            if wide_button(ui, "Traverser ces photos") {
                app.doc.spread();
                app.seek(app.doc.reel().0);
            }
            return;
        }
        let n = app.doc.cards().len();
        ui.label(weak("Dépose toutes tes photos et tes vidéos sur l'image : elles se placent seules.").size(12.0));
        if wide_button(ui, "Ajouter des photos et des vidéos…") {
            app.ask_cards();
        }
        let mut stop = false;
        if let Some(travel) = app.doc.travel_mut() {
            num(ui, "Avancée", travel, 5.0..=100.0, 100.0 / cloud::TRAVELS.end(), " %");
            *travel = travel.within(0.5, *cloud::TRAVELS.end());
        }
        if n > 1 && wide_button(ui, "Replacer les cartes") {
            app.doc.spread();
        }
        stop |= wide_button(ui, "Arrêter la caméra");
        if stop && let Some(id) = app.doc.filming().map(|l| l.id) {
            app.doc.choose_only(id);
            app.doc.delete(app.time);
        }
    });
}

/// Où se trouve un calque sur le chemin de la caméra.
fn depth(ui: &mut Ui, l: &mut Layer, f: &cloud::Filming, now: f64) {
    let mut on = l.depth.is_some();
    if switch(ui, "Dans la traversée", &mut on) {
        l.depth = on.then(|| f.advance(now));
    }
    if let Some(d) = &mut l.depth {
        let mut t = f.reached(*d);
        if slide64(ui, "Atteint à", &mut t, f.start, f.reached(1.0)) {
            *d = f.advance(t);
        }
        ui.label(weak("La caméra l'atteint à cet instant : il a alors sa vraie taille.").size(12.0));
    }
}

fn photo_tile(app: &mut App, ui: &mut Ui, id: u64, asset: u64, video: bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(62.0, 62.0), Sense::click());
    ui.painter().rect_filled(r, 7, if resp.hovered() { HOVER } else { CARD });
    let p = &app.doc.project;
    let (w, h, t) = if video {
        let Some(v) = p.videos.get(&asset).cloned() else { return };
        let (w, h) = (v.width as f32, v.height as f32);
        (w, h, film::frame(app, &v, 0.0, 52.0 * (h / w).min(1.0)))
    } else {
        let Some(a) = p.assets.get(&asset) else { return };
        // La vignette est sombre : un logo noir s'y verrait mal.
        let a = a.bright().unwrap_or(a).clone();
        let (w, h) = (a.image.width() as f32, a.image.height() as f32);
        (w, h, photo(app, &a, 104.0 * (w / h).min(1.0)))
    };
    let k = 52.0 / w.max(h);
    if let Some(t) = t {
        let q = Rect::from_center_size(r.center(), vec2(w * k, h * k));
        ui.painter().image(t.id(), q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    if video {
        film::badge(ui.painter(), r);
    }
    if resp.hovered() {
        ui.painter().rect_stroke(r, 7, Stroke::new(1.5, LIME), StrokeKind::Inside);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, if video { "Remplacer la vidéo" } else { "Remplacer la photo" }));
    if resp.on_hover_text(if video { "Remplacer cette vidéo" } else { "Remplacer cette photo" }).clicked() {
        app.ask_media(Some(id), Pick::Both);
    }
}

/// Vignette d'une photo. Elle passe par le moteur de rendu, comme tout le reste.
fn photo(app: &mut App, a: &std::sync::Arc<motion_core::Asset>, width: f32) -> Option<TextureHandle> {
    let (w, h) = (a.image.width() as f32, a.image.height() as f32);
    let key = format!("photo:{:p}", std::sync::Arc::as_ptr(a));
    app.thumbs.get(&app.engine, &key, || {
        let mut p = motion_core::Project::empty("photo", w as u32, h as u32);
        let mut s = motion_core::Scene::new(1, "photo", 1.0, Fill::none());
        let kind = Kind::Image(motion_core::ImageProps::new(1, v2(w, h)));
        let mut l = Layer::new(2, "photo", kind, 0.0, 1.0);
        l.pos = v2(w / 2.0, h / 2.0).into();
        s.layers.push(l);
        p.scenes.push(s);
        p.assets.insert(1, a.clone());
        (std::sync::Arc::new(p), 0.0, width as u32)
    })
}
