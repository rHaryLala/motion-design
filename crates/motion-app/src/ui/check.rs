//! « Vérifier avant de publier » : la liste de ce qui mérite un dernier regard. Rien n'est bloqué ; on va voir, on corrige
//! ou on ignore.

use crate::app::{App, Dialog};
use crate::theme::*;
use crate::ui::spell;
use eframe::egui::*;
use motion_core::Project;
use motion_core::check::{Family, Fault, Pace, Remark, check};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;

type Found = Result<Option<Vec<Remark>>, String>;

struct Job {
    pace: Arc<Pace>,
    get: Receiver<Found>,
    /// Le film tel qu'il est vérifié.
    of: Project,
}

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    found: Option<Vec<Remark>>,
    error: Option<String>,
    /// Le film tel qu'il était à la dernière vérification.
    of: Option<Project>,
    /// Remarque qu'on est allé voir : une barre permet de passer à la suivante sans rouvrir la liste.
    at: Option<usize>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.pace.cancel.store(true, Relaxed);
    }
}

impl State {
    fn poll(&mut self, ctx: &Context) {
        let Some(j) = &self.job else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        let got = match j.get.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("La vérification s'est arrêtée sur une erreur interne.".into()),
        };
        let mut j = self.job.take().unwrap();
        match got {
            Ok(found) => {
                self.found = found;
                self.of = Some(std::mem::replace(&mut j.of, Project::empty("", 16, 16)));
                self.error = None;
            }
            Err(e) => (self.found, self.error) = (None, Some(e)),
        }
        let n = self.found.as_ref().map_or(0, Vec::len);
        self.at = self.at.map(|i| i.min(n.saturating_sub(1))).filter(|_| n > 0);
    }
}

enum Go {
    See(usize),
    Mend(usize),
    Skip(usize),
    Learn(usize),
    List,
    Export,
    Close,
}

pub fn open(app: &mut App, ctx: &Context) {
    app.dialog = Dialog::Check;
    app.check.at = None;
    if app.check.of.as_ref() != Some(&app.doc.project) || app.check.found.is_none() {
        app.check.found = None;
        run(app, ctx);
    }
}

fn run(app: &mut App, ctx: &Context) {
    let pace = Arc::new(Pace::default());
    let (tx, get) = channel();
    let (p, pa, ctx) = (app.doc.project.clone(), pace.clone(), ctx.clone());
    let of = p.clone();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&p, &pa)));
        _ = tx.send(r.map_err(|_| "La vérification s'est arrêtée sur une erreur interne.".into()));
        ctx.request_repaint();
    });
    app.check.job = Some(Job { pace, get, of });
}

/// Suit la vérification en cours, et montre la barre quand on est allé voir une remarque.
pub fn poll(app: &mut App, ctx: &Context) {
    app.check.poll(ctx);
    if app.dialog != Dialog::None || !app.open {
        return;
    }
    let (Some(i), Some(all)) = (app.check.at, &app.check.found) else { return };
    let Some(r) = all.get(i) else { return };
    let mut go = None;
    let area = Area::new(Id::unique("remarque")).order(Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 58.0));
    area.show(ctx, |ui| {
        Frame::new().fill(CARD).stroke(Stroke::new(1.0, LIME)).corner_radius(10).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.add_enabled(i > 0, Button::new("‹")).on_hover_text("Remarque d'avant").clicked() {
                    go = Some(Go::See(i - 1));
                }
                ui.label(weak(format!("{} / {}", i + 1, all.len())));
                if ui.add_enabled(i + 1 < all.len(), Button::new("›")).on_hover_text("Remarque d'après").clicked() {
                    go = Some(Go::See(i + 1));
                }
                dot(ui, r.fault);
                ui.add(Label::new(tight(&r.text)).truncate().show_tooltip_when_elided(true));
            });
            ui.horizontal(|ui| {
                go = act(ui, r, i).or(go.take());
                if ui.button("Revenir à la liste").clicked() {
                    go = Some(Go::List);
                }
                if ui.button("Fermer").clicked() {
                    go = Some(Go::Close);
                }
            });
        });
    });
    follow(app, ctx, go);
}

/// Boutons d'une remarque.
fn act(ui: &mut Ui, r: &Remark, i: usize) -> Option<Go> {
    let mut go = None;
    if r.fix.is_some() && ui.button(RichText::new("Corriger").color(LIME)).on_hover_text("Annuler avec Ctrl+Z si ça ne te plaît pas").clicked() {
        go = Some(Go::Mend(i));
    }
    if word(r).is_some() && icon_button(ui, Icon::Plus, "Ce mot est juste : l'ajouter au dictionnaire").clicked() {
        go = Some(Go::Learn(i));
    }
    if icon_button(ui, Icon::Close, "Ignorer : ne plus le dire pour ce projet").clicked() {
        go = Some(Go::Skip(i));
    }
    go
}

fn follow(app: &mut App, ctx: &Context, go: Option<Go>) {
    let take = |app: &mut App, i: usize| app.check.found.as_mut().filter(|f| i < f.len()).map(|f| f.remove(i));
    match go {
        None => return,
        Some(Go::See(i)) => {
            let Some(r) = app.check.found.as_ref().and_then(|f| f.get(i)).cloned() else { return };
            app.dialog = Dialog::None;
            app.check.at = Some(i);
            app.seek(r.at);
            if let Some(id) = r.on {
                match app.doc.project.subtitles().into_iter().find(|s| s.id == id) {
                    Some(s) => app.doc.pick(&s),
                    None => app.doc.choose(Some(id)),
                }
            }
            return;
        }
        Some(Go::List) => return open(app, ctx),
        Some(Go::Export) => return app.open_export(),
        Some(Go::Close) => {
            app.check.at = None;
            app.check.job = None;
            app.dialog = Dialog::None;
            return;
        }
        Some(Go::Mend(i)) => {
            let Some(r) = take(app, i) else { return };
            app.outside();
            if r.fix.is_some_and(|f| app.doc.project.mend(&f)) {
                app.doc.commit();
                app.say("Corrigé. Ctrl+Z pour revenir en arrière.");
            } else {
                app.say("Ce calque a changé entre-temps : je revérifie.");
            }
        }
        Some(Go::Skip(i)) => {
            let Some(r) = take(app, i) else { return };
            app.doc.project.waived.push(r.key);
            app.doc.commit();
        }
        Some(Go::Learn(i)) => {
            let Some(r) = take(app, i) else { return };
            if let Some(w) = word(&r) {
                spell::learn(w);
            }
        }
    }
    // La liste reste à l'écran, et se refait derrière.
    let n = app.check.found.as_ref().map_or(0, Vec::len);
    app.check.at = app.check.at.map(|i| i.min(n.saturating_sub(1))).filter(|_| n > 0);
    run(app, ctx);
}

/// Plein : à régler avant de publier. Creux : à toi de voir.
fn dot(ui: &mut Ui, f: Fault) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
    if f.is_grave() {
        ui.painter().circle_filled(r.center(), 4.5, REC);
    } else {
        ui.painter().circle_stroke(r.center(), 4.0, Stroke::new(1.5, LIME));
    }
}

/// Le mot d'une remarque d'orthographe, s'il peut entrer au dictionnaire. « a partir » n'est pas un mot.
fn word(r: &Remark) -> Option<&str> {
    r.key.strip_prefix("mot ").filter(|w| r.fault == Fault::Spelling && w.chars().all(char::is_alphabetic))
}

/// Un guillemet ne se sépare jamais de son mot en fin de ligne.
fn tight(s: &str) -> String {
    s.replace("« ", "«\u{a0}").replace(" »", "\u{a0}»").replace(" :", "\u{a0}:").replace(" ?", "\u{a0}?")
}

fn clock(t: f64) -> String {
    format!("{}:{:02}", t as u64 / 60, t as u64 % 60)
}

pub fn show(app: &mut App, ctx: &Context) {
    let mut go = None;
    let r = Modal::new(Id::unique("verifier")).frame(modal()).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.label(strong("Vérifier avant de publier", 20.0));
        if let Some(e) = &app.check.error {
            ui.add(Label::new(RichText::new(e).color(REC)).wrap());
        }
        match &app.check.found {
            Some(all) => go = list(ui, all),
            None => running(ui, app.check.job.as_ref()),
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if app.check.found.is_some() && primary(ui, "Passer à l'export", 34.0).clicked() {
                go = Some(Go::Export);
            }
            if ui.add(Button::new(if app.check.found.is_some() { "Fermer" } else { "Annuler" }).min_size(vec2(70.0, 34.0))).clicked() {
                go = Some(Go::Close);
            }
            if app.check.found.is_some() && app.check.job.is_some() {
                ui.add(Spinner::new().size(16.0).color(LIME));
            }
        });
    });
    if go.is_none() && !r.any_popup_open && (r.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape))) {
        go = Some(Go::Close);
    }
    follow(app, ctx, go);
}

fn running(ui: &mut Ui, j: Option<&Job>) {
    let Some(j) = j else { return };
    ui.label("Je regarde toute la vidéo, du début à la fin…");
    let f = j.pace.done.load(Relaxed) as f32 / 1000.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().rect_filled(r, 6, ui.visuals().extreme_bg_color);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, r.height())), 6, LIME);
}

fn list(ui: &mut Ui, all: &[Remark]) -> Option<Go> {
    let mut go = None;
    ui.label(match all.len() {
        0 => "Rien à signaler : ta vidéo est prête.".to_string(),
        1 => "1 point à voir. Rien ne t'empêche d'exporter quand même.".into(),
        n => format!("{n} points à voir. Rien ne t'empêche d'exporter quand même."),
    });
    ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
        for (i, r) in all.iter().enumerate() {
            Frame::new().fill(CARD).corner_radius(8).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, r.fault);
                    ui.add_sized([34.0, 18.0], Label::new(weak(clock(r.at))));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Rangés de droite à gauche : le bouton « Voir » reste au même endroit d'une ligne à l'autre.
                        if ui.button("Voir").on_hover_text("Aller à ce moment de la vidéo").clicked() {
                            go = Some(Go::See(i));
                        }
                        go = act(ui, r, i).or(go.take());
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(tight(&r.text)).wrap()));
                    });
                });
            });
        }
    });
    let fine: Vec<&str> = Family::ALL.iter().filter(|(f, _)| !all.iter().any(|r| r.fault.family() == *f)).map(|f| f.1).collect();
    if !fine.is_empty() {
        ui.horizontal(|ui| {
            for name in fine {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                let c = r.center();
                let tick = vec![c + vec2(-5.0, 0.0), c + vec2(-1.5, 3.5), c + vec2(5.0, -4.0)];
                ui.painter().add(Shape::line(tick, Stroke::new(2.0, LIME)));
                ui.label(name);
                ui.add_space(8.0);
            }
        });
    }
    go
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use motion_core::{Kind, Layer, TextProps};
    use std::time::{Duration, Instant};

    fn wait(m: &mut Monkey) {
        let from = Instant::now();
        while m.app.check.job.is_some() {
            assert!(from.elapsed() < Duration::from_secs(90), "trop long");
            m.show(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    #[test]
    fn a_remark_is_seen_mended_undone_and_ignored() {
        let mut m = Monkey::new(8);
        let id = m.app.doc.project.new_id();
        let mut l = Layer::new(id, "Un evenement", Kind::Text(TextProps::new("Un evenement pour la rentrée", "Inter", 700, 60.0)), 1.0, 4.0);
        l.pos = motion_core::vec2(500.0, 500.0).into();
        m.app.doc.scene_mut().layers.push(l);
        m.app.doc.commit();
        let ctx = Context::default();
        let slip = |m: &Monkey| m.app.check.found.as_ref().unwrap().iter().position(|r| r.key == "mot evenement");
        let words = |m: &Monkey| m.app.doc.project.layer(id).unwrap().text().unwrap().text.clone();
        open(&mut m.app, &ctx);
        assert!(m.app.dialog == Dialog::Check);
        wait(&mut m);
        let i = slip(&m).expect("la faute n'est pas dite");
        follow(&mut m.app, &ctx, Some(Go::See(i)));
        assert!(m.app.dialog == Dialog::None && m.app.doc.sel == Some(id) && (1.0..4.0).contains(&m.app.time));
        follow(&mut m.app, &ctx, Some(Go::Mend(i)));
        assert_eq!(words(&m), "Un événement pour la rentrée");
        wait(&mut m);
        assert_eq!(slip(&m), None);
        // Annulée, la correction laisse revenir la remarque ; ignorée, elle ne revient plus.
        m.app.doc.undo();
        assert_eq!(words(&m), "Un evenement pour la rentrée");
        open(&mut m.app, &ctx);
        wait(&mut m);
        let i = slip(&m).unwrap();
        follow(&mut m.app, &ctx, Some(Go::Skip(i)));
        wait(&mut m);
        assert_eq!(slip(&m), None);
        assert_eq!(m.app.doc.project.waived, ["mot evenement"]);
    }
}
