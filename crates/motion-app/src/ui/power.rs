//! La fenêtre « Calcul » : la carte graphique ou le processeur, au choix, et de quoi les comparer sur cet ordinateur.

use crate::app::{App, Dialog, data_dir};
use crate::theme::*;
use eframe::egui::*;
use motion_core::export;
use motion_core::gpu::{self, Card, Choice, State as Gpu};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

fn file() -> Option<PathBuf> {
    Some(data_dir()?.join("calcul"))
}

/// Présent pendant qu'on réveille la carte. S'il est encore là au démarrage, son pilote a emporté le logiciel.
fn alarm() -> Option<PathBuf> {
    Some(data_dir()?.join("carte-en-essai"))
}

fn written(c: &Choice) -> String {
    match c {
        Choice::Auto => "auto".into(),
        Choice::Cpu => "processeur".into(),
        Choice::Card(name) => format!("carte\n{name}"),
    }
}

fn read(s: &str) -> Choice {
    match s.split_once('\n') {
        Some(("carte", name)) if !name.trim().is_empty() => Choice::Card(name.trim().into()),
        _ if s.trim() == "processeur" => Choice::Cpu,
        _ => Choice::Auto,
    }
}

type Race = Result<(Duration, Duration), String>;

#[derive(Default)]
pub struct State {
    cards: Option<Vec<Card>>,
    looking: Option<Receiver<Vec<Card>>>,
    race: Option<Receiver<Race>>,
    result: Option<Race>,
    /// Le pilote a emporté le logiciel la dernière fois.
    fell: bool,
}

impl State {
    /// Reprend le choix de la dernière fois.
    pub fn start() -> State {
        let choice = file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(Choice::Auto, |s| read(&s));
        let fell = alarm().is_some_and(|f| f.exists());
        gpu::on_wake(|on| {
            if let Some(f) = alarm() {
                _ = if on { std::fs::write(f, "") } else { std::fs::remove_file(f) };
            }
        });
        if !cfg!(test) {
            gpu::choose(if fell { Choice::Cpu } else { choice });
        }
        State { fell, ..Default::default() }
    }

    fn choose(&mut self, c: Choice) {
        if let Some(f) = file() {
            _ = std::fs::write(f, written(&c));
        }
        if let Some(f) = alarm().filter(|_| self.fell) {
            _ = std::fs::remove_file(f);
        }
        self.fell = false;
        self.result = None;
        gpu::choose(c.clone());
        if c != Choice::Cpu {
            std::thread::spawn(gpu::wake);
        }
    }

    fn poll(&mut self) {
        if self.cards.is_none() && self.looking.is_none() {
            let (tx, rx) = channel();
            std::thread::spawn(move || tx.send(gpu::cards()));
            self.looking = Some(rx);
        }
        if let Some(c) = self.looking.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.cards, self.looking) = (Some(c), None);
        }
        let got = self.race.as_ref().map(|r| r.try_recv());
        match got {
            Some(Ok(r)) => (self.result, self.race) = (Some(r), None),
            Some(Err(TryRecvError::Disconnected)) => (self.result, self.race) = (Some(Err("L'essai s'est arrêté.".into())), None),
            _ => {}
        }
    }
}

/// Ce qui se passe en ce moment, en une phrase.
fn words(s: &Gpu, fell: bool) -> String {
    if fell {
        return "Le processeur calcule tout : la carte graphique a peut-être fermé le logiciel la dernière fois. Mets son pilote à jour, puis choisis-la à nouveau.".into();
    }
    match s {
        Gpu::On(c) => format!("En service : {}", c.name),
        Gpu::Asleep => "La carte graphique se prépare à la première image.".into(),
        Gpu::Waking => "La carte graphique se prépare…".into(),
        Gpu::Off => "Le processeur calcule tout.".into(),
        Gpu::Refused(why) => {
            let why: String = why.lines().next().unwrap_or_default().chars().take(160).collect();
            format!("Le processeur calcule tout. {why}")
        }
    }
}

/// Images par seconde, comme on les compte.
fn rate(d: Duration) -> String {
    let v = 1.0 / d.as_secs_f64().max(1e-4);
    if v < 10.0 { format!("{v:.1}").replace('.', ",") } else { format!("{v:.0}") }
}

fn verdict(own: Duration, cpu: Duration) -> String {
    let k = cpu.as_secs_f64() / own.as_secs_f64().max(1e-6);
    let times = |k: f64| format!("{k:.1}").replace('.', ",");
    match k {
        k if k > 1.1 => format!("La carte graphique est {} fois plus rapide.", times(k)),
        k if k < 0.9 => format!("Le processeur est {} fois plus rapide.", times(1.0 / k)),
        _ => "Les deux vont aussi vite.".into(),
    }
}

/// Une ligne qui dit qui calcule, et mène à la fenêtre.
pub fn row(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let now = match gpu::state() {
            Gpu::On(c) => c.name,
            Gpu::Asleep | Gpu::Waking => "Carte graphique".into(),
            _ => "Processeur".into(),
        };
        ui.label(weak("Calcul"));
        ui.label(now);
        if ui.button("Régler…").on_hover_text("Carte graphique ou processeur").clicked() {
            app.dialog = Dialog::Power(Box::new(std::mem::replace(&mut app.dialog, Dialog::None)));
        }
    });
}

pub fn show(app: &mut App, ctx: &Context) {
    app.power.poll();
    ctx.request_repaint_after(Duration::from_millis(150));
    let busy = app.export.busy();
    let r = Modal::new(Id::unique("calcul")).frame(modal()).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.label(strong("Calcul", 20.0));
        ui.add(Label::new(weak("Qui dessine l'aperçu et l'export. Les couleurs sont les mêmes dans tous les cas.")).wrap());
        let me = &mut app.power;
        let choice = gpu::choice();
        let cards = me.cards.clone().unwrap_or_default();
        let mut kind = match choice {
            _ if me.fell => 2,
            Choice::Auto => 0,
            Choice::Card(_) => 1,
            Choice::Cpu => 2,
        };
        let was = kind;
        ui.add_enabled_ui(!busy, |ui| {
            // Un second clic après une panne redonne sa chance à la carte.
            segmented(ui, &mut kind, &[(0, "Automatique"), (1, "Carte graphique"), (2, "Processeur seulement")]);
        });
        if kind != was {
            match (kind, cards.first()) {
                (1, Some(c)) => me.choose(Choice::Card(c.name.clone())),
                (1, None) => {}
                (0, _) => me.choose(Choice::Auto),
                _ => me.choose(Choice::Cpu),
            }
        }
        let tip = match kind {
            0 => "La carte graphique quand elle est plus rapide, sinon le processeur.",
            1 => "Toujours la carte graphique, tant qu'elle marche.",
            _ => "Pour garder la carte graphique libre, ou si son pilote pose problème.",
        };
        ui.add(Label::new(weak(tip)).wrap());
        if kind == 1 && cards.len() > 1 {
            for c in &cards {
                let on = choice == Choice::Card(c.name.clone());
                if ui.add_enabled(!busy, RadioButton::new(on, &*c.name)).clicked() && !on {
                    me.choose(Choice::Card(c.name.clone()));
                }
            }
        }
        ui.add(Label::new(words(&gpu::state(), me.fell)).wrap());
        if me.cards.as_ref().is_some_and(|c| c.is_empty()) {
            ui.add(Label::new(weak("Aucune carte graphique utilisable n'a été trouvée sur cet ordinateur. Si tu en as une, mets son pilote à jour.")).wrap());
        }
        if busy {
            ui.label(weak("Un export est en cours : le choix se change ensuite."));
        }
        ui.separator();
        let pick: Option<String> = match &choice {
            Choice::Card(name) => Some(name.clone()),
            _ => cards.first().map(|c| c.name.clone()),
        };
        if me.race.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Le même petit export en 4K, d'une façon puis de l'autre…");
            });
        } else if let Some(name) = pick {
            let b = Button::new("Comparer sur mon ordinateur");
            if ui.add_enabled(!busy, b).on_hover_text("Quelques secondes, sans rien enregistrer").clicked() {
                let (tx, rx) = channel();
                std::thread::spawn(move || tx.send(export::race(&name)));
                (me.race, me.result) = (Some(rx), None);
            }
        }
        match &me.result {
            Some(Ok((own, cpu))) => {
                ui.label(strong(verdict(*own, *cpu), 14.0));
                ui.label(format!("Carte graphique : {} images par seconde", rate(*own)));
                ui.label(format!("Processeur : {} images par seconde", rate(*cpu)));
                ui.add(Label::new(weak("Pour un export en 4K. Le résultat change selon ce que contient ta vidéo.")).wrap());
            }
            Some(Err(e)) => {
                ui.add(Label::new(RichText::new(format!("La carte graphique n'a pas fini l'essai. {e}")).color(REC)).wrap());
            }
            None => {}
        }
        ui.add_space(4.0);
        ui.button("Fermer").clicked()
    });
    if r.inner || r.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
        // On revient d'où l'on venait.
        if let Dialog::Power(back) = std::mem::replace(&mut app.dialog, Dialog::None) {
            app.dialog = *back;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_found_again() {
        for c in [Choice::Auto, Choice::Cpu, Choice::Card("NVIDIA GeForce RTX 3060".into())] {
            assert_eq!(read(&written(&c)), c);
        }
        assert_eq!(read("n'importe quoi"), Choice::Auto);
        assert_eq!(read("carte\n"), Choice::Auto);
    }

    #[test]
    fn the_verdict_names_the_fastest() {
        let ms = Duration::from_millis;
        assert_eq!(verdict(ms(100), ms(250)), "La carte graphique est 2,5 fois plus rapide.");
        assert_eq!(verdict(ms(300), ms(100)), "Le processeur est 3,0 fois plus rapide.");
        assert_eq!(verdict(ms(100), ms(105)), "Les deux vont aussi vite.");
        assert_eq!((rate(ms(250)), rate(ms(20))), ("4,0".into(), "50".into()));
    }
}
