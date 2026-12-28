//! La ligne « Fond », sous les pistes : les scènes bout à bout, avec leur durée et leurs transitions.

use motion_core::Within;
use super::timeline::{Axis, nearest};
use super::{dropped, hovering, passage, stage};
use crate::app::{App, NO_CUT, Then, joint_name};
use crate::doc::{Drag, Element};
use crate::join::Joint;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Hook, MIN_SCENE, Project, TransitionKind};

pub(super) const HEIGHT: f32 = 38.0;

/// Rang d'une scène qu'on ajouterait à cet instant : au passage le plus proche.
pub fn slot(p: &Project, t: f64) -> usize {
    let far = |i: &usize| (p.scene_start(*i) - t).abs();
    (0..=p.scenes.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
}

pub(super) fn show(app: &mut App, ui: &mut Ui, area: Rect, track: Rect, ax: Axis) {
    ui.painter().rect_filled(area, 0, Color32::from_rgb(0x16, 0x16, 0x19));
    ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, LINE));
    let y = area.center().y;
    icon(ui.painter(), Rect::from_center_size(pos2(area.left() + 22.0, y), Vec2::splat(15.0)), Icon::Image, WEAK);
    ui.painter().text(pos2(area.left() + 38.0, y), Align2::LEFT_CENTER, "Fond", FontId::proportional(12.5), TEXT);
    let more = Rect::from_center_size(pos2(track.left() - 18.0, y), Vec2::splat(22.0));
    let name = Rect::from_min_max(area.min, pos2(more.left(), area.bottom()));
    let tip = "Les scènes de ta vidéo, l'une après l'autre : leur fond, leur durée et leurs transitions";
    ui.interact(name, Id::unique("nom du fond"), Sense::hover()).on_hover_text(tip);
    let resp = ui.interact(more, Id::unique("ajouter une scène"), Sense::click());
    icon(ui.painter(), more.shrink(3.0), Icon::Plus, if resp.hovered() { Color32::WHITE } else { WEAK });
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Ajouter une scène"));
    let add = resp.on_hover_text("Ajouter une scène vide à la fin").clicked();

    let zone = Rect::from_min_max(pos2(track.left() - 3.0, area.top()), pos2(track.right() + 8.0, area.bottom()));
    let mut ui2 = ui.new_child(UiBuilder::new().max_rect(zone));
    ui2.set_clip_rect(zone.intersect(ui.clip_rect()));
    let mut act: Option<Box<dyn FnOnce(&mut App)>> = None;
    for i in 0..app.doc.project.scenes.len() {
        act = segment(app, &mut ui2, i, zone, ax).or(act);
    }
    act.into_iter().for_each(|f| f(app));
    drops(app, &ui2, zone, ax);
    if add {
        let at = app.doc.project.scenes.len();
        app.doc.add_scene(at);
        app.go_scene(at);
    }
}

/// Une scène : clic pour la voir, on la glisse pour changer l'ordre, on tire son bout pour changer sa durée.
fn segment(app: &mut App, ui: &mut Ui, i: usize, zone: Rect, ax: Axis) -> Option<Box<dyn FnOnce(&mut App)>> {
    let mut act: Option<Box<dyn FnOnce(&mut App)>> = None;
    let from = app.doc.project.scene_start(i);
    let n = app.doc.project.scenes.len();
    let s = &app.doc.project.scenes[i];
    let (id, dur, name, change) = (s.id, s.duration, s.name.clone(), s.transition.clone());
    let end = from + dur;
    let bar = Rect::from_min_max(pos2(ax.x(from) + 0.5, zone.top() + 4.0), pos2(ax.x(end) - 0.5, zone.bottom() - 4.0));
    let k_edge = ui.scope_id().with(("bout de scène", id));
    if !bar.intersects(zone) && !ui.ctx().is_being_dragged(k_edge) {
        return None;
    }
    let seen = bar.intersect(zone);
    let p = ui.painter().clone();
    let on = app.shown() == i;
    let resp = ui.interact(seen, ui.scope_id().with(("scène", id)), Sense::click_and_drag());
    let fill = if on { Color32::from_rgb(0x37, 0x38, 0x42) } else if resp.hovered() { HOVER } else { CARD };
    p.rect_filled(bar, 5, fill);

    // La vignette et la durée restent visibles quand le début de la scène est hors de l'écran.
    let (w, h) = (app.doc.project.width as f32, app.doc.project.height as f32);
    let ih = bar.height() - 6.0;
    let img = Rect::from_min_size(pos2(seen.left() + 3.0, bar.top() + 3.0), vec2((ih * w / h).min(60.0), ih));
    let linked = i + 1 < n;
    let room = seen.right() - if linked { 27.0 } else { 6.0 };
    let q = p.with_clip_rect(Rect::from_min_max(seen.min, pos2(room.max(seen.left()), seen.bottom())).intersect(p.clip_rect()));
    if seen.width() > img.width() + 6.0 {
        checker(&q, img, 5.0);
        if let Some(t) = app.scene_thumb(i) {
            q.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let label = format!("{}   {dur:.1} s", i + 1).replace('.', ",");
        let c = if on { Color32::WHITE } else { WEAK };
        q.text(pos2(img.right() + 7.0, bar.center().y), Align2::LEFT_CENTER, label, FontId::proportional(11.5), c);
    }
    if linked && change.kind != TransitionKind::Cut {
        // Le temps que dure la transition.
        let x = Rangef::new(ax.x(end - change.dur as f64).max(bar.left()), bar.right());
        p.rect_filled(Rect::from_x_y_ranges(x, Rangef::new(bar.bottom() - 3.0, bar.bottom())), 1, LIME);
    }
    if on {
        p.rect_stroke(bar, 5, Stroke::new(1.0, WEAK), StrokeKind::Inside);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Scène {} : {name}", i + 1)));
    resp.dnd_set_drag_payload(Drag::Scene(id));
    if resp.clicked() {
        act = Some(Box::new(move |a| {
            a.play = None;
            a.doc.sel = None;
            if a.shown() != i {
                a.go_scene(i);
            }
        }));
    }
    let resp = if DragAndDrop::has_any_payload(ui.ctx()) { resp } else { resp.on_hover_text(name) };
    resp.context_menu(|ui| {
        ui.set_min_width(190.0);
        let mut item = |name: &str, ok: bool, f: Box<dyn FnOnce(&mut App)>| {
            if ui.add_enabled(ok, Button::new(name)).clicked() {
                act = Some(f);
                ui.close();
            }
        };
        item("Dupliquer la scène", true, Box::new(move |a| {
            a.doc.duplicate_scene(i);
            a.go_scene(i + 1);
        }));
        item("Ajouter une scène vide après", true, Box::new(move |a| {
            a.doc.add_scene(i + 1);
            a.go_scene(i + 1);
        }));
        item("Supprimer la scène", n > 1, Box::new(move |a| {
            a.doc.delete_scene(i);
            a.go_scene(i.min(a.doc.project.scenes.len() - 1));
        }));
    });

    // Le bout de la scène règle sa durée ; la suite se décale.
    let grip = Rect::from_center_size(pos2(ax.x(end), zone.center().y), vec2(9.0, zone.height()));
    let h = ui.interact(grip.intersect(zone.expand(6.0)), k_edge, Sense::click_and_drag());
    if h.hovered() || h.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        let line = Rect::from_center_size(pos2(ax.x(end), bar.center().y), vec2(3.0, bar.height()));
        p.rect_filled(line, 1, Color32::WHITE);
    }
    let mouse = ui.ctx().pointer_latest_pos().unwrap_or(grip.center());
    if h.drag_started() {
        app.doc.commit();
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
        ui.data_mut(|d| d.insert_temp(k_edge, ax.t(press.x) - end));
    }
    if h.dragged() && h.total_drag_delta().is_some_and(|d| d.x != 0.0) {
        app.timeline.pulled = true;
        let t = ax.t(mouse.x) - ui.data(|d| d.get_temp::<f64>(k_edge)).unwrap_or_default();
        let mark = || nearest([app.time].into_iter(), t, (6.0 / ax.px) as f64);
        let near = app.timeline.beats.near(t, ax.px).or_else(mark).filter(|_| !ui.input(|i| i.modifiers.shift));
        let d = (near.unwrap_or((t * 20.0).round() / 20.0) - from).max(MIN_SCENE);
        app.doc.rewind();
        app.doc.project.scenes[i].set_duration(d);
        let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("durée de scène")));
        stage::tag(&p, pos2(mouse.x.within(zone.left() + 30.0, zone.right() - 30.0), zone.top() - 12.0), &format!("{d:.2} s").replace('.', ","));
    }
    if linked && seen.width() > 34.0 && bar.right() <= zone.right() {
        transition(app, ui, i, pos2(bar.right() - 15.0, bar.center().y - 1.0));
    }
    act
}

/// Pastille au bout d'une scène : choix de la transition vers la suivante.
fn transition(app: &mut App, ui: &mut Ui, i: usize, c: Pos2) {
    let s = &app.doc.project.scenes[i];
    let (id, t) = (s.id, s.transition.clone());
    let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(19.0)), ui.scope_id().with(("transition", id)), Sense::click());
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    let plain = t.kind == TransitionKind::Cut;
    ui.painter().circle_filled(c, 9.0, if resp.hovered() || open { Color32::from_gray(90) } else { PANEL });
    let (ic, col) = if plain { (Icon::Plus, WEAK) } else { (Icon::Swap, LIME) };
    icon(ui.painter(), Rect::from_center_size(c, Vec2::splat(12.0)), ic, col);
    let heard = |s: &&motion_core::Sound| s.cue.is_some_and(|c| c.on == Some(Hook::Scene(id)));
    let with = app.doc.project.sounds.iter().find(heard).map(|s| s.name.clone());
    let name = t.kind.label();
    let name = with.map_or(name.to_string(), |s| format!("{name}, avec « {s} »"));
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Transition : {name}")));
    let resp = resp.on_hover_text(format!("Transition : {name}"));
    Popup::menu(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(310.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(strong("Transition", 14.0));
        let most = ui.ctx().content_rect().height() - 90.0;
        let changed = ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, |ui| transition_controls(app, ui, i)).inner;
        if changed {
            app.show_join(Hook::Scene(id));
        }
    });
}

/// Réglages de la transition qui suit la scène `i`. Renvoie vrai après un changement net.
pub fn transition_controls(app: &mut App, ui: &mut Ui, i: usize) -> bool {
    let s = &app.doc.project.scenes[i];
    let (mut t, on) = (s.transition.clone(), Hook::Scene(s.id));
    let changed = passage::controls(app, ui, &mut t, on);
    app.doc.project.scenes[i].transition = t;
    changed
}

/// Ce qui se lâche sur la ligne : un modèle ou une scène entre deux autres, une transition ou un bruitage à un passage.
fn drops(app: &mut App, ui: &Ui, zone: Rect, ax: Axis) {
    let Some((item, at)) = hovering(ui, zone) else { return };
    let t = ax.t(at.x).max(0.0);
    let p = ui.painter();
    let say = |x: f32, s: &str| {
        let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("où sur le fond")));
        stage::tag(&p, pos2(x.within(zone.left() + 110.0, (zone.right() - 110.0).max(zone.left() + 110.0)), zone.top() - 12.0), s);
    };
    let line = |t: f64| {
        let r = Rect::from_center_size(pos2(ax.x(t), zone.center().y), vec2(4.0, zone.height() - 4.0));
        p.rect_filled(r, 2, LIME);
    };
    let n = app.doc.project.scenes.len();
    let (starts, ids): (Vec<f64>, Vec<u64>) = (0..n).map(|i| (app.doc.project.scene_start(i), app.doc.project.scenes[i].id)).unzip();
    // Le passage d'une scène à l'autre le plus proche.
    let near = (0..n.saturating_sub(1)).min_by(|a, b| (starts[a + 1] - t).abs().total_cmp(&(starts[b + 1] - t).abs()));
    let ok = |_: &Drag| true;
    match item {
        Drag::Scene(_) | Drag::Template(_) => {
            let k = slot(&app.doc.project, t);
            line(app.doc.project.scene_start(k));
            match dropped(ui, zone, ok) {
                Some((Drag::Scene(id), _)) => {
                    app.doc.move_scene(id, k);
                    app.go_scene(app.doc.scene);
                }
                Some((Drag::Template(i), _)) => {
                    app.doc.add_template(i, k);
                    app.go_scene(k);
                }
                _ => {}
            }
        }
        _ if item.is_sound() || matches!(item, Drag::Pass(_)) => {
            if let Some(i) = near {
                line(starts[i + 1]);
                let what = if item.is_sound() { app.hook_name(Hook::Scene(ids[i])) } else { joint_name(Joint::Scenes(i)) };
                say(ax.x(starts[i + 1]), &stage::capital(&what));
            }
            if dropped(ui, zone, ok).is_some() {
                match (item, near) {
                    (Drag::Pass(k), Some(i)) => app.join(k, Joint::Scenes(i)),
                    (Drag::Pass(_), None) => app.fail(NO_CUT),
                    (_, Some(i)) => app.sound_item(item, Then::Put(Some(Hook::Scene(ids[i])), 0.0)),
                    (_, None) => app.sound_item(item, Then::Put(None, t)),
                }
            }
        }
        Drag::Element(e) => {
            line(t);
            if dropped(ui, zone, ok).is_some() {
                app.insert_at(e, t, (!matches!(e, Element::Decor(_))).then_some(0));
            }
        }
        Drag::Camera(_) => {
            line(t);
            if dropped(ui, zone, ok).is_some() {
                app.seek(t);
                app.use_item(item);
            }
        }
        _ => {
            if dropped(ui, zone, ok).is_some() {
                app.fail("Dépose l'effet sur un bloc : un texte, une photo, une vidéo…");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::{Aspect, Color, Fill, Scene};

    #[test]
    fn a_new_scene_goes_to_the_nearest_boundary() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 4.0;
        p.scenes.push(Scene::new(90, "Suite", 6.0, Fill::solid(Color::BLACK)));
        for (t, k) in [(0.0, 0), (1.9, 0), (2.1, 1), (6.0, 1), (7.5, 2), (40.0, 2)] {
            assert_eq!(slot(&p, t), k, "{t}");
        }
    }
}
