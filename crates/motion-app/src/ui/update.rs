//! Les mises à jour, vues de l'interface : une ligne discrète qui dit où on en est, et un bouton quand la nouvelle
//! version n'attend plus qu'un redémarrage.

use crate::app::{App, Next, data_dir};
use crate::theme::*;
use eframe::egui::*;
use motion_update::{State as News, Updater, Version, restart};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Entre deux recherches, quand le logiciel reste ouvert.
const EVERY: Duration = Duration::from_secs(4 * 3600);
/// D'abord, laisser le logiciel s'ouvrir.
const FIRST: Duration = Duration::from_secs(4);

/// Ce logiciel est à relancer une fois sa fenêtre fermée, avec ce projet.
static AGAIN: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);

pub fn versions() -> Option<PathBuf> {
    Some(data_dir()?.join("versions"))
}

/// Présent quand on ne veut pas de recherche automatique.
fn off_file() -> Option<PathBuf> {
    Some(data_dir()?.join("maj-a-la-main"))
}

pub struct State {
    updater: Option<Updater>,
    auto: bool,
    next: Instant,
    /// Images déjà affichées, jusqu'à être sûr que cette version marche.
    shown: u8,
}

impl State {
    pub fn new(ctx: &Context) -> State {
        let ctx = ctx.clone();
        let auto = !off_file().is_some_and(|f| f.exists());
        State { updater: versions().map(|d| Updater::new(d, move || ctx.request_repaint())), auto, next: Instant::now() + FIRST, shown: 0 }
    }

    fn news(&self) -> News {
        self.updater.as_ref().map_or(News::Quiet, |u| u.state())
    }

    fn look(&mut self) {
        self.next = Instant::now() + EVERY;
        self.updater.iter().for_each(|u| u.look());
    }

    fn set_auto(&mut self, on: bool) {
        self.auto = on;
        if let Some(f) = off_file() {
            _ = if on { std::fs::remove_file(f) } else { std::fs::write(f, "") };
        }
    }
}

/// À chaque image : confirme que cette version marche, puis cherche la suivante de temps en temps.
pub fn tend(app: &mut App, ctx: &Context) {
    let s = &mut app.update;
    if s.shown < 3 {
        s.shown += 1;
        ctx.request_repaint();
        if s.shown == 3 && let Some(notes) = s.updater.as_ref().and_then(|u| u.settle()) {
            let notes = brief(&notes);
            app.say(format!("Hetsika est à jour : version {}.{}{notes}", Version::now(), if notes.is_empty() { "" } else { " " }));
        }
        return;
    }
    if s.auto {
        match s.next.checked_duration_since(Instant::now()) {
            Some(wait) => ctx.request_repaint_after(wait),
            None => s.look(),
        }
    }
}

/// Le début des nouveautés, sur une ligne.
fn brief(notes: &str) -> String {
    let line = notes.lines().filter(|l| !l.starts_with('#')).map(|l| l.trim().trim_start_matches(['-', '*', ' '])).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
    match line.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", line[..i].trim_end()),
        None => line,
    }
}

/// Où on en est, en quelques mots.
fn words(s: &News) -> String {
    let now = Version::now();
    match s {
        News::Quiet | News::Offline => format!("Version {now}"),
        News::Looking => "Recherche d'une mise à jour…".into(),
        News::UpToDate => format!("Version {now}, à jour"),
        News::Coming(v, part) => format!("Version {v} : {:.0} % téléchargés", part * 100.0),
        News::Ready(v, _) => format!("Version {v} prête"),
        News::Failed(_) => format!("Version {now}, mise à jour impossible"),
    }
}

/// Ce qu'il faut savoir de plus.
fn more(s: &News) -> String {
    match s {
        News::Offline => "Pas de connexion : la recherche reprendra plus tard. Tout le reste marche sans.".into(),
        News::Failed(e) => format!("Cette fois, ça n'a pas marché : {e}. Le logiciel réessaiera ; tu peux aussi installer la nouvelle version à la main."),
        News::Coming(..) => "Continue ton travail : rien ne change avant que tu redémarres.".into(),
        _ => "Chercher une mise à jour".into(),
    }
}

/// Le bouton « Redémarrer », seulement quand une version est prête.
pub fn button(app: &mut App, ui: &mut Ui) {
    let News::Ready(v, notes) = app.update.news() else { return };
    let b = Button::new(RichText::new("Redémarrer pour mettre à jour").color(LIME)).stroke(Stroke::new(1.0, LIME)).min_size(vec2(0.0, 28.0));
    let project = if app.open { " Ton projet se rouvrira tout seul, là où tu en es." } else { "" };
    let news = brief(&notes);
    let tip = format!("La version {v} est prête.{project}{}{news}", if news.is_empty() { "" } else { "\n\nNouveau : " });
    if ui.add(b).on_hover_text(tip).clicked() {
        if app.export.busy() {
            app.say("Un export est en cours : attends qu'il finisse, puis redémarre.");
        } else {
            app.leave(Next::Restart);
        }
    }
}

/// À l'accueil : le bouton, ou une ligne discrète sur laquelle cliquer pour chercher.
pub fn line(app: &mut App, ui: &mut Ui) {
    let news = app.update.news();
    if matches!(news, News::Ready(..)) {
        return button(app, ui);
    }
    let l = Label::new(weak(words(&news))).sense(Sense::click());
    if ui.add(l).on_hover_text(more(&news)).on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.update.look();
    }
}

/// Dans la fenêtre « ? » : tout ce qui concerne les mises à jour.
pub fn row(app: &mut App, ui: &mut Ui) {
    let news = app.update.news();
    ui.horizontal(|ui| {
        ui.label(words(&news));
        match news {
            News::Ready(..) => button(app, ui),
            News::Looking | News::Coming(..) => {}
            _ => {
                if ui.button("Chercher une mise à jour").clicked() {
                    app.update.look();
                }
            }
        }
        let mut auto = app.update.auto;
        if ui.checkbox(&mut auto, "Automatiquement").on_hover_text("La nouvelle version se télécharge pendant que tu travailles. Rien d'autre ne passe par Internet.").changed() {
            app.update.set_auto(auto);
        }
    });
    if matches!(news, News::Failed(_) | News::Offline) {
        ui.add(Label::new(weak(more(&news))).wrap());
    }
}

/// Demande à repartir une fois la fenêtre fermée.
pub fn again(project: Option<PathBuf>) {
    *AGAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(project);
}

/// La fenêtre est fermée : repart si on l'a demandé.
pub fn go() {
    let Some(project) = AGAIN.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if let Err(e) = restart(project.as_deref()) {
        eprintln!("{e}");
        let text = "La mise à jour est prête, mais le logiciel n'a pas pu se relancer seul. Ouvre-le comme d'habitude.";
        rfd::MessageDialog::new().set_title("Hetsika").set_description(text).show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_fit_on_one_line() {
        assert_eq!(brief("## Nouveau\n\n- Une chose\n* Une autre\n"), "Une chose · Une autre");
        assert_eq!(brief(""), "");
        let long = brief(&"é ".repeat(300));
        assert!(long.chars().count() <= 161 && long.ends_with('…'));
    }

    #[test]
    fn being_offline_is_no_alarm() {
        let now = Version::now();
        assert_eq!(words(&News::Offline), format!("Version {now}"));
        assert_eq!(words(&News::Coming(Version(1, 2, 0), 0.434)), "Version 1.2.0 : 43 % téléchargés");
    }
}
