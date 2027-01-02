//! Écran d'accueil : choisir un format, puis un template ou un projet vide.

use crate::app::{App, Next, data_dir, recovery_file};
use crate::keep::folder;
use crate::own::{self, To};
use crate::theme::*;
use crate::ui::export::reveal;
use crate::ui::update;
use eframe::egui::{self, *};
use motion_core::{Aspect, Project, templates};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct State {
    pub aspect: Aspect,
    pub recovery: bool,
    recents: Vec<PathBuf>,
    /// Templates fabriqués pour le format choisi, réutilisés par toutes leurs vignettes.
    built: Vec<(Aspect, usize, Arc<Project>)>,
}

fn list_file() -> Option<PathBuf> {
    Some(data_dir()?.join("recents.json"))
}

impl State {
    pub fn new() -> State {
        let recents = list_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str::<Vec<PathBuf>>(&s).ok())
            .unwrap_or_default();
        State {
            aspect: Aspect::Tall,
            recovery: recovery_file().is_some_and(|f| f.exists()),
            recents: with_folder(recents),
            built: Vec::new(),
        }
    }

    /// `old` : le même projet, sous un nom qu'il n'a plus.
    pub fn remember(&mut self, p: &Path, old: Option<&Path>) {
        let p = p.canonicalize().unwrap_or(p.into());
        if self.recents.first() == Some(&p) {
            return;
        }
        self.recents.retain(|x| *x != p && old.is_none_or(|o| x.file_name() != o.file_name() || x.exists()));
        self.recents.insert(0, p);
        self.recents.truncate(MOST);
        if let (Some(f), Ok(s)) = (list_file(), serde_json::to_string(&self.recents)) {
            _ = std::fs::write(f, s);
        }
    }

    fn template(&mut self, i: usize, a: Aspect) -> Arc<Project> {
        if let Some(b) = self.built.iter().find(|b| (b.0, b.1) == (a, i)) {
            return b.2.clone();
        }
        let p = Arc::new((templates::ALL[i].build)(a));
        self.built.push((a, i, p.clone()));
        p
    }
}

/// Projets montrés sur l'accueil.
const MOST: usize = 24;

/// Les derniers projets ouverts, puis ceux du dossier des projets, du plus récent au plus ancien.
fn with_folder(recents: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = recents.into_iter().filter(|p| p.exists()).collect();
    let list = folder().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let mut more: Vec<_> = list
        .filter(|p| p.extension().is_some_and(|e| e == "motion"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p.canonicalize().ok()?)))
        .filter(|(_, p)| !out.contains(p))
        .collect();
    more.sort_by_key(|m| std::cmp::Reverse(m.0));
    out.extend(more.into_iter().map(|m| m.1));
    out.truncate(MOST);
    out
}

/// Images par seconde des vignettes animées.
const FPS: f64 = 12.0;

/// Vignette de template ; elle s'anime quand `live` est vrai.
pub fn template_image(app: &mut App, i: usize, a: Aspect, r: Rect, live: bool, p: &Painter) {
    let project = app.home.template(i, a);
    film_image(app, &format!("tpl:{i}:{a:?}"), project, r, live, p);
}

/// Vignette d'un de ses propres modèles.
pub fn model_image(app: &mut App, id: u64, a: Aspect, r: Rect, live: bool, p: &Painter) {
    if let Some(project) = app.own.shape(id, a) {
        film_image(app, &format!("mod:{id}:{a:?}"), project, r, live, p);
    }
}

/// Au-delà, une vignette ne joue que le début : un montage de dix minutes en demanderait des milliers.
const LONGEST: f64 = 20.0;

fn film_image(app: &mut App, name: &str, project: Arc<Project>, r: Rect, live: bool, p: &Painter) {
    let w = (r.width() * app.ppp) as u32;
    let still = crate::app::cover(&project);
    let mut tex = {
        let project = project.clone();
        app.thumbs.get(&app.engine, &format!("{name}:{w}"), || (project, still, w))
    };
    if live {
        let n = ((project.duration().min(LONGEST) * FPS) as usize).max(1);
        // Tout le film est demandé d'un coup, dans l'ordre : il se joue dès les premières images.
        for k in 0..n {
            let project = project.clone();
            app.thumbs.get(&app.engine, &format!("{name}:{w}:{k}"), || (project, k as f64 / FPS, w));
        }
        let now = p.ctx().input(|i| i.time);
        let k = ((now * FPS) as usize) % n;
        if let Some(t) = app.thumbs.peek(&format!("{name}:{w}:{k}")) {
            tex = Some(t.clone());
        }
        p.ctx().request_repaint();
    }
    checker(p, r, 8.0);
    match tex {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), r, uv, Color32::WHITE);
        }
        None => {
            p.rect_filled(r, 0, CARD);
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let frame = Frame::new().fill(BG).inner_margin(Margin::symmetric(40, 26));
    CentralPanel::no_frame().frame(frame).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        logo(ui, 32.0);
                        ui.add_space(4.0);
                        ui.label(strong("Hetsika", 30.0));
                    });
                    ui.label(weak("Choisis un format, puis un modèle à personnaliser. Tout reste sur ton ordinateur."));
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::new("Ouvrir un projet…").min_size(vec2(130.0, 34.0))).clicked() {
                        app.ask_open();
                    }
                    ui.add_space(8.0);
                    update::line(app, ui);
                });
            });
            if app.home.recovery {
                ui.add_space(8.0);
                Frame::new().fill(CARD).corner_radius(10).inner_margin(12).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(strong("Un travail non enregistré a été retrouvé.", 14.0));
                        if primary(ui, "Le récupérer", 28.0).clicked() {
                            app.recover();
                        }
                        if ui.button("L'ignorer").clicked() {
                            app.home.recovery = false;
                            if let Some(f) = recovery_file() {
                                _ = std::fs::remove_file(f);
                            }
                        }
                    });
                });
            }
            ui.add_space(14.0);
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                for (a, name) in Aspect::ALL {
                    format_card(ui, a, name, &mut app.home.aspect);
                }
                ui.add_space(14.0);
                if blank_card(ui) {
                    chosen = Some(Project::fresh(app.home.aspect));
                }
                if offer_card(ui, Icon::Film, "Montage automatique", "Tes vidéos sur ta musique") {
                    super::montage::open(app);
                }
                if offer_card(ui, Icon::Caption, "Shorts automatiques", "D'une longue vidéo") {
                    super::shorts::choose(app);
                }
            });

            if !app.home.recents.is_empty() {
                ui.add_space(12.0);
                ui.label(strong("Projets récents", 16.0));
                let mut open = None;
                ui.horizontal_wrapped(|ui| {
                    for p in &app.home.recents {
                        let n = p.file_stem().map_or(String::new(), |n| n.to_string_lossy().to_string());
                        let r = ui.button(n).on_hover_text(p.display().to_string());
                        if r.clicked() {
                            open = Some(p.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Montrer dans le dossier").clicked() {
                                reveal(p);
                                ui.close();
                            }
                        });
                    }
                });
                if let Some(p) = open {
                    app.leave(Next::Open(p));
                }
            }

            let a = app.home.aspect;
            let h = match a {
                Aspect::Tall => 252.0,
                Aspect::Wide => 158.0,
                Aspect::Square => 196.0,
            };
            let size = vec2(h * a.size().0 as f32 / a.size().1 as f32, h).round();
            app.open_models();
            if !app.own.list.is_empty() {
                ui.add_space(14.0);
                ui.label(strong("Mes modèles", 16.0));
                let list: Vec<u64> = app.own.list.iter().map(|m| m.id).collect();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(18.0, 16.0);
                    for id in list {
                        if card(app, ui, Card::Own(id), a, size) {
                            app.use_model(id, To::New(a));
                        }
                    }
                });
            }
            for g in templates::GROUPS {
                ui.add_space(14.0);
                ui.label(strong(g, 16.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(18.0, 16.0);
                    for (i, t) in templates::ALL.iter().enumerate().filter(|(_, t)| t.group == g) {
                        if card(app, ui, Card::Ready(i), a, size) {
                            chosen = Some(t.make(a));
                        }
                    }
                });
            }
            if let Some(p) = chosen {
                app.start(p, None);
            }
            ui.add_space(20.0);
        });
    });
}

fn format_card(ui: &mut Ui, a: Aspect, name: &str, now: &mut Aspect) {
    let on = *now == a;
    let (r, resp) = ui.allocate_exact_size(vec2(190.0, 58.0), Sense::click());
    let bg = if on || resp.hovered() { HOVER } else { CARD };
    ui.painter().rect_filled(r, 11, bg);
    if on {
        ui.painter().rect_stroke(r, 11, Stroke::new(2.0, LIME), StrokeKind::Inside);
    }
    let (w, h) = a.size();
    let k = 32.0 / w.max(h) as f32;
    let s = Rect::from_center_size(r.left_center() + vec2(32.0, 0.0), vec2(w as f32 * k, h as f32 * k));
    ui.painter().rect_stroke(s, 4, Stroke::new(2.0, if on { LIME } else { WEAK }), StrokeKind::Inside);
    let (title, note) = name.split_once("  ").unwrap_or((name, ""));
    let x = r.left() + 62.0;
    let p = ui.painter();
    p.text(pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, title, FontId::new(14.0, bold()), TEXT);
    p.text(pos2(x, r.center().y + 10.0), Align2::LEFT_CENTER, note, FontId::proportional(11.5), WEAK);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
    if resp.clicked() {
        *now = a;
    }
}

/// Pour partir de zéro, dans le format choisi. Renvoie vrai si on clique.
fn blank_card(ui: &mut Ui) -> bool {
    offer_card(ui, Icon::Plus, "Projet vide", "Partir de zéro")
}

fn offer_card(ui: &mut Ui, picture: Icon, name: &str, about: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(if picture == Icon::Plus { 190.0 } else { 232.0 }, 58.0), Sense::click());
    let p = ui.painter();
    p.rect_stroke(r, 11, Stroke::new(1.5, if resp.hovered() { LIME } else { LINE }), StrokeKind::Inside);
    icon(p, Rect::from_center_size(r.left_center() + vec2(32.0, 0.0), Vec2::splat(24.0)), picture, LIME);
    let x = r.left() + 62.0;
    p.text(pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, name, FontId::new(14.0, bold()), TEXT);
    p.text(pos2(x, r.center().y + 10.0), Align2::LEFT_CENTER, about, FontId::proportional(11.5), WEAK);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    resp.clicked()
}

#[derive(Clone, Copy)]
enum Card {
    Ready(usize),
    Own(u64),
}

/// Carte de modèle. Renvoie vrai si on l'ouvre.
fn card(app: &mut App, ui: &mut Ui, of: Card, a: Aspect, size: Vec2) -> bool {
    let (name, about, tip) = match of {
        Card::Ready(i) => (templates::ALL[i].name.to_string(), templates::ALL[i].about, templates::ALL[i].about.to_string()),
        Card::Own(id) => (app.own.get(id).map_or(String::new(), |m| m.name.clone()), "", own::about(app, id)),
    };
    let w = size.x.max(150.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, size.y + 40.0), Sense::click());
    if !ui.is_rect_visible(r) {
        return false;
    }
    let img = Rect::from_min_size(r.min, size);
    match of {
        Card::Ready(i) => template_image(app, i, a, img, resp.hovered(), ui.painter()),
        Card::Own(id) => model_image(app, id, a, img, resp.hovered(), ui.painter()),
    }
    // Coins arrondis : on repeint le fond autour.
    round_corners(ui.painter(), img, 9.0, BG);
    if resp.hovered() {
        ui.painter().rect_stroke(img.expand(3.0), 11, Stroke::new(2.0, LIME), StrokeKind::Middle);
    }
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let f = FontId::proportional(11.0);
    let short = shorten(&p, about, &f, w);
    let title = FontId::new(13.0, bold());
    let shown = shorten(&p, &name, &title, w);
    p.text(pos2(r.left(), img.bottom() + 13.0), Align2::LEFT_CENTER, shown, title, TEXT);
    p.text(pos2(r.left(), img.bottom() + 30.0), Align2::LEFT_CENTER, short, f, WEAK);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
    if let Card::Own(id) = of {
        resp.context_menu(|ui| own::menu(app, ui, id));
    }
    resp.on_hover_text(tip).clicked()
}

pub fn round_corners(p: &Painter, r: Rect, rad: f32, bg: Color32) {
    for (c, sx, sy) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.right_bottom(), -1.0, -1.0),
        (r.left_bottom(), 1.0, -1.0),
    ] {
        let o = c + vec2(sx, sy) * rad;
        let arc: Vec<Pos2> = (0..=8)
            .map(|i| {
                let a = i as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                o - vec2(sx * a.cos(), sy * a.sin()) * rad
            })
            .collect();
        // Un triangle entre le coin et chaque petit segment de l'arc.
        let mut m = Mesh::default();
        m.colored_vertex(c, bg);
        arc.iter().for_each(|q| m.colored_vertex(*q, bg));
        (1..arc.len() as u32).for_each(|i| m.add_triangle(0, i, i + 1));
        p.add(m);
    }
}
