//! Le projet s'enregistre tout seul : il a un fichier dès le premier changement, et ce fichier suit le travail.
//! Rien à demander en quittant, sauf si le disque refuse.

use crate::app::{App, Dialog, Next, data_dir, file_name, forget_recovery, recovery_file};
use crate::keys::say;
use crate::theme::*;
use crate::ui::export::{free_path, reveal};
use eframe::egui::{self, *};
use motion_core::Project;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Entre un changement et son enregistrement : un geste entier ne s'écrit qu'une fois.
const WAIT: Duration = Duration::from_secs(2);
/// Après un refus du disque.
const RETRY: Duration = Duration::from_secs(20);

/// Un enregistrement en cours, sur un autre fil.
struct Job {
    done: Receiver<Result<(), String>>,
    whole: Project,
    path: PathBuf,
    old: Option<PathBuf>,
    began: Instant,
}

pub struct State {
    /// Depuis quand quelque chose n'est pas enregistré.
    since: Option<Instant>,
    job: Option<Job>,
    /// Pas d'autre enregistrement avant.
    rest: Instant,
    trouble: Option<String>,
    /// Le nom du projet qui a donné son nom au fichier : renommer l'un renomme l'autre.
    named: Option<String>,
    /// Le projet tel qu'on l'a ouvert.
    first: Project,
}

impl State {
    pub fn new() -> State {
        State { since: None, job: None, rest: Instant::now(), trouble: None, named: None, first: Project::empty("", 1, 1) }
    }

    pub fn of(p: &Project, path: Option<&Path>) -> State {
        let named = path.filter(|f| ours(f, &p.name)).map(|_| p.name.clone());
        State { named, first: p.clone(), ..State::new() }
    }
}

/// Là où vont les projets, à côté des vidéos exportées. Un Mac demande une permission pour « Documents », pas ici.
pub fn folder() -> Option<PathBuf> {
    let ready = |d: PathBuf| std::fs::create_dir_all(&d).ok().map(|_| d);
    let own = || ready(data_dir()?.join("projets"));
    if cfg!(test) {
        return own();
    }
    let user = directories::UserDirs::new();
    let videos = user.as_ref().and_then(|u| u.video_dir().or(u.document_dir()));
    videos.and_then(|d| ready(d.join("Hetsika"))).or_else(own)
}

/// Vrai si ce fichier est rangé chez nous, sous le nom du projet : « Nom », ou « Nom (2) ».
fn ours(f: &Path, name: &str) -> bool {
    let stem = f.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let same = |d: &Path| folder().and_then(|o| o.canonicalize().ok()) == d.canonicalize().ok();
    let Some(rest) = stem.strip_prefix(&file_name(name)) else { return false };
    let twin = rest.strip_prefix(" (").and_then(|r| r.strip_suffix(')')).is_some_and(|n| n.parse::<u32>().is_ok());
    (rest.is_empty() || twin) && f.parent().is_some_and(same)
}

/// Écrit le projet, puis retire le fichier de son ancien nom.
fn write(p: &Project, path: &Path, old: Option<&Path>) -> Result<(), String> {
    let mut p = p.clone();
    p.drop_unused_assets();
    p.save(path)?;
    if let Some(o) = old.filter(|o| *o != path) {
        _ = std::fs::remove_file(o);
    }
    Ok(())
}

impl App {
    /// Le nom du projet a changé, et son fichier garde encore l'ancien.
    fn renamed(&self) -> bool {
        self.keep.named.as_ref().is_some_and(|n| file_name(n) != file_name(&self.doc.project.name))
    }

    /// Le fichier où écrire, et celui qu'il remplace.
    fn file_for(&self, rename: bool) -> Result<(PathBuf, Option<PathBuf>), String> {
        let name = file_name(&self.doc.project.name);
        match &self.doc.path {
            Some(p) if rename && self.renamed() => {
                Ok((free_path(p.parent().unwrap_or(Path::new("")), &name, "motion"), Some(p.clone())))
            }
            Some(p) => Ok((p.clone(), None)),
            None => Ok((free_path(&folder().ok_or("Aucun dossier où enregistrer le projet")?, &name, "motion"), None)),
        }
    }

    /// À chaque image : enregistre ce qui a changé, sans jamais faire attendre.
    pub(crate) fn keep_safe(&mut self) {
        self.hear_job(false);
        if self.keep.job.is_some() {
            return;
        }
        // Un nom en train de s'écrire n'est pas encore un nom de fichier.
        let typing = self.ctx.egui_wants_keyboard_input();
        if !self.doc.dirty() && (typing || !self.renamed()) {
            self.keep.since = None;
            return;
        }
        let since = *self.keep.since.get_or_insert_with(Instant::now);
        let left = WAIT.saturating_sub(since.elapsed()).max(self.keep.rest.saturating_duration_since(Instant::now()));
        if !left.is_zero() {
            return self.ctx.request_repaint_after(left);
        }
        if self.ctx.input(|i| i.pointer.any_down()) {
            return self.ctx.request_repaint_after(Duration::from_millis(200));
        }
        let (path, old) = match self.file_for(!typing) {
            Ok(p) => p,
            Err(e) => return self.refused(e),
        };
        let (tx, done) = channel();
        let whole = self.doc.full().into_owned();
        self.keep.job = Some(Job { done, whole: whole.clone(), path: path.clone(), old: old.clone(), began: Instant::now() });
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            _ = tx.send(write(&whole, &path, old.as_deref()));
            ctx.request_repaint();
        });
    }

    /// Prend le résultat de l'enregistrement en cours, en l'attendant si on le demande.
    fn hear_job(&mut self, wait: bool) {
        let Some(j) = &self.keep.job else { return };
        let r = if wait {
            j.done.recv().unwrap_or_else(|_| Err("Enregistrement interrompu".into()))
        } else {
            match j.done.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Enregistrement interrompu".into()),
            }
        };
        let Some(j) = self.keep.job.take() else { return };
        match r {
            Ok(()) => {
                // Un gros projet s'écrit moins souvent : le disque garde du temps pour le reste.
                self.keep.rest = Instant::now() + (j.began.elapsed() * 5).min(Duration::from_secs(30));
                self.wrote(j.path, j.old, j.whole);
            }
            Err(e) => self.refused(e),
        }
    }

    fn wrote(&mut self, path: PathBuf, old: Option<PathBuf>, whole: Project) {
        self.home.remember(&path, old.as_deref());
        if ours(&path, &whole.name) {
            self.keep.named = Some(whole.name.clone());
        } else if self.doc.path.as_ref() != Some(&path) {
            // Rangé ailleurs, sous un nom choisi : il le garde. Sinon, un nouveau nom était en train de s'écrire.
            self.keep.named = None;
        }
        (self.keep.since, self.keep.trouble) = (None, None);
        self.doc.mark_written(path, whole);
        forget_recovery();
    }

    /// Le disque refuse : on le dit une fois, on met une copie en lieu sûr, et on réessaie.
    fn refused(&mut self, e: String) {
        self.keep.rest = Instant::now() + RETRY;
        self.ctx.request_repaint_after(RETRY);
        if let Some(f) = recovery_file() {
            let p = self.doc.full().into_owned();
            std::thread::spawn(move || _ = p.save(&f));
        }
        if self.keep.trouble.replace(e.clone()).is_none() {
            self.fail(format!("Le projet ne s'enregistre plus. {e}. Clique sur « Pas enregistré », en haut, pour choisir un autre endroit."));
        }
    }

    /// Tout est dans le fichier avant de continuer. Faux si le disque refuse.
    pub(crate) fn write_now(&mut self) -> bool {
        self.hear_job(true);
        self.doc.commit();
        if !self.doc.dirty() && self.doc.path.is_some() && !self.renamed() {
            return true;
        }
        let whole = self.doc.full().into_owned();
        match self.file_for(true).and_then(|(p, old)| write(&whole, &p, old.as_deref()).map(|_| (p, old))) {
            Ok((p, old)) => {
                self.wrote(p, old, whole);
                true
            }
            Err(e) => {
                self.refused(e);
                false
            }
        }
    }

    /// Ctrl+S : tout de suite. `ask` : à un endroit choisi.
    pub fn save(&mut self, ask: bool) {
        if ask {
            let name = format!("{}.motion", file_name(&self.doc.project.name));
            self.ask_save(name, folder());
        } else if self.write_now() {
            self.say("Projet enregistré");
        }
    }

    pub(crate) fn save_to(&mut self, path: PathBuf) {
        self.hear_job(true);
        self.doc.commit();
        let whole = self.doc.full().into_owned();
        match write(&whole, &path, None) {
            Ok(()) => {
                self.wrote(path, None, whole);
                self.say("Projet enregistré");
                if let Some(n) = self.after_save.take() {
                    self.proceed(n);
                }
            }
            Err(e) => {
                self.after_save = None;
                self.fail(e);
            }
        }
    }

    /// Un autre projet prend la place : celui-ci finit de s'écrire.
    pub(crate) fn settle_keep(&mut self) {
        self.hear_job(true);
    }

    /// Quelque chose reste à écrire.
    pub(crate) fn unsettled(&self) -> bool {
        self.open && (self.doc.dirty() || self.renamed() || self.keep.job.is_some())
    }

    /// Quitte le document courant. Tout est enregistré avant ; on ne demande rien, sauf si le disque refuse.
    pub fn leave(&mut self, next: Next) {
        let safe = !self.unsettled() || self.write_now();
        // Un redémarrage rouvre le travail tel quel, même s'il n'a pas pu être enregistré.
        let kept = next == Next::Restart && self.open && self.set_aside().is_ok();
        if safe || kept {
            self.proceed(next);
        } else {
            self.dialog = Dialog::Unsaved(next);
        }
    }

    /// Le projet redevient ce qu'il était à l'ouverture. Cela s'annule comme le reste.
    fn back_to_first(&mut self) {
        self.outside();
        self.doc.commit();
        self.doc.project = self.keep.first.clone();
        self.doc.tidy();
        self.doc.commit();
        self.forget_seen();
        self.seek(self.time);
        self.say("Le projet est revenu comme à son ouverture. Annuler te rend ton travail.");
    }

    /// En haut : où en est l'enregistrement, et ce qu'on peut en faire.
    pub(crate) fn keep_button(&mut self, ui: &mut Ui) {
        let bad = self.keep.trouble.is_some();
        let (text, dot) = match () {
            _ if bad => ("Pas enregistré", REC),
            _ if self.unsettled() => ("Enregistrement…", LIME),
            _ if self.doc.path.is_none() => ("Nouveau projet", WEAK),
            _ => ("Enregistré", WEAK),
        };
        let color = if bad { TEXT } else { WEAK };
        // Toujours la même largeur : les boutons d'à côté ne bougent pas.
        let b = Button::new(RichText::new(format!("    {text}")).color(color)).min_size(vec2(138.0, 0.0));
        let (r, _) = egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| {
            ui.set_min_width(250.0);
            match (&self.keep.trouble, &self.doc.path) {
                (Some(e), _) => _ = ui.add(Label::new(RichText::new(e).color(REC).size(12.0)).wrap()),
                (None, Some(p)) => _ = ui.add(Label::new(weak(plain(p)).size(12.0)).wrap()),
                _ => _ = ui.add(Label::new(weak("Ce projet s'enregistrera tout seul dès ton premier changement.").size(12.0)).wrap()),
            }
            ui.separator();
            if ui.button("Enregistrer à un autre endroit…").clicked() {
                self.save(true);
                ui.close();
            }
            if ui.add_enabled(self.doc.path.is_some(), Button::new("Montrer le fichier")).clicked() {
                self.doc.path.iter().for_each(|p| reveal(p));
                ui.close();
            }
            let moved = *self.doc.full() != self.keep.first;
            if ui.add_enabled(moved, Button::new("Revenir à la version ouverte")).clicked() {
                self.back_to_first();
                ui.close();
            }
        });
        ui.painter().circle_filled(r.rect.left_center() + vec2(14.0, 0.0), 4.0, dot);
        r.on_hover_text(say("Ton projet s'enregistre tout seul. Ctrl+S le fait tout de suite."));
    }

    pub(crate) fn unsaved_dialog(&mut self, ctx: &Context, next: Next) {
        let why = self.keep.trouble.clone().unwrap_or_default();
        let mut act = 0;
        Modal::new(Id::unique("enregistrer")).frame(modal()).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(strong("Le projet n'a pas pu être enregistré", 17.0));
            ui.add(Label::new(RichText::new(why).color(REC)).wrap());
            ui.label(weak("Choisis un autre endroit, sinon tes derniers changements seront perdus."));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, "Choisir un endroit…", 30.0).clicked() {
                    act = 1;
                }
                if ui.button("Continuer sans enregistrer").clicked() {
                    act = 2;
                }
                if ui.button("Annuler").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    act = 3;
                }
            });
        });
        match act {
            1 => {
                self.dialog = Dialog::None;
                self.after_save = Some(next);
                self.save(true);
            }
            2 => self.proceed(next),
            3 => self.dialog = Dialog::None,
            _ => {}
        }
    }
}

/// Un chemin tel qu'on le lit : Windows en ajoute devant.
fn plain(p: &Path) -> String {
    p.display().to_string().trim_start_matches(r"\\?\").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Element;
    use crate::monkey::Monkey;
    use motion_core::Aspect;

    fn turn(m: &mut Monkey) {
        // Deux secondes plus tard, puis le temps d'écrire.
        m.show(vec![], Modifiers::NONE);
        let k = &mut m.app.keep;
        k.since = k.since.map(|s| s - WAIT);
        k.rest = Instant::now();
        m.show(vec![], Modifiers::NONE);
        m.app.settle_keep();
    }

    fn named(name: &str) -> Monkey {
        let mut m = Monkey::new(9);
        m.app.start(Project { name: name.into(), ..Project::fresh(Aspect::Wide) }, None);
        m
    }

    #[test]
    fn a_project_saves_itself_from_the_first_change() {
        let mut m = named("Essai seul");
        turn(&mut m);
        assert_eq!(m.app.doc.path, None, "rien n'a changé : pas de fichier");
        m.app.doc.insert(Element::Title, None, 0.0);
        turn(&mut m);
        let f = m.app.doc.path.clone().unwrap();
        assert!(f.ends_with("Essai seul.motion") && !m.app.unsettled());
        assert_eq!(Project::load(&f).unwrap().scenes, m.app.doc.project.scenes);

        // Le fichier prend le nouveau nom du projet, et l'ancien disparaît.
        m.app.doc.project.name = "Vœux 2027".into();
        turn(&mut m);
        let g = m.app.doc.path.clone().unwrap();
        assert!(g.ends_with("Vœux 2027.motion") && g.exists() && !f.exists());

        // Un autre projet du même nom ne prend pas sa place.
        let mut n = named("Vœux 2027");
        n.app.doc.insert(Element::Title, None, 0.0);
        assert!(n.app.write_now());
        assert!(n.app.doc.path.as_ref().unwrap().ends_with("Vœux 2027 (2).motion"));

        // En quittant, le dernier geste est gardé, sans question.
        m.app.doc.insert(Element::Title, None, 0.0);
        let work = m.app.doc.project.scenes.clone();
        m.app.leave(Next::Home);
        assert!(!m.app.open && m.app.dialog == Dialog::None);
        assert_eq!(Project::load(&g).unwrap().scenes, work);
    }

    #[test]
    fn a_name_saved_while_it_is_typed_still_reaches_the_file() {
        let mut m = named("Brouillon");
        m.app.doc.insert(Element::Title, None, 0.0);
        turn(&mut m);
        let f = m.app.doc.path.clone().unwrap();
        // On tape, et l'enregistrement tombe au milieu.
        m.app.focus_text = true;
        m.show(vec![], Modifiers::NONE);
        assert!(m.app.ctx.egui_wants_keyboard_input());
        m.app.doc.project.name = "Soirée".into();
        turn(&mut m);
        assert_eq!(m.app.doc.path, Some(f.clone()));
        // Fini de taper.
        m.app.ctx.memory_mut(|m| m.stop_text_input());
        turn(&mut m);
        assert!(m.app.doc.path.as_ref().unwrap().ends_with("Soirée.motion") && !f.exists());
    }

    #[test]
    fn what_changes_while_the_file_is_written_is_saved_next() {
        let mut m = named("Pendant");
        m.app.doc.insert(Element::Title, None, 0.0);
        let whole = m.app.doc.project.clone();
        m.app.doc.insert(Element::Title, None, 0.0);
        m.app.doc.mark_written("x.motion".into(), whole);
        assert!(m.app.doc.dirty());
    }

    #[test]
    fn a_file_put_elsewhere_keeps_its_place_and_its_name() {
        let d = std::env::temp_dir().join(format!("hetsika-ailleurs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut m = named("Ailleurs");
        m.app.save_to(d.join("Client.motion"));
        m.app.doc.project.name = "Autre nom".into();
        turn(&mut m);
        assert_eq!(m.app.doc.path, Some(d.join("Client.motion")));
        assert_eq!(Project::load(&d.join("Client.motion")).unwrap().name, "Autre nom");

        // Le disque refuse : on le dit, et on ne quitte pas sans demander.
        std::fs::remove_dir_all(&d).unwrap();
        m.app.doc.insert(Element::Title, None, 0.0);
        m.app.leave(Next::Home);
        assert!(m.app.open && m.app.dialog == Dialog::Unsaved(Next::Home) && m.app.keep.trouble.is_some());
    }

    #[test]
    fn the_opened_version_comes_back_and_that_can_be_undone() {
        let mut m = named("Retour");
        let first = m.app.doc.project.scenes.clone();
        m.app.doc.insert(Element::Title, None, 0.0);
        m.app.doc.commit();
        let work = m.app.doc.project.scenes.clone();
        m.app.back_to_first();
        assert_eq!(m.app.doc.project.scenes, first);
        m.app.doc.undo();
        assert_eq!(m.app.doc.project.scenes, work);
    }
}
