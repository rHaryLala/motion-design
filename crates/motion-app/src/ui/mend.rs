//! « Corriger avec une IA » : elle propose des corrections pour les mots mal entendus, et rien ne change avant qu'on
//! les ait relues.

use super::ai::{Go, Trip, steps};
use super::captions::clock;
use crate::app::{App, Dialog};
use crate::keys::say;
use crate::theme::*;
use eframe::egui::*;
use motion_core::captions::mend::{self, Fix, Phrase};

struct Row {
    fix: Fix,
    on: bool,
}

pub struct State {
    /// Les phrases telles qu'elles sont numérotées dans la demande.
    all: Vec<Phrase>,
    trip: Trip,
    /// Ce que l'IA propose.
    list: Option<Vec<Row>>,
    /// Celle qu'on fait entendre.
    playing: Option<usize>,
}

pub fn open(app: &mut App) {
    app.outside();
    app.play = None;
    app.mend = Some(State { all: app.doc.project.phrases(), trip: Trip::default(), list: None, playing: None });
    app.dialog = Dialog::Mend;
}

/// Le bouton de l'onglet « Sous-titres » et de l'onglet « Paroles ».
pub fn button(app: &mut App, ui: &mut Ui) {
    let b = ui.add_enabled(app.listening.is_none(), Button::new("Corriger avec une IA…").min_size(vec2(0.0, 28.0)));
    if b.on_hover_text("Elle retrouve les mots mal entendus. Tu relis chaque correction avant de l'appliquer.").clicked() {
        open(app);
    }
}

fn hush(app: &mut App) {
    if app.mend.as_mut().and_then(|s| s.playing.take()).is_some()
        && let Some(back) = app.play.take().and_then(|p| p.back)
    {
        app.seek(back);
    }
}

fn close(app: &mut App) {
    hush(app);
    app.mend = None;
    app.dialog = Dialog::None;
}

/// Lit la réponse de l'IA.
fn read(s: &mut State, given: &str) {
    match mend::answer(&s.all, given) {
        Ok(l) => s.list = Some(l.into_iter().map(|fix| Row { on: fix.doubt.is_none(), fix }).collect()),
        Err(e) => s.trip.wrong = Some(e),
    }
}

/// Applique ce qui est coché, en une seule étape d'annulation.
fn apply(app: &mut App) {
    hush(app);
    let Some(list) = app.mend.take().and_then(|s| s.list) else { return };
    let fixes: Vec<Fix> = list.into_iter().filter(|r| r.on).map(|r| r.fix).collect();
    app.dialog = Dialog::None;
    app.doc.commit();
    match app.doc.project.correct(&fixes) {
        0 => app.fail("Rien n'a changé : ces phrases ont été modifiées entre-temps."),
        1 => app.say(say("Une phrase corrigée. Ctrl+Z revient en arrière.")),
        n => app.say(say(&format!("{n} phrases corrigées. Ctrl+Z revient en arrière."))),
    }
    app.doc.commit();
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.mend.take().filter(|_| app.open) else {
        app.dialog = Dialog::None;
        return;
    };
    if app.play.is_none() {
        s.playing = None;
    }
    let (mut done, mut go, mut play) = (false, false, None);
    let high = (ctx.content_rect().height() - 270.0).clamp(150.0, 470.0);
    Modal::new(Id::unique("corriger")).frame(modal()).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.horizontal(|ui| {
            ui.label(strong("Corriger avec une IA", 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| done |= icon_button(ui, Icon::Close, "Fermer (Échap)").clicked());
        });
        let what = match &s.list {
            None => "L'IA comprend la phrase : elle retrouve les mots que Hetsika a mal entendus. Chaque mot reste calé sur la voix.",
            Some(l) if l.is_empty() => "",
            Some(_) => "Relis, et décoche ce qui n'est pas juste. En cas de doute, écoute.",
        };
        ui.add(Label::new(weak(what)).wrap());
        ui.add_space(6.0);
        ui.allocate_ui(vec2(ui.available_width(), high), |ui| {
            ui.set_min_height(high);
            match &mut s.list {
                None if s.all.is_empty() => _ = ui.label("Il n'y a pas encore de texte à corriger."),
                None => match steps(ui, &mut s.trip, "Copie les phrases de la vidéo. La demande pour l'IA est déjà écrite dedans.", "Reviens ici et colle sa réponse : tu verras chaque correction avant de l'appliquer.") {
                    Some(Go::Copy) => {
                        ui.ctx().copy_text(mend::question(&s.all));
                        s.trip = Trip { copied: true, wrong: None };
                    }
                    Some(Go::Paste(t)) => read(&mut s, &t),
                    None => {}
                },
                Some(l) if l.is_empty() => _ = ui.label("L'IA n'a rien trouvé à corriger."),
                Some(l) => {
                    ScrollArea::vertical().max_height(high).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 12.0);
                        for (i, r) in l.iter_mut().enumerate() {
                            if row(ui, r, s.playing == Some(i)) {
                                play = Some(i);
                            }
                        }
                    });
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some(l) = s.list.as_ref().filter(|l| !l.is_empty()) {
                let n = l.iter().filter(|r| r.on).count();
                let name = if n == 1 { "Appliquer la correction".into() } else { format!("Appliquer les {n} corrections") };
                go = ui.add_enabled_ui(n > 0, |ui| primary(ui, &name, 36.0)).inner.clicked();
            }
            if s.list.is_some() && ui.add(Button::new("Redemander").min_size(vec2(0.0, 36.0))).on_hover_text("Revenir aux trois étapes, pour coller une autre réponse").clicked() {
                (s.list, s.playing) = (None, None);
                app.play = None;
            }
            done |= ui.add(Button::new("Fermer").min_size(vec2(0.0, 36.0))).clicked();
        });
    });
    let now = s.playing;
    let spot = play.and_then(|i| s.list.as_ref()?.get(i)).map(|r| (r.fix.phrase.start, r.fix.phrase.end));
    app.mend = Some(s);
    if let (Some(i), Some((a, b))) = (play, spot) {
        hush(app);
        if now != Some(i) {
            app.preview_span((a - 0.1).max(0.0), b + 0.2);
            app.mend.iter_mut().for_each(|s| s.playing = Some(i));
        }
    }
    if go {
        apply(app);
    } else if done || ctx.input(|i| i.key_pressed(Key::Escape)) {
        close(app);
    }
}

/// Une correction : ce qui part est barré, ce qui arrive est en couleur. Vrai si on veut l'entendre.
fn row(ui: &mut Ui, r: &mut Row, playing: bool) -> bool {
    let mut hear = false;
    let wide = ui.available_width() - 20.0;
    Frame::new().fill(CARD).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.set_width(wide);
        let mut job = text::LayoutJob::default();
        job.wrap.max_width = wide;
        let font = FontId::proportional(14.0);
        let ink = if r.on { TEXT } else { WEAK };
        for (i, [a, b]) in r.fix.parts().into_iter().enumerate() {
            let gap = if i == 0 { 0.0 } else { 4.0 };
            if a == b {
                job.append(&a, gap, TextFormat::simple(font.clone(), ink));
                continue;
            }
            job.append(&a, gap, TextFormat { strikethrough: Stroke::new(1.5, REC), ..TextFormat::simple(font.clone(), WEAK) });
            job.append(&b, 4.0, TextFormat::simple(FontId::new(14.0, bold()), if r.on { LIME } else { WEAK }));
        }
        ui.add(Label::new(job).wrap());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            tick(ui, &mut r.on, "Corriger");
            hear = ui.add(Button::new(if playing { "Arrêter" } else { "Écouter" }).fill(HOVER).min_size(vec2(74.0, 26.0))).clicked();
            ui.label(weak(format!("à {}", clock(r.fix.phrase.start))).size(12.0));
            if let Some(d) = r.fix.doubt {
                ui.label(RichText::new(format!("À vérifier : {}", d.label())).color(Color32::from_rgb(0xFF, 0xB0, 0x4D)).size(12.0));
            }
        });
    });
    hear
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use motion_core::{Aspect, Project, captions::{Caption, Source}};

    fn track(p: &mut Project, rows: &[&str]) {
        let mut t = motion_core::captions::Track::new(p.width, p.height);
        for (i, s) in rows.iter().enumerate() {
            let (a, n) = (i as f64 * 2.0, s.split(' ').count());
            let said = (0..n).map(|k| [a + k as f64 * 0.2, a + k as f64 * 0.2 + 0.15]).collect();
            t.items.push(Caption { id: 900 + i as u64, text: s.to_string(), from: a, to: a + 1.8, of: None::<Source>, said, look: None, strong: None });
        }
        p.captions = Some(t);
    }

    fn texts(a: &App) -> Vec<String> {
        a.doc.project.subtitles().into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn nothing_changes_before_it_is_read_again() {
        let mut m = Monkey::new(11);
        let mut p = Project::fresh(Aspect::Wide);
        track(&mut p, &["Pourquoi tu entrants peur", "Tu es seul."]);
        m.app.start(p, None);
        open(&mut m.app);
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        // Une mauvaise réponse se dit, et on peut recoller.
        m.show(vec![Event::Paste("Désolé".into())], Modifiers::NONE);
        assert!(m.app.mend.as_ref().unwrap().trip.wrong.is_some());
        m.show(vec![Event::Paste("1 | Pourquoi as-tu encore peur ?\n2 | Tu n'es pas seul.".into())], Modifiers::NONE);
        (0..2).for_each(|_| m.show(vec![], Modifiers::NONE));
        let on: Vec<bool> = m.app.mend.as_ref().unwrap().list.as_ref().unwrap().iter().map(|r| r.on).collect();
        assert_eq!((on, texts(&m.app)[0].as_str()), (vec![true, false], "Pourquoi tu entrants peur"));
        apply(&mut m.app);
        (0..2).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.dialog == Dialog::None && m.app.mend.is_none());
        assert_eq!(texts(&m.app), ["Pourquoi as-tu encore peur ?", "Tu es seul."]);
        m.app.doc.undo();
        assert_eq!(texts(&m.app), ["Pourquoi tu entrants peur", "Tu es seul."]);
    }

    #[test]
    fn nothing_to_mend_is_said() {
        let mut m = Monkey::new(12);
        let mut p = Project::fresh(Aspect::Wide);
        track(&mut p, &["Tout va bien."]);
        m.app.start(p, None);
        open(&mut m.app);
        m.show(vec![Event::Paste("Rien à corriger".into())], Modifiers::NONE);
        (0..2).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert!(m.app.mend.as_ref().unwrap().list.as_ref().unwrap().is_empty());
        m.app.doc.project.captions = None;
        open(&mut m.app);
        (0..2).for_each(|_| m.show(vec![], Modifiers::NONE));
        close(&mut m.app);
        assert!(m.app.mend.is_none());
    }
}
