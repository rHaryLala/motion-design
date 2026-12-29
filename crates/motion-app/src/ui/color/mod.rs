//! L'espace « Étalonnage » : l'image en grand, les corrections à gauche, les mesures à droite, les outils en bas.

pub mod dials;
pub mod mask;
mod scopes;
mod tools;

use super::stage;
use crate::app::App;
use crate::grade;
use crate::keys::say;
use crate::theme::*;
use eframe::egui::*;
use motion_core::grade::looks::FIXES;
use motion_core::grade::{Grade, MOST, Step};
use motion_core::{Kind, Project};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Base,
    Wheels,
    Curves,
    Pick,
    Zone,
    Looks,
    Finish,
}

pub struct State {
    pub open: bool,
    /// Correction en main, et sa forme.
    pub step: usize,
    pub shape: Option<usize>,
    /// Le calque dont on parlait à l'image d'avant.
    on: Option<u64>,
    pub tab: Tab,
    line: dials::Line,
    /// Voir où agit la correction, au lieu de son effet.
    pub seen: bool,
    /// Voir l'image d'avant.
    pub before: bool,
    pub drop: Option<mask::Drop>,
    /// Points d'un tracé libre qu'on dessine.
    pub drawing: Option<Vec<motion_core::Vec2>>,
    pub(super) grab: Option<mask::Grab>,
    views: [scopes::View; 2],
    meter: scopes::Meter,
    copied: Option<Grade>,
    /// « Mes styles », lus un par un quand on les voit.
    mine: Vec<grade::Style>,
    listed: bool,
    reading: bool,
    rename: Option<(usize, String)>,
    /// Une correction qui se prépare, pour ce calque.
    matching: Option<(u64, Receiver<Option<Step>>)>,
}

impl Default for State {
    fn default() -> State {
        State {
            open: false,
            step: 0,
            shape: None,
            on: None,
            tab: Tab::Base,
            line: Default::default(),
            seen: false,
            before: false,
            drop: None,
            drawing: None,
            grab: None,
            views: [scopes::View::Parade, scopes::View::Vector],
            meter: Default::default(),
            copied: None,
            mine: Vec::new(),
            listed: false,
            reading: false,
            rename: None,
            matching: None,
        }
    }
}

impl State {
    /// La zone à montrer à la place de l'image.
    pub fn show(&self) -> Option<(u64, usize)> {
        Some((self.on?, self.step)).filter(|_| self.open && self.seen && !self.before)
    }

    fn calm(&mut self) {
        (self.shape, self.drop, self.drawing, self.grab, self.seen, self.rename) = (None, None, None, None, false, None);
    }
}

impl App {
    /// Passe du montage à l'étalonnage, ou en revient.
    pub fn grade_space(&mut self, on: bool) {
        self.color.calm();
        (self.color.open, self.color.before) = (on, false);
        (self.stage.pick, self.stage.aim, self.stage.star) = (None, None, None);
        if on {
            self.keep_grading();
        }
    }

    /// Le clip étalonné est celui qu'on regarde.
    pub(super) fn keep_grading(&mut self) -> Option<u64> {
        let id = self.doc.grade_target(self.time);
        if id.is_some() && (self.doc.sel != id || self.doc.many()) {
            self.doc.choose_only(id.unwrap());
        }
        if self.color.on != id {
            self.color.on = id;
            self.color.calm();
            let n = id.map_or(0, |id| self.doc.grade_of(id).steps.len());
            self.color.step = n.saturating_sub(1);
        }
        id
    }

    /// Ce que l'aperçu dessine à la place du projet, pendant l'étalonnage.
    pub fn grading_view(&self) -> Option<Project> {
        let id = self.color.on.filter(|_| self.color.open)?;
        // La pipette d'un calque d'étalonnage lit l'image : il ne doit pas la changer pendant ce temps.
        let bare = self.color.drop.is_some() && self.doc.scene().layer(id).is_some_and(|l| matches!(l.kind, Kind::Adjust(_)));
        (self.color.before || bare).then(|| self.doc.ungraded(id))
    }

    /// Échap : quitte le geste en cours, puis l'espace.
    pub fn leave_grading(&mut self) {
        let s = &mut self.color;
        if s.drop.take().is_none() && s.drawing.take().is_none() && s.shape.take().is_none() {
            self.grade_space(false);
        }
    }

    /// Suppr : la forme en main, jamais le clip.
    pub fn erase_shape(&mut self) {
        let Some((id, n)) = self.color.on.zip(self.color.shape) else { return };
        let mut g = self.doc.grade_of(id);
        if let Some(z) = g.steps.get_mut(self.color.step).map(|s| &mut s.zone).filter(|z| n < z.shapes.len()) {
            z.shapes.remove(n);
        }
        self.color.shape = None;
        self.doc.set_grade(id, g);
    }

    pub fn copy_grade(&mut self) {
        let Some(id) = self.color.on else { return };
        self.color.copied = Some(self.doc.grade_of(id));
        self.say("Étalonnage copié. Va sur un autre clip et colle-le.");
    }

    pub fn paste_grade(&mut self) {
        let Some((id, g)) = self.color.on.zip(self.color.copied.clone()) else { return };
        self.color.step = g.steps.len().saturating_sub(1);
        self.color.shape = None;
        self.doc.set_grade(id, g);
    }

    /// Un style de « Mes styles » vient d'être lu, pour sa vignette.
    pub fn style_read(&mut self, p: std::path::PathBuf, c: Result<motion_core::grade::Cube, String>) {
        self.color.reading = false;
        match c {
            Ok(c) => {
                if let Some(s) = self.color.mine.iter_mut().find(|s| s.path == p) {
                    s.cube = Some(Arc::new(c));
                }
            }
            // Abîmé ou parti : il ne sert plus à rien ici.
            Err(_) => self.color.mine.retain(|s| s.path != p),
        }
    }

    /// Des styles viennent d'être copiés dans « Mes styles ». Un seul se pose tout de suite.
    pub fn styles_kept(&mut self, new: Vec<(std::path::PathBuf, motion_core::grade::Cube)>, bad: Vec<String>) {
        let n = new.len();
        for (p, c) in new {
            self.color.mine.retain(|s| s.path != p);
            self.color.mine.push(grade::Style::new(p, Some(Arc::new(c))));
        }
        let mine = &mut self.color.mine;
        let last = mine.last().map(|s| s.path.clone());
        mine.sort_by_cached_key(|s| s.name.to_lowercase());
        self.color.tab = Tab::Looks;
        match (n, bad.first()) {
            (0, Some(e)) => self.fail(e.clone()),
            (0, None) => self.fail("Il n'y a pas de style .cube dans ce dossier. Si c'est une archive .zip, ouvre-la et extrais-la d'abord."),
            (1, _) => {
                if let Some((i, id)) = self.color.mine.iter().position(|s| Some(&s.path) == last.as_ref()).zip(self.color.on.filter(|_| self.color.open)) {
                    let mut g = self.doc.grade_of(id);
                    self.wear_mine(i, &mut g);
                    self.doc.set_grade(id, g);
                }
            }
            (n, None) => self.say(format!("{n} styles ajoutés dans « Mes styles », pour tous tes projets.")),
            (n, Some(_)) => self.say(format!("{n} styles ajoutés dans « Mes styles ». {} fichiers ne se lisent pas.", bad.len())),
        }
    }

    fn wear_mine(&mut self, i: usize, g: &mut Grade) {
        let Some((name, c)) = self.color.mine.get(i).and_then(|s| Some((s.name.clone(), s.cube.clone()?))) else { return };
        let lut = self.doc.project.keep_lut((*c).clone());
        match grade::dress_lut(g, &name, lut) {
            Some(i) => self.color.step = i,
            None => self.fail(FULL),
        }
    }

    fn match_with(&mut self, other: u64) {
        let Some(id) = self.color.on else { return };
        let middle = |id: u64| self.doc.scene().layer(id).map_or(0.0, |l| (l.start + l.end) / 2.0);
        let (a, b) = ((self.doc.alone_for_colours(id), self.time), (self.doc.alone_for_colours(other), middle(other)));
        let ((tx, rx), ctx) = (channel(), self.ctx.clone());
        std::thread::spawn(move || {
            _ = tx.send(grade::match_to(a, b));
            ctx.request_repaint();
        });
        self.color.matching = Some((id, rx));
    }

    fn matched(&mut self) {
        let Some((id, rx)) = &self.color.matching else { return };
        let id = *id;
        match rx.try_recv() {
            Ok(Some(step)) => {
                self.color.matching = None;
                let mut g = self.doc.grade_of(id);
                match grade::add(&mut g, usize::MAX - 1, step) {
                    Some(i) => self.color.step = i,
                    None => return self.fail(FULL),
                }
                self.doc.set_grade(id, g);
            }
            Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.color.matching = None;
                self.fail("Ces deux images ne se comparent pas");
            }
            Err(_) => self.ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }
}

pub const FULL: &str = "Il y a déjà douze corrections : retires-en une d'abord";

pub fn show(app: &mut App, ui: &mut Ui) {
    let side = Frame::new().fill(PANEL);
    let id = app.keep_grading();
    app.matched();
    let img = app.engine.image();
    app.color.meter.read(ui.ctx(), img);
    Panel::bottom("etalonnage-outils").exact_size(292.0).frame(side.inner_margin(Margin::symmetric(14, 10))).show(ui, |ui| match id {
        Some(id) => tools::show(app, ui, id),
        None => _ = ui.centered_and_justified(|ui| ui.label(weak("Place la tête de lecture sur une vidéo ou une photo : ses réglages apparaîtront ici."))),
    });
    Panel::left("etalonnage-corrections").exact_size(250.0).frame(side.inner_margin(Margin::same(12))).show(ui, |ui| {
        if let Some(id) = id {
            corrections(app, ui, id);
        }
    });
    Panel::right("etalonnage-mesures").exact_size(300.0).frame(side.inner_margin(Margin::same(12))).show(ui, |ui| measures(app, ui));
    CentralPanel::no_frame().frame(Frame::new().fill(BG)).show(ui, |ui| {
        Panel::bottom("etalonnage-clips").exact_size(84.0).frame(side.inner_margin(Margin::symmetric(10, 6))).show(ui, |ui| clips(app, ui));
        stage::show(app, ui);
    });
}

/// Petite image d'un clip, refaite quand son étalonnage change, une fois le geste fini.
fn thumb(app: &mut App, id: u64, at: f64) -> Option<TextureHandle> {
    let key = format!("etal:{id}:{:x}", app.doc.look_mark(id));
    let doc = &app.doc;
    app.thumbs.get(&app.engine, &key, || (Arc::new(doc.alone_for_colours(id)), at, 164))
}

/// La vidéo en une ligne, et ses clips à étalonner.
fn clips(app: &mut App, ui: &mut Ui) {
    let d = app.doc.project.duration().max(1e-3);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::click_and_drag());
    let bar = r.shrink2(vec2(2.0, 4.0));
    let p = ui.painter().clone();
    p.rect_filled(bar, 3, CARD);
    let x = |t: f64| bar.left() + (t / d) as f32 * bar.width();
    let list = app.doc.gradables();
    for id in &list {
        let Some(l) = app.doc.scene().layer(*id) else { continue };
        let c = if app.color.on == Some(*id) { LIME } else { kind_color(&l.kind).gamma_multiply(0.7) };
        p.rect_filled(Rect::from_x_y_ranges(x(l.start.max(0.0))..=x(l.end.min(d)) - 1.0, bar.y_range()), 2, c);
    }
    if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) {
        app.seek(((m.x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64 * d);
    }
    p.vline(x(app.time), r.y_range(), Stroke::new(2.0, TEXT));
    resp.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Tête de lecture"));

    ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for id in list {
                let Some(l) = app.doc.scene().layer(id) else { continue };
                let (start, end, name, graded) = (l.start, l.end, l.name.clone(), l.grade().is_some_and(|g| !g.is_idle()));
                let still = !matches!(l.kind, Kind::Image(_));
                let (r, resp) = ui.allocate_exact_size(vec2(82.0, 48.0), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter_at(r.expand(2.0));
                p.rect_filled(r, 5, CARD);
                if still {
                    icon(&p, Rect::from_center_size(r.center(), Vec2::splat(20.0)), Icon::Wheel, WEAK);
                } else {
                    if let Some(t) = thumb(app, id, (start + end) / 2.0) {
                        let s = t.resolution_vec2();
                        let k = (82.0 / s.x).max(48.0 / s.y);
                        let half = vec2(82.0, 48.0) / (s * k) / 2.0;
                        Image::from_texture(&t).uv(Rect::from_center_size(pos2(0.5, 0.5), half * 2.0)).corner_radius(5).paint_at(ui, r);
                    }
                }
                let on = app.color.on == Some(id);
                let edge = if on { LIME } else if resp.hovered() { TEXT } else { LINE };
                ui.painter().rect_stroke(r, 5, Stroke::new(if on { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
                if graded {
                    ui.painter().circle(r.right_top() + vec2(-9.0, 9.0), 4.0, LIME, Stroke::new(1.0, BG));
                }
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Clip : {name}")));
                if resp.on_hover_text(name).clicked() {
                    if app.time < start || app.time >= end {
                        app.seek(start.max(0.0) + ((end - start) / 2.0).min(0.5));
                    }
                    app.doc.choose_only(id);
                }
            }
        });
    });
}

fn corrections(app: &mut App, ui: &mut Ui, id: u64) {
    let Some(l) = app.doc.scene().layer(id) else { return };
    let (locked, kind) = (l.locked, kind_icon(&l.kind));
    let name = l.name.clone();
    let mut g = app.doc.grade_of(id);
    let was = g.clone();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        icon(ui.painter(), r, kind, WEAK);
        ui.add(Label::new(strong(name, 13.5)).truncate());
    });
    if locked {
        ui.label(weak("Calque verrouillé : déverrouille-le dans le montage pour l'étalonner."));
        return;
    }
    ui.horizontal(|ui| {
        switch(ui, "Étalonnage actif", &mut g.on);
    });
    let b = Button::new(if app.color.before { "Voir l'image étalonnée" } else { "Voir l'image d'avant" }).selected(app.color.before);
    if ui.add(b.min_size(vec2(ui.available_width(), 28.0))).on_hover_text("Compare avec l'image d'origine").clicked() {
        app.color.before = !app.color.before;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(strong("Corrections", 13.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Plus, "Ajouter une correction, par-dessus les autres").clicked() {
                let n = g.steps.len();
                match grade::add(&mut g, app.color.step, Step::new(&format!("Correction {}", n + 1))) {
                    Some(i) => pick_step(app, i),
                    None => app.fail(FULL),
                }
            }
        });
    });
    let room = (ui.available_height() - 104.0).max(60.0);
    ScrollArea::vertical().max_height(room).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if g.steps.is_empty() {
            ui.add(Label::new(weak("Touche un réglage en bas : la première correction se crée toute seule.").size(12.5)).wrap());
        }
        let mut todo = None;
        for i in 0..g.steps.len() {
            todo = row(app, ui, &mut g, i).or(todo);
        }
        match todo {
            Some(Todo::Move(i, j)) => {
                g.steps.swap(i, j);
                pick_step(app, j);
            }
            Some(Todo::Copy(i)) => {
                let s = g.steps[i].clone();
                match grade::add(&mut g, i, s) {
                    Some(i) => pick_step(app, i),
                    None => app.fail(FULL),
                }
            }
            Some(Todo::Drop(i)) => {
                g.steps.remove(i);
                pick_step(app, app.color.step.saturating_sub((app.color.step >= i) as usize));
            }
            None => {}
        }
        if g.steps.len() < MOST {
            ui.add_space(2.0);
            ui.menu_button("Corrections prêtes…", |ui| {
                for (name, make) in FIXES {
                    if ui.button(name).clicked() {
                        let mut s = Step::new(name);
                        make(&mut s);
                        if let Some(i) = grade::add(&mut g, usize::MAX - 1, s) {
                            pick_step(app, i);
                        }
                        ui.close();
                    }
                }
            });
        }
    });
    ui.add_space(4.0);
    let w = (ui.available_width() - 6.0) / 2.0;
    let half = |ui: &mut Ui, s: &str, on: bool, tip: &str| ui.add_enabled(on, Button::new(s).min_size(vec2(w, 28.0))).on_hover_text(say(tip)).clicked();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if half(ui, "Copier", !g.is_empty(), "Copie tout cet étalonnage (Ctrl+C)") {
            app.copy_grade();
        }
        if half(ui, "Coller", app.color.copied.is_some(), "Remplace l'étalonnage de ce clip par celui qui est copié (Ctrl+V)")
            && let Some(c) = &app.color.copied
        {
            g = c.clone();
            pick_step(app, g.steps.len().saturating_sub(1));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let others: Vec<_> = app.doc.gradables().into_iter().filter(|o| *o != id).filter_map(|o| app.doc.scene().layer(o)).filter(|l| matches!(l.kind, Kind::Image(_))).map(|l| (l.id, l.name.clone(), l.start, (l.start + l.end) / 2.0)).collect();
        let busy = app.color.matching.is_some();
        ui.add_enabled_ui(!others.is_empty() && !busy, |ui| {
            ui.set_width(w);
            let r = ui.menu_button(if busy { "Je compare…" } else { "Assortir à…" }, |ui| {
                ui.label(weak("Prendre les couleurs de :"));
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (o, name, start, mid) in others {
                        // Des morceaux d'une même vidéo ont tous le même nom : leur image et leur heure les distinguent.
                        let text = format!("{}  {}:{:02}", name.chars().take(24).collect::<String>(), start as u64 / 60, start as u64 % 60);
                        let b = match thumb(app, o, mid) {
                            Some(t) => Button::image_and_text((t.id(), t.resolution_vec2() * (34.0 / t.resolution_vec2().y)), text),
                            None => Button::new(text),
                        };
                        if ui.add(b).clicked() {
                            app.match_with(o);
                            ui.close();
                        }
                    }
                });
            });
            r.response.on_hover_text("Rapproche ce clip d'un autre filmé avec une autre caméra ou une autre lumière");
        });
        if half(ui, "Tout retirer", !g.is_empty(), "Rend au clip ses couleurs d'origine") {
            g = Grade::default();
            pick_step(app, 0);
        }
    });
    if g != was {
        app.doc.set_grade(id, g);
    }
}

enum Todo {
    Move(usize, usize),
    Copy(usize),
    Drop(usize),
}

pub(super) fn pick_step(app: &mut App, i: usize) {
    if app.color.step != i {
        let seen = app.color.seen;
        app.color.calm();
        app.color.seen = seen;
    }
    app.color.step = i;
}

fn row(app: &mut App, ui: &mut Ui, g: &mut Grade, i: usize) -> Option<Todo> {
    let n = g.steps.len();
    let mut todo = None;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let on = app.color.step == i;
    let fill = if on { Color32::from_rgb(0x3A, 0x3A, 0x44) } else if resp.hovered() { HOVER } else { CARD };
    ui.painter().rect_filled(r, 6, fill);
    if on {
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 2, LIME);
    }
    let s = &mut g.steps[i];
    let text = Rect::from_min_max(r.min + vec2(12.0, 4.0), r.max - vec2(56.0, 4.0));
    if let Some((_, mut name)) = app.color.rename.clone().filter(|x| x.0 == i) {
        let e = ui.put(text, TextEdit::singleline(&mut name).char_limit(40));
        if !e.has_focus() && !e.lost_focus() {
            e.request_focus();
        }
        if e.lost_focus() {
            if !name.trim().is_empty() {
                s.name = name.trim().into();
            }
            app.color.rename = None;
        } else {
            app.color.rename = Some((i, name));
        }
    } else {
        let c = if s.on { TEXT } else { Color32::from_gray(110) };
        let f = FontId::proportional(13.0);
        let name = shorten(ui.painter(), &s.name, &f, text.width());
        ui.painter().text(text.left_center(), Align2::LEFT_CENTER, name, f, c);
    }
    // Un repère quand elle n'agit pas partout.
    if !s.zone.is_whole() || s.recipe.pick.is_some() {
        icon(ui.painter(), Rect::from_center_size(r.right_center() - vec2(44.0, 0.0), Vec2::splat(13.0)), Icon::Target, WEAK);
    }
    let eye = Rect::from_center_size(r.right_center() - vec2(18.0, 0.0), Vec2::splat(24.0));
    let e = ui.interact(eye, ui.scope_id().with(("actif", i)), Sense::click());
    icon(ui.painter(), eye.shrink(4.0), if s.on { Icon::Eye } else { Icon::EyeOff }, if e.hovered() { LIME } else { WEAK });
    e.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Activer la correction"));
    if e.on_hover_text(if s.on { "Couper cette correction" } else { "La remettre" }).clicked() {
        s.on = !s.on;
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &s.name));
    if resp.clicked() {
        pick_step(app, i);
    }
    if resp.double_clicked() {
        app.color.rename = Some((i, s.name.clone()));
    }
    resp.context_menu(|ui| {
        if ui.button("Renommer").clicked() {
            app.color.rename = Some((i, g.steps[i].name.clone()));
            ui.close();
        }
        for (name, ok, t) in [("Avant les autres", i > 0, Todo::Move(i, i.wrapping_sub(1))), ("Après les autres", i + 1 < n, Todo::Move(i, i + 1)), ("Dupliquer", n < MOST, Todo::Copy(i)), ("Supprimer", true, Todo::Drop(i))] {
            if ui.add_enabled(ok, Button::new(name)).clicked() {
                todo = Some(t);
                ui.close();
            }
        }
    });
    if on {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let mut act = |ui: &mut Ui, i: Icon, tip: &str, ok: bool, t: Todo| {
                if ui.add_enabled_ui(ok, |ui| icon_button(ui, i, tip)).inner.clicked() {
                    todo = Some(t);
                }
            };
            act(ui, Icon::Up, "L'appliquer plus tôt", i > 0, Todo::Move(i, i.wrapping_sub(1)));
            act(ui, Icon::Down, "L'appliquer plus tard", i + 1 < n, Todo::Move(i, i + 1));
            act(ui, Icon::Copy, "La dupliquer", n < MOST, Todo::Copy(i));
            act(ui, Icon::Trash, "La supprimer", true, Todo::Drop(i));
            let mut k = g.steps[i].recipe.force * 100.0;
            let d = ui.add(DragValue::new(&mut k).range(0.0..=100.0).speed(0.5).max_decimals(0).suffix(" %"));
            d.on_hover_text("Force de cette correction");
            g.steps[i].recipe.force = (k / 100.0).clamp(0.0, 1.0);
        });
    }
    todo
}

fn measures(app: &mut App, ui: &mut Ui) {
    let s = &app.color.meter.now;
    let (dark, bright) = (s.crushed * 100.0, s.burnt * 100.0);
    let h = ((ui.available_height() - 110.0) / 2.0).clamp(90.0, 240.0);
    for i in 0..2 {
        ui.push_id(i, |ui| segmented(ui, &mut app.color.views[i], &scopes::View::ALL));
        app.color.meter.show(ui, app.color.views[i], vec2(ui.available_width(), h));
        ui.add_space(4.0);
    }
    let say = match (dark > 2.0, bright > 1.0) {
        (true, true) => format!("{dark:.0} % de l'image est toute noire, {bright:.0} % toute blanche : ces détails sont perdus."),
        (true, _) => format!("{dark:.0} % de l'image est toute noire : ces détails sont perdus."),
        (_, true) => format!("{bright:.0} % de l'image est toute blanche : ces détails sont perdus."),
        _ => "Ni noir bouché, ni blanc brûlé.".into(),
    };
    ui.add(Label::new(weak(say).size(12.0)).wrap());
}
