//! Les gestes de la timeline qui prennent plusieurs clips : la touche tenue, le cadre tiré à la souris, les clips
//! choisis qu'on glisse tous ensemble, l'outil « tout ce qui suit », et le panneau de ce qui est choisi.

use super::inspector::{section, wide_button};
use super::timeline::{Axis, home, home_line, nearest, stick};
use super::stage;
use crate::app::App;
use crate::keys::say;
use crate::theme::*;
use eframe::egui::*;
use motion_core::Kind;

/// Des clips tenus par la souris.
pub struct Crowd {
    ids: Vec<u64>,
    /// Là où on les a pris : l'instant, et la piste si c'est par un calque. −1 : sous la première.
    from: f64,
    row: Option<i32>,
    /// Du début à la fin du clip tenu, puis de tous.
    spans: Vec<(f64, f64)>,
    marks: Vec<f64>,
}

/// Un cadre tiré à la souris : son premier coin, et ce qui était déjà choisi.
pub struct Lasso {
    t: f64,
    y: f32,
    kept: Vec<u64>,
}

/// Vrai si une touche demande d'ajouter à ce qui est choisi.
fn adding(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.shift || i.modifiers.command)
}

/// Choisit le clip qu'on vient de toucher, selon la touche tenue. Vrai si tout ce qui est choisi se glisse avec lui :
/// sa piste n'a alors plus rien à faire.
pub(super) fn take(app: &mut App, ui: &Ui, resp: &Response, id: u64) -> bool {
    let (click, start) = (resp.clicked(), resp.drag_started_by(PointerButton::Primary));
    let alt = ui.input(|i| i.modifiers.alt);
    if (click || start) && app.timeline.after {
        let at = app.doc.span_of(id).map_or(0.0, |s| s.0);
        follow(app, ui, at, Some(id));
    } else if click && adding(ui) {
        app.doc.toggle(id);
    } else if click && alt {
        app.doc.choose_only(id);
    } else if click || (start || resp.secondary_clicked()) && !app.doc.has(id) {
        app.doc.choose(Some(id));
    } else if start {
        app.doc.lead(id);
    }
    // Une transition se copie toute seule en la posant ailleurs.
    let pass = app.doc.project.layer(id).is_some_and(|l| matches!(l.kind, Kind::Pass(_)));
    if start && app.doc.has(id) && (app.doc.many() || alt && !pass) {
        hold(app, ui, id);
    }
    app.timeline.crowd.is_some()
}

/// Tout ce qui commence à cet instant ou après ; avec Maj, seulement sur la piste de ce clip.
fn follow(app: &mut App, ui: &Ui, t: f64, on: Option<u64>) {
    app.timeline.after = false;
    let places = crate::track::places(&app.doc.project);
    let row = on.and_then(|id| places.iter().find(|p| p.id == id)).map(|p| p.row).filter(|_| adding(ui));
    app.doc.choose_after(t, row);
    match on {
        Some(id) if app.doc.has(id) => app.doc.lead(id),
        _ => {}
    }
}

fn hold(app: &mut App, ui: &Ui, id: u64) {
    app.doc.commit();
    let Some(z) = app.timeline.zones else { return };
    let at = ui.input(|i| i.pointer.press_origin()).or(ui.ctx().pointer_latest_pos()).unwrap_or_default();
    let ids = app.doc.chosen();
    let spans = [app.doc.span_of(id), app.doc.span(&ids)].into_iter().flatten().collect();
    let row = app.doc.project.layer(id).map(|_| z.row(at.y));
    app.timeline.crowd = Some(Crowd { from: z.time(at.x), row, spans, marks: app.doc.edges(&ids), ids });
}

/// Fait suivre la souris à tout ce qui est tenu. Chaque image du geste repart du début : rien ne dérive.
pub(super) fn carry(app: &mut App, ui: &Ui, ax: Axis) {
    let Some(c) = app.timeline.crowd.take() else { return };
    let (Some(z), Some(m)) = (app.timeline.zones, ui.ctx().pointer_latest_pos()) else { return };
    if !ui.input(|i| i.pointer.any_down()) {
        app.timeline.show_choice();
        return;
    }
    let (free, copy) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    let by = ax.t(m.x) - c.from;
    let beats = app.timeline.beats.clone();
    let own = app.timeline.music.is_some_and(|id| c.ids.contains(&id));
    let here = [app.time];
    // Une copie s'aimante aussi à ses modèles.
    let models: Vec<f64> = if copy { c.spans.iter().flat_map(|s| [s.0, s.1]).collect() } else { Vec::new() };
    let near = |t: f64| {
        let marks = c.marks.iter().chain(&here).chain(&models).copied();
        beats.near(t, ax.px).filter(|_| !own).or_else(|| nearest(marks, t, (6.0 / ax.px) as f64)).filter(|_| !free)
    };
    let stuck = c.spans.iter().filter_map(|s| Some(stick(s.0 + by, s.1 - s.0, near)? - s.0));
    let step = if free { 100.0 } else { 20.0 };
    let grid = || c.spans.first().map_or(by, |s| ((s.0 + by) * step).round() / step - s.0);
    let rows = c.row.map_or(0, |r| z.row(m.y) - r);
    // Sur la même piste, une copie n'a rien à faire sur son modèle.
    let stays = !free && !(copy && rows == 0) && home(by, ax.px, rows != 0);
    let by = if stays { 0.0 } else { stuck.min_by(|a, b| (a - by).abs().total_cmp(&(b - by).abs())).unwrap_or_else(grid) };
    app.timeline.pulled = true;
    app.doc.carry(&c.ids, by, rows, copy);
    if let Some(s) = c.spans.first().filter(|_| stays && rows != 0) {
        home_line(app, ui, s.0);
    }
    ui.ctx().set_cursor_icon(if copy { CursorIcon::Copy } else { CursorIcon::Grabbing });
    if let Some((a, _)) = app.doc.sel.and_then(|id| app.doc.span_of(id)) {
        let n = app.doc.chosen().len();
        let when = if a > 60.0 { stage::clock(a) } else { format!("{a:.2} s") }.replace('.', ",");
        let what = match (copy, n) {
            (true, 1) => format!("Copie à {when}"),
            (true, n) => format!("{n} copies, {when}"),
            _ => format!("{n} clips, {when}"),
        };
        let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("mesure")));
        stage::tag(&p, pos2(m.x, m.y - 28.0), &what);
    }
    app.timeline.crowd = Some(c);
}

/// Ce qu'on fait là où il n'y a pas de clip : tirer un cadre, ou ne plus rien choisir.
pub(super) fn empty(app: &mut App, ui: &Ui, resp: &Response, ax: Axis) {
    let Some(m) = resp.interact_pointer_pos() else { return };
    if resp.clicked() && app.timeline.after {
        follow(app, ui, ax.t(m.x), None);
    } else if resp.clicked() && !adding(ui) {
        app.doc.sel = None;
    } else if resp.drag_started_by(PointerButton::Primary) {
        app.timeline.after = false;
        let m = ui.input(|i| i.pointer.press_origin()).unwrap_or(m);
        let kept = if adding(ui) { app.doc.chosen() } else { Vec::new() };
        app.timeline.lasso = Some(Lasso { t: ax.t(m.x), y: m.y, kept });
    }
}

/// Le cadre tiré à la souris. Il prend tout ce qu'il touche, sur les pistes, parmi les sons et les sous-titres.
pub(super) fn lasso(app: &mut App, ui: &Ui, all: Rect, ax: Axis) {
    let nets = std::mem::take(&mut app.timeline.nets);
    let Some(l) = app.timeline.lasso.take() else { return };
    let (Some(m), true) = (ui.ctx().pointer_latest_pos(), ui.input(|i| i.pointer.any_down())) else {
        app.timeline.show_choice();
        return;
    };
    app.timeline.pulled = true;
    let r = Rect::from_two_pos(pos2(ax.x(l.t), l.y), all.clamp(m));
    let mut ids = l.kept.clone();
    ids.extend(nets.iter().filter(|n| n.1.intersects(r) && !app.doc.held(n.0)).map(|n| n.0));
    let ids = app.doc.family(&ids);
    app.doc.choose_many(ids);
    let p = ui.painter_at(all);
    p.rect(r, 2, LIME.gamma_multiply(0.12), Stroke::new(1.0, LIME), StrokeKind::Inside);
    app.timeline.lasso = Some(l);
}

/// L'outil « tout ce qui suit », à côté de la souris.
pub(super) fn after(ui: &Ui, area: Rect) {
    let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| area.contains(*m)) else { return };
    let p = ui.painter_at(area);
    p.vline(m.x, area.y_range(), Stroke::new(1.0, LIME.gamma_multiply(0.6)));
    let q = Rect::from_center_size(m + vec2(17.0, 12.0), Vec2::splat(18.0));
    icon(&p, q.translate(vec2(1.0, 1.0)), Icon::After, Color32::BLACK);
    icon(&p, q, Icon::After, LIME);
}

/// Petite chaîne sur un clip lié.
pub(super) fn chain(app: &App, p: &Painter, bar: Rect, id: u64) {
    if bar.width() > 46.0 && !app.doc.project.linked(id).is_empty() {
        let c = pos2(bar.right() - 12.0, bar.top() + 7.5);
        icon(p, Rect::from_center_size(c, Vec2::splat(13.0)), Icon::Link, Color32::from_white_alpha(220));
    }
}

// ---------------------------------------------------------------- menu et panneau

/// Ce qu'on peut faire de plusieurs clips : (libellé, action).
type Act = (String, fn(&mut App));

/// Lier ou délier, si l'un des deux a un sens ici.
pub fn link_act(app: &App) -> Option<Act> {
    let ids = app.doc.chosen();
    let own = app.doc.project.linked(*ids.first()?);
    let one = !own.is_empty() && ids.iter().all(|id| own.contains(id));
    match () {
        _ if one => Some((say("Délier (Ctrl+L)").into(), App::link)),
        _ if ids.len() > 1 => Some((say("Lier (Ctrl+L)").into(), App::link)),
        _ => None,
    }
}

/// Menu du clic droit dans le vide des pistes.
pub fn blank_menu(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(230.0);
    if ui.button("Coller").clicked() {
        app.paste();
        ui.close();
    }
    if !app.doc.inside() && ui.button("Garder tout ce montage comme modèle…").clicked() {
        app.doc.sel = None;
        app.keep_model(None);
        ui.close();
    }
}

/// Menu du clic droit quand plusieurs clips sont choisis.
pub fn menu(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(210.0);
    ui.label(weak(format!("{} clips choisis", app.doc.chosen().len())));
    let ctx = ui.ctx().clone();
    let link = link_act(app);
    let (merge, blocks) = (app.doc.can_merge(), !app.doc.blocks().is_empty());
    let top = !app.doc.inside();
    let mut item = |s: &str, f: &mut dyn FnMut(&mut App)| {
        if ui.button(s).clicked() {
            f(app);
            ui.close();
        }
    };
    if let Some((name, f)) = link {
        item(&name, &mut |a| f(a));
    }
    if merge {
        item(&say("Fusionner en un bloc (Ctrl+G)"), &mut |a| a.merge());
    }
    if blocks {
        item(&say("Défusionner (Ctrl+Maj+G)"), &mut |a| a.unmerge());
    }
    item(&say("Dupliquer (Ctrl+D)"), &mut |a| a.doc.duplicate());
    item("Copier", &mut |a| a.copy(&ctx));
    item("Coller", &mut |a| a.paste());
    item(&say("Couper à la tête de lecture (Ctrl+K)"), &mut |a| a.split());
    if top {
        item("Garder comme modèle…", &mut |a| a.keep_model(None));
    }
    item("Afficher ou masquer", &mut |a| show_or_hide(a));
    item("Verrouiller", &mut |a| lock(a));
    item("Supprimer", &mut |a| a.doc.delete(a.time));
}

fn show_or_hide(app: &mut App) {
    let hidden = app.doc.chosen().iter().filter_map(|id| app.doc.project.layer(*id)).all(|l| !l.visible);
    app.doc.each_layer(|l| l.visible = hidden);
}

fn lock(app: &mut App) {
    let locked = app.doc.chosen().iter().filter_map(|id| app.doc.project.layer(*id)).all(|l| l.locked);
    app.doc.each_layer(|l| l.locked = !locked);
}

/// Hauteur de la ligne qui dit dans quel bloc on est.
pub(super) const CRUMBS: f32 = 34.0;

/// Le chemin jusqu'au bloc ouvert, et le retour à la vidéo.
pub(super) fn crumbs(app: &mut App, ui: &mut Ui, r: Rect) {
    ui.painter().rect_filled(r, 0, BLOCK.gamma_multiply(0.28));
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE));
    let names = app.doc.trail();
    let mut to = None;
    let mut ui = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
    ui.spacing_mut().item_spacing.x = 6.0;
    if primary(&mut ui, "‹  Retour à la vidéo", 24.0).on_hover_text("Échap").clicked() {
        to = Some(0);
    }
    ui.add_space(8.0);
    for (i, name) in names.iter().enumerate() {
        ui.label(weak("›"));
        if i + 1 == names.len() {
            ui.label(strong(cut_name(name), 13.0));
        } else if ui.button(cut_name(name)).on_hover_text("Revenir dans ce bloc").clicked() {
            to = Some(i + 1);
        }
    }
    ui.add_space(10.0);
    ui.add(Label::new(weak("Tu es dans ce bloc : seuls ses calques se voient ici.").size(12.0)).truncate());
    if to.is_some() {
        app.timeline.leaves = to;
    }
}

fn cut_name(s: &str) -> String {
    let short: String = s.chars().take(28).collect();
    if short.len() < s.len() { format!("{}…", short.trim_end()) } else { short }
}

/// Panneau de droite dans un bloc ouvert, quand rien n'y est choisi.
pub fn inside(app: &mut App, ui: &mut Ui) {
    let name = app.doc.trail().pop().unwrap_or_default();
    ui.label(strong(cut_name(&name), 15.0));
    let long = format!("{:.1} s", app.doc.project.duration()).replace('.', ",");
    let n = app.doc.scene().layers.len();
    ui.label(weak(format!("{n} calque{}, {long}", if n > 1 { "s" } else { "" })));
    section(ui, "Bloc ouvert", |ui| {
        ui.add(Label::new(weak("Change ses calques comme d'habitude, ajoutes-en, retires-en. Tout se retrouve dans la vidéo quand tu y reviens.")).wrap());
        ui.add_space(4.0);
        if wide_button(ui, "Revenir à la vidéo") {
            app.timeline.leaves = Some(0);
        }
    });
}

impl App {
    /// Lie ce qui est choisi, ou le délie.
    pub fn link(&mut self) {
        match self.doc.link() {
            Some(true) => self.say("Liés : ils se choisissent et se déplacent ensemble"),
            Some(false) => self.say("Déliés : chacun se déplace seul"),
            None => self.fail("Choisis d'abord plusieurs clips : clique dessus en tenant Maj, ou tire un cadre autour"),
        }
    }
}

/// Ce à quoi le clip réglé est lié, en haut de ses réglages.
pub fn linked_line(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.doc.sel else { return };
    let others: Vec<String> = app.doc.project.linked(id).iter().filter(|o| **o != id).map(|o| name(app, *o)).collect();
    if others.is_empty() {
        return;
    }
    let with = if others.len() > 1 { format!("{} autres clips", others.len()) } else { format!("« {} »", others[0]) };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        icon(ui.painter(), r, Icon::Link, LIME);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tip = say("Chacun se choisira et se déplacera seul (Ctrl+L)");
            if ui.button("Délier").on_hover_text(tip).clicked() {
                app.doc.project.unlink(&[id]);
                app.doc.choose_only(id);
            }
            ui.add(Label::new(weak(format!("Lié à {with}"))).truncate());
        });
    });
}

/// Le nom d'un clip, quel qu'il soit.
fn name(app: &App, id: u64) -> String {
    let p = &app.doc.project;
    let text = || p.subtitles().iter().find(|s| s.id == id).map(|s| s.text.clone());
    let sound = || p.sounds.iter().find(|s| s.id == id).map(|s| s.name.clone());
    let s = p.layer(id).map(|l| l.name.clone()).or_else(sound).or_else(text).unwrap_or_default();
    s.chars().take(40).collect()
}

/// Panneau de droite quand plusieurs clips sont choisis.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let ids = app.doc.chosen();
    ui.label(strong(format!("{} clips choisis", ids.len()), 15.0));
    if let Some((a, b)) = app.doc.span(&ids) {
        let t = |t: f64| format!("{t:.2} s").replace('.', ",");
        ui.label(weak(format!("De {} à {}", t(a), t(b))));
    }
    let layers = ids.iter().filter(|id| app.doc.project.layer(**id).is_some()).count();
    section(ui, "Ensemble", |ui| {
        if let Some((name, f)) = link_act(app) {
            let tip = "Liés, ils se choisissent et se déplacent toujours ensemble";
            if wide_button(ui, &name) {
                f(app);
            }
            ui.add(Label::new(weak(tip).size(11.5)).wrap());
            ui.add_space(4.0);
        }
        if app.doc.can_merge() {
            if wide_button(ui, &say("Fusionner en un bloc (Ctrl+G)")) {
                app.merge();
            }
            let tip = "Ils deviennent un seul clip, avec ses propres effets. Tu peux toujours l'ouvrir ou le défusionner.";
            ui.add(Label::new(weak(tip).size(11.5)).wrap());
            ui.add_space(4.0);
        }
        if wide_button(ui, &say("Couper à la tête de lecture (Ctrl+K)")) {
            app.split();
        }
        if wide_button(ui, &say("Dupliquer (Ctrl+D)")) {
            app.doc.duplicate();
        }
        if layers > 0 && wide_button(ui, "Afficher ou masquer") {
            show_or_hide(app);
        }
        if layers > 0 && wide_button(ui, "Verrouiller") {
            lock(app);
        }
        if wide_button(ui, "Supprimer") {
            app.doc.delete(app.time);
        }
    });
    section(ui, "Déplacer", |ui| {
        let keys = [
            say("Glisse l'un d'eux : tous le suivent."),
            say("Alt+glisser : ce sont des copies qui partent."),
            say("Alt+← ou → : une image plus tôt ou plus tard."),
            say("Alt+↑ ou ↓ : une piste plus haut ou plus bas."),
        ];
        for k in keys {
            ui.add(Label::new(weak(k)).wrap());
        }
        if layers > 0 {
            ui.add_space(4.0);
            ui.add(Label::new(weak("Un effet choisi à gauche s'applique à tous les calques choisis.")).wrap());
        }
    });
}
