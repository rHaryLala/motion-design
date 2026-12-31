//! « Mes modèles » : une partie d'un montage, ou un montage entier, gardée pour resservir dans d'autres projets. Chacun
//! est un fichier dans le dossier du logiciel, qu'on peut aussi donner à quelqu'un.

use crate::app::{App, Dialog, FileMsg, cover, data_dir, file_name, has_ext, look_of};
use crate::doc::{Doc, Drag};
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Aspect, Color, Fill, Kind, Layer, Project};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXT: &str = "hetsika";

pub struct Model {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    /// De quoi le montrer : sans ses sons, et avec de petites images.
    project: Arc<Project>,
    /// Le même dans les autres formats, au fur et à mesure qu'on les regarde.
    turned: Vec<(Aspect, Arc<Project>)>,
}

impl Model {
    pub fn shape(&mut self, a: Aspect) -> Arc<Project> {
        if self.project.aspect() == a {
            return self.project.clone();
        }
        if let Some(t) = self.turned.iter().find(|t| t.0 == a) {
            return t.1.clone();
        }
        let p = Arc::new(self.project.turned(a));
        self.turned.push((a, p.clone()));
        p
    }
}

/// Un modèle qui n'a pas encore de nom.
struct Asked {
    name: String,
    part: Project,
    light: Arc<Project>,
    /// Le montage entier, ou seulement ce qui était choisi.
    all: bool,
    /// Nom de sa vignette.
    key: String,
    /// Le champ prend la main une seule fois.
    fresh: bool,
}

#[derive(Default)]
pub struct State {
    pub list: Vec<Model>,
    seen: bool,
    next: u64,
    asked: Option<Asked>,
}

/// Où va un modèle qu'on vient de relire.
pub enum To {
    /// Dans le projet ouvert, à cet instant.
    Here(f64),
    /// Dans un nouveau projet de ce format.
    New(Aspect),
}

pub fn is_model(p: &Path) -> bool {
    has_ext(p, &[EXT])
}

pub fn dir() -> PathBuf {
    data_dir().unwrap_or_else(std::env::temp_dir).join("modeles")
}

fn stem(p: &Path) -> String {
    p.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned())
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_model(p)).collect();
    all.sort_by_key(|p| stem(p).to_lowercase());
    all
}

/// Le fichier de ce nom, que la casse soit la même ou non : Windows et macOS n'en font pas la différence.
fn named(dir: &Path, name: &str) -> Option<PathBuf> {
    let key = file_name(name).to_lowercase();
    files(dir).into_iter().find(|p| stem(p).to_lowercase() == key)
}

/// Un nom libre : « Invité », puis « Invité 2 ».
fn free(dir: &Path, name: &str) -> String {
    let name = file_name(name);
    let next = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name} {i}")));
    next.into_iter().find(|n| named(dir, n).is_none()).unwrap()
}

fn place(dir: &Path, name: &str) -> PathBuf {
    // `with_extension` couperait un nom qui contient un point.
    dir.join(format!("{}.{EXT}", file_name(name)))
}

/// Écrit un modèle, à la place de celui qui porte déjà ce nom. Rend de quoi le montrer.
fn write(dir: &Path, name: &str, mut p: Project) -> Result<(PathBuf, Project), String> {
    let bad = |e: std::io::Error| format!("Impossible de garder ce modèle : {e}");
    std::fs::create_dir_all(dir).map_err(bad)?;
    let (old, to) = (named(dir, name), place(dir, name));
    p.name = file_name(name);
    // À côté d'abord : une coupure ne détruit jamais l'ancien.
    let draft = dir.join(format!("{}.part", file_name(name)));
    std::fs::write(&draft, p.to_json()?).map_err(bad)?;
    std::fs::rename(&draft, &to).map_err(bad)?;
    // Sur Mac, « invité » et « INVITÉ » sont le même fichier, qui garde son ancien nom : on le renomme.
    match old.filter(|o| *o != to) {
        Some(old) if same_file(&old, &to) => _ = std::fs::rename(old, &to),
        Some(old) => _ = std::fs::remove_file(old),
        None => {}
    }
    Ok((to, to_show(p)))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Copie un modèle reçu, après l'avoir relu : un fichier abîmé n'entre pas dans la liste.
fn bring(dir: &Path, from: &Path) -> Result<(PathBuf, Project), String> {
    let p = Project::load(from).map_err(|e| format!("« {} » : {e}", stem(from)))?;
    // Le même, déjà là : rien à ajouter.
    let same = named(dir, &stem(from)).filter(|o| matches!((std::fs::read(o), std::fs::read(from)), (Ok(a), Ok(b)) if a == b));
    if let Some(same) = same {
        return Ok((same, to_show(p)));
    }
    let name = free(dir, &stem(from));
    write(dir, &name, p)
}

/// De quoi montrer un modèle. Sans rien qui remplisse l'image, il se voit sur un gris où le blanc et le noir se lisent.
fn to_show(p: Project) -> Project {
    let mut p = p.light();
    if !p.layers().any(|l| l.visible && crate::track::fills(&p, l)) {
        let mut l = Layer::new(p.new_id(), "Fond", Kind::Ground, 0.0, p.duration());
        (l.fill, l.track) = (Fill::solid(Color::hex(0x5C6675)), Some(0));
        let all = &mut p.scenes[0].layers;
        all.iter_mut().for_each(|l| l.track = l.track.map(|t| t.saturating_add(1)));
        all.insert(0, l);
    }
    p
}

impl State {
    fn put(&mut self, path: PathBuf, p: Project) {
        let name = stem(&path);
        self.list.retain(|m| m.path != path && m.name.to_lowercase() != name.to_lowercase());
        self.next += 1;
        let at = self.list.iter().position(|m| m.name.to_lowercase() > name.to_lowercase()).unwrap_or(self.list.len());
        self.list.insert(at, Model { id: self.next, path, name, project: Arc::new(p), turned: Vec::new() });
    }

    pub fn get(&self, id: u64) -> Option<&Model> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn shape(&mut self, id: u64, a: Aspect) -> Option<Arc<Project>> {
        self.list.iter_mut().find(|m| m.id == id).map(|m| m.shape(a))
    }
}

impl Doc {
    /// Pose un de ses modèles à l'instant `t`, au-dessus de tout ce qui s'y trouve. Rend l'instant où il finit.
    pub fn lay_own(&mut self, p: Project, t: f64) -> f64 {
        if self.bare() {
            self.project.grain = p.grain;
        }
        let ids = self.project.lay_own(p, t);
        self.sel = None;
        let end = self.span(&ids).map_or(t, |s| s.1);
        self.choose_many(ids);
        end
    }

    /// Tout ce que contient le montage : calques, sons et sous-titres.
    fn everything(&self) -> Vec<u64> {
        let p = &self.project;
        let layers = p.scenes[0].layers.iter().map(|l| l.id);
        let texts = p.captions.iter().flat_map(|t| t.items.iter().map(|c| c.id));
        layers.chain(p.sounds.iter().map(|s| s.id)).chain(texts).collect()
    }
}

impl App {
    /// Relit ses modèles, la première fois qu'on en a besoin.
    pub fn open_models(&mut self) {
        if std::mem::replace(&mut self.own.seen, true) {
            return;
        }
        self.in_background(|tx| {
            for f in files(&dir()) {
                _ = tx.send(match Project::load(&f) {
                    Ok(p) => FileMsg::Model(f, to_show(p), None),
                    Err(e) => FileMsg::Told(Err(format!("Modèle « {} » : {e}", stem(&f)))),
                });
            }
        });
    }

    /// Demande un nom pour ce qui est choisi, ou pour tout le montage. `over` : le modèle à remplacer.
    pub fn keep_model(&mut self, over: Option<String>) {
        if self.doc.inside() {
            return self.fail("Reviens d'abord à la vidéo : un modèle se garde depuis la timeline principale");
        }
        self.doc.commit();
        let chosen = self.doc.chosen();
        let all = !chosen.iter().any(|id| self.doc.project.layer(*id).is_some());
        let ids = if all { self.doc.everything() } else { chosen };
        let Some(part) = self.doc.project.part_of_film(&ids) else {
            return self.fail("Il n'y a encore rien à garder : pose d'abord un texte, une photo ou une forme");
        };
        let name = over.unwrap_or_else(|| {
            let words = part.layers().find_map(|l| match &l.kind {
                Kind::Text(t) => t.text.lines().next().map(String::from),
                Kind::Banner(b) => Some(b.name.clone()),
                _ => None,
            });
            let name = if all { self.doc.project.name.clone() } else { words.unwrap_or_default() };
            let short: String = name.trim().chars().take(40).collect();
            free(&dir(), if short.is_empty() { "Mon modèle" } else { &short })
        });
        let light = Arc::new(to_show(part.clone()));
        self.own.next += 1;
        self.own.asked = Some(Asked { name, part, light, all, key: format!("garder:{}", self.own.next), fresh: true });
        self.dialog = Dialog::Model;
    }

    pub(crate) fn model_kept(&mut self, path: PathBuf, light: Project, said: Option<&str>) {
        let name = stem(&path);
        self.own.put(path, light);
        if let Some(s) = said {
            self.say(s.replace("{}", &name));
        }
    }

    /// Relit un modèle entier, puis le pose.
    pub fn use_model(&mut self, id: u64, to: To) {
        let Some(m) = self.own.get(id) else { return };
        let path = m.path.clone();
        self.in_background(move |tx| {
            let p = Project::load(&path).map(|mut p| {
                p.name = stem(&path);
                p
            });
            _ = tx.send(FileMsg::Laid(p.map(Box::new), to));
        });
    }

    pub(crate) fn model_ready(&mut self, mut p: Project, to: To) {
        match to {
            To::New(a) => {
                let (w, h) = a.size();
                p.turn(w, h);
                self.start(p, None);
            }
            To::Here(_) if !self.open => {}
            To::Here(t) => {
                let t = t + self.outside();
                let first = self.doc.bare();
                let from = if first { 0.0 } else { t.max(0.0) };
                let to = self.doc.lay_own(p, from);
                self.doc.tidy();
                self.prepare_videos();
                self.seek(from + look_of(&self.doc.project, from, to));
                if !first {
                    self.preview_span(from, to);
                }
                if self.doc.project.lost_videos().is_empty() {
                    self.say("Posé sur les pistes. Change ses textes à droite ; ton modèle, lui, ne bouge pas.");
                } else {
                    self.dialog = Dialog::Lost;
                }
            }
        }
    }

    pub fn import_models(&mut self, list: Vec<PathBuf>) {
        self.open_models();
        self.in_background(move |tx| {
            for f in list {
                _ = tx.send(match bring(&dir(), &f) {
                    Ok((to, p)) => FileMsg::Model(to, p, Some("« {} » est dans « Mes modèles »")),
                    Err(e) => FileMsg::Told(Err(e)),
                });
            }
        });
    }

    pub fn ask_models(&mut self) {
        self.ask(|d, tx| {
            if let Some(list) = d.set_title("Ajouter des modèles reçus").add_filter("Modèle Hetsika", &[EXT]).pick_files() {
                _ = tx.send(FileMsg::Models(list));
            }
        });
    }

    fn share_model(&mut self, id: u64) {
        let Some(m) = self.own.get(id) else { return };
        let (from, name) = (m.path.clone(), format!("{}.{EXT}", m.name));
        let films = !m.project.videos.is_empty();
        self.ask(move |d, tx| {
            let Some(to) = d.set_title("Donner ce modèle").add_filter("Modèle Hetsika", &[EXT]).set_file_name(name).save_file() else { return };
            let to = if is_model(&to) { to } else { PathBuf::from(format!("{}.{EXT}", to.display())) };
            let r = if same_file(&from, &to) { Ok(0) } else { std::fs::copy(&from, &to) };
            _ = tx.send(FileMsg::Told(match r {
                Ok(_) if films => Ok("Fichier prêt. Sa vidéo n'est pas dedans : la personne mettra la sienne.".into()),
                Ok(_) => Ok("Fichier prêt : envoie-le. La personne le dépose dans son Hetsika.".into()),
                Err(e) => Err(format!("Copie impossible : {e}")),
            }));
        });
    }

    fn rename_model(&mut self, id: u64, name: &str) {
        let Some(m) = self.own.list.iter_mut().find(|m| m.id == id) else { return };
        let name = name.trim();
        if name.is_empty() || file_name(name) == m.name {
            return;
        }
        let to = place(m.path.parent().unwrap_or(Path::new("")), name);
        if named(to.parent().unwrap(), name).is_some_and(|o| o != m.path) {
            return self.fail("Un autre modèle porte déjà ce nom");
        }
        match std::fs::rename(&m.path, &to) {
            Ok(()) => {
                (m.name, m.path) = (stem(&to), to);
                self.own.list.sort_by_key(|m| m.name.to_lowercase());
            }
            Err(e) => self.fail(format!("Impossible de le renommer : {e}")),
        }
    }

    fn forget_model(&mut self, id: u64) {
        let Some(m) = self.own.get(id) else { return };
        match std::fs::remove_file(&m.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => self.fail(format!("Impossible de le supprimer : {e}")),
            _ => self.own.list.retain(|m| m.id != id),
        }
    }
}

/// Menu du clic droit sur un de ses modèles.
pub fn menu(app: &mut App, ui: &mut Ui, id: u64) {
    ui.set_min_width(230.0);
    let Some(now) = app.own.get(id).map(|m| m.name.clone()) else { return };
    let key = ui.scope_id().with(("nom", id));
    let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| now.clone());
    let r = ui.add(TextEdit::singleline(&mut name).desired_width(218.0));
    let done = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if ui.button("Renommer").clicked() || done {
        app.rename_model(id, &name);
        ui.data_mut(|d| d.remove::<String>(key));
        return ui.close();
    }
    ui.data_mut(|d| d.insert_temp(key, name));
    ui.separator();
    if app.open {
        let some = app.doc.chosen().iter().any(|id| app.doc.project.layer(*id).is_some());
        if ui.button(if some { "Remplacer par ce qui est choisi…" } else { "Remplacer par ce montage…" }).clicked() {
            app.keep_model(Some(now));
            ui.close();
        }
    }
    if ui.button("Partager…").on_hover_text("Un seul fichier à envoyer. La personne le dépose dans son Hetsika.").clicked() {
        app.share_model(id);
        ui.close();
    }
    let sure = ui.scope_id().with(("supprimer", id));
    let asked = ui.data(|d| d.get_temp(sure)).unwrap_or(false);
    let b = ui.button(if asked { "Oui, supprimer ce modèle" } else { "Supprimer…" });
    if b.on_hover_text("Tes projets ne changent pas").clicked() {
        if asked {
            app.forget_model(id);
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(sure, true));
    }
}

/// La fenêtre qui donne un nom au modèle.
pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut a) = app.own.asked.take() else {
        app.dialog = Dialog::None;
        return;
    };
    let (mut keep, mut close) = (false, false);
    let r = Modal::new(Id::unique("garder un modèle")).frame(modal()).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.label(strong("Garder comme modèle", 20.0));
        let (w, h) = (a.light.width as f32, a.light.height as f32);
        let k = (376.0 / w).min(200.0 / h);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), (h * k).round()), Sense::hover());
        let img = Rect::from_center_size(line.center(), vec2(w * k, h * k).round());
        checker(ui.painter(), img, 8.0);
        let wide = (img.width() * ui.pixels_per_point()) as u32;
        let key = format!("{}:{wide}", a.key);
        match app.thumbs.get(&app.engine, &key, || (a.light.clone(), cover(&a.light), wide)) {
            Some(t) => _ = ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE),
            None => ui.ctx().request_repaint_after(std::time::Duration::from_millis(60)),
        }
        ui.label(weak(if a.all { "Tout ton montage, avec ses sons." } else { "Ce que tu as choisi, avec ses bruitages." }));
        let e = ui.add(TextEdit::singleline(&mut a.name).hint_text("Nom du modèle").char_limit(60).desired_width(f32::INFINITY));
        if std::mem::take(&mut a.fresh) {
            e.request_focus();
        }
        let named_so = app.own.list.iter().any(|m| m.name.to_lowercase() == file_name(&a.name).to_lowercase());
        if named_so {
            ui.add(Label::new(RichText::new("Un modèle porte déjà ce nom : il sera remplacé.").color(LIME)).wrap());
        }
        if !a.part.videos.is_empty() {
            ui.add(Label::new(weak("Ta vidéo reste à sa place sur ton ordinateur : ne la déplace pas, le modèle va la chercher là.")).wrap());
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let ok = !a.name.trim().is_empty();
            let enter = ok && e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            keep = primary(ui, if named_so { "Remplacer" } else { "Garder" }, 34.0).clicked() && ok || enter;
            close = ui.add(Button::new("Annuler").min_size(vec2(80.0, 34.0))).clicked();
        });
    });
    if keep {
        app.dialog = Dialog::None;
        let (name, part) = (a.name.trim().to_string(), a.part);
        app.in_background(move |tx| {
            _ = tx.send(match write(&dir(), &name, part) {
                Ok((to, p)) => FileMsg::Model(to, p, Some("« {} » est dans « Mes modèles », pour tous tes projets")),
                Err(e) => FileMsg::Told(Err(e)),
            });
        });
    } else if close || !r.any_popup_open && (r.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape))) {
        app.dialog = Dialog::None;
    } else {
        app.own.asked = Some(a);
    }
}

/// Ce que contient un modèle, pour sa bulle d'aide.
pub fn about(app: &App, id: u64) -> String {
    let Some(m) = app.own.get(id) else { return String::new() };
    format!("{}\n{:.0} s. Clic droit pour le renommer, le remplacer ou le partager.", m.name, m.project.duration().max(1.0))
}

pub fn label(app: &App, d: Drag) -> Option<String> {
    let Drag::Model(id) = d else { return None };
    app.own.get(id).map(|m| m.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Element;
    use crate::monkey::Monkey;
    use std::time::{Duration, Instant};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hetsika-essai-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn some() -> Project {
        motion_core::templates::ALL[0].make(Aspect::Wide).unrolled()
    }

    fn until(m: &mut Monkey, what: &str, ok: impl Fn(&App) -> bool) {
        let from = Instant::now();
        while !ok(&m.app) {
            assert!(from.elapsed() < Duration::from_secs(60), "trop long : {what}");
            m.show(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_model_is_written_replaced_and_received() {
        let (d, other) = (folder("modeles"), folder("modeles-recus"));
        let (to, _) = write(&d, "Invité 1.5 / campus", some()).unwrap();
        assert_eq!(stem(&to), "Invité 1.5 - campus");
        // Le même nom, écrit autrement, prend sa place.
        write(&d, "INVITÉ 1.5 - campus", some()).unwrap();
        assert_eq!(files(&d).iter().map(|p| stem(p)).collect::<Vec<_>>(), ["INVITÉ 1.5 - campus"]);
        assert_eq!(free(&d, "invité 1.5 - campus"), "invité 1.5 - campus 2");
        // Reçu deux fois, il n'est là qu'une fois ; un autre du même nom se range à côté.
        let sent = other.join("Cadeau.hetsika");
        std::fs::copy(&files(&d)[0], &sent).unwrap();
        bring(&d, &sent).unwrap();
        std::fs::copy(d.join("Cadeau.hetsika"), &sent).unwrap();
        bring(&d, &sent).unwrap();
        assert_eq!(files(&d).len(), 2);
        let mut p = some();
        p.scenes[0].layers.pop();
        p.save(&sent).unwrap();
        bring(&d, &sent).unwrap();
        assert!(d.join("Cadeau 2.hetsika").exists() && files(&d).len() == 3);
        std::fs::write(&sent, "abîmé").unwrap();
        assert!(bring(&d, &sent).is_err() && files(&d).len() == 3);
    }

    #[test]
    fn kept_from_the_timeline_it_serves_in_another_project() {
        let mut m = Monkey::new(3);
        m.app.start(Project::fresh(Aspect::Wide), None);
        m.app.insert(Element::Title, None);
        let id = m.app.doc.sel.unwrap();
        m.app.insert(Element::Text, None);
        m.app.doc.choose(Some(id));
        m.app.keep_model(None);
        assert!(m.app.dialog == Dialog::Model);
        m.show(vec![], Modifiers::NONE);
        let a = m.app.own.asked.as_mut().unwrap();
        assert!(!a.all && a.part.scenes[0].layers.len() == 1);
        a.name = "Titre à moi".into();
        let part = m.app.own.asked.take().unwrap().part;
        m.app.dialog = Dialog::None;
        let (to, light) = write(&folder("modeles-timeline"), "Titre à moi", part).unwrap();
        m.app.model_kept(to, light, Some("{}"));
        let own = m.app.own.list.iter().find(|m| m.name == "Titre à moi").unwrap().id;
        // Dans un autre projet, d'un autre format.
        m.app.start(Project::fresh(Aspect::Tall), None);
        m.app.use_item(Drag::Model(own));
        until(&mut m, "posé", |a| !a.doc.bare());
        assert_eq!((m.app.doc.project.scenes[0].layers.len(), m.app.doc.project.height), (1, 1920));
        assert!(m.app.doc.sel.is_some());
        // Depuis l'accueil, il donne un nouveau projet.
        m.app.use_model(own, To::New(Aspect::Square));
        until(&mut m, "ouvert", |a| a.doc.aspect() == Aspect::Square);
        assert_eq!(m.app.doc.project.name, "Titre à moi");
        // Renommé, puis supprimé.
        m.app.rename_model(own, "Titre à nous");
        assert!(m.app.own.get(own).unwrap().path.ends_with("Titre à nous.hetsika") && m.app.own.get(own).unwrap().path.exists());
        let f = m.app.own.get(own).unwrap().path.clone();
        m.app.forget_model(own);
        assert!(m.app.own.get(own).is_none() && !f.exists());
    }

    #[test]
    fn with_nothing_chosen_the_whole_film_is_kept() {
        let mut m = Monkey::new(4);
        m.app.start(some(), None);
        m.app.doc.sel = None;
        m.app.keep_model(None);
        let a = m.app.own.asked.as_ref().unwrap();
        assert!(a.all && a.part.scenes[0].layers.len() == m.app.doc.project.scenes[0].layers.len());
        assert_eq!(a.part.sounds.len(), m.app.doc.project.sounds.len());
        // Rien à garder dans un projet vide.
        m.app.dialog = Dialog::None;
        m.app.own.asked = None;
        m.app.start(Project::fresh(Aspect::Wide), None);
        m.app.keep_model(None);
        assert!(m.app.dialog == Dialog::None);
    }
}
