//! Fenêtre d'export : réglages simples, progression, puis accès au fichier.

use crate::app::{App, Dialog, file_name};
use crate::engine::Engine;
use crate::theme::*;
use eframe::egui::*;
use motion_core::audio::Mix;
use motion_core::dress::Dress;
use motion_core::export::{CANCELLED, Format, Level, Progress, SIDES, Settings, run, snapshot};
use motion_core::{Aspect, Project};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Ce qui accompagne un short : sa couverture et le texte à coller.
pub struct Kit {
    pub bare: Arc<Project>,
    pub dress: Dress,
    pub title: String,
    /// L'image choisie. Rien : la meilleure.
    pub pose: Option<f64>,
    pub text: String,
}

impl Kit {
    pub fn write(&self, film: &Path, go: &dyn Fn() -> bool) -> Result<(), String> {
        let dir = film.parent().unwrap_or(Path::new(""));
        let stem = film.file_stem().unwrap_or_default().to_string_lossy();
        let t = self.pose.or_else(|| self.bare.poses(go).first().copied()).unwrap_or(0.0);
        if !go() {
            return Err(CANCELLED.into());
        }
        let cover = self.bare.cover(&self.dress, &self.title, t);
        snapshot(&cover, 0.0, &Settings { side: 1080, ..Settings::default() }, &free_path(dir, &format!("{stem} - couverture"), "jpg"))?;
        let note = free_path(dir, &format!("{stem} - texte"), "txt");
        std::fs::write(&note, &self.text).map_err(|e| format!("Écriture impossible ({}) : {e}", note.display()))
    }
}

/// Un short à exporter, et l'instant à montrer dans la liste.
pub type Short = (Arc<Project>, f64, Option<Kit>);

struct Job {
    /// Une par fichier, dans l'ordre où ils sont écrits.
    progress: Vec<Arc<Progress>>,
    /// Celui qu'on écrit.
    at: Arc<AtomicUsize>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    since: Instant,
    paths: Vec<PathBuf>,
}

/// Un format qu'on peut exporter, avec sa mise en page.
struct Choice {
    aspect: Aspect,
    on: bool,
    project: Arc<Project>,
    key: String,
    /// Pour un short : l'instant à montrer. Son projet donne son nom au fichier.
    short: Option<f64>,
    kit: Option<Arc<Kit>>,
}

static OPENED: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
pub struct Shapes(Vec<Choice>);

impl Shapes {
    /// Le montage dans ses trois formats. Celui où l'on travaille est seul choisi.
    pub fn of(p: &Project, now: Aspect) -> Shapes {
        let n = OPENED.fetch_add(1, Relaxed);
        Shapes([Aspect::Wide, Aspect::Tall, Aspect::Square].map(|a| Choice {
            aspect: a,
            on: a == now,
            project: Arc::new(if a == now { p.clone() } else { p.turned(a) }),
            key: format!("export:{n}:{a:?}"),
            short: None,
            kit: None,
        }).into())
    }

    /// Plusieurs shorts, chacun dans son fichier.
    fn shorts(list: Vec<Short>) -> Shapes {
        let n = OPENED.fetch_add(1, Relaxed);
        let one = |(i, (project, t, kit)): (usize, Short)| Choice { aspect: Aspect::Tall, on: true, project, key: format!("export:{n}:{i}"), short: Some(t), kit: kit.map(Arc::new) };
        Shapes(list.into_iter().enumerate().map(one).collect())
    }

    fn are_shorts(&self) -> bool {
        self.0.iter().any(|s| s.short.is_some())
    }

    /// Coche ces formats-là.
    pub fn pick(&mut self, forms: &[Aspect]) {
        if self.0.iter().any(|s| forms.contains(&s.aspect)) {
            self.0.iter_mut().for_each(|s| s.on = forms.contains(&s.aspect));
        }
    }

    pub fn picked(&self) -> Vec<Aspect> {
        self.chosen().map(|s| s.aspect).collect()
    }

    fn chosen(&self) -> impl Iterator<Item = &Choice> {
        self.0.iter().filter(|s| s.on)
    }
}

pub(super) fn short(a: Aspect) -> (&'static str, &'static str) {
    match a {
        Aspect::Wide => ("16:9", "YouTube, TV"),
        Aspect::Tall => ("9:16", "Reels, TikTok"),
        Aspect::Square => ("1:1", "Carré"),
    }
}

/// Les fichiers à écrire : un seul prend le nom choisi, plusieurs y ajoutent leur format.
fn files(path: &Path, shapes: &[Aspect]) -> Vec<PathBuf> {
    if shapes.len() == 1 {
        return vec![path.to_path_buf()];
    }
    let (dir, ext) = (path.parent().unwrap_or(Path::new("")), path.extension().unwrap_or_default().to_string_lossy());
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let tail = |a| match a {
        Aspect::Wide => "large 16-9",
        Aspect::Tall => "vertical 9-16",
        Aspect::Square => "carré 1-1",
    };
    shapes.iter().map(|a| free_path(dir, &format!("{stem} - {}", tail(*a)), &ext)).collect()
}

impl Shapes {
    /// Les fichiers à écrire, d'après l'endroit choisi.
    fn files(&self, path: &Path) -> Vec<PathBuf> {
        if !self.are_shorts() {
            return files(path, &self.picked());
        }
        let dir = path.parent().unwrap_or(Path::new(""));
        let ext = path.extension().unwrap_or_default().to_string_lossy();
        self.chosen().map(|s| free_path(dir, &file_name(&s.project.name), &ext)).collect()
    }
}

#[derive(Default)]
pub struct State {
    pub path: Option<PathBuf>,
    pub settings: Settings,
    /// Une seule image, celle qui est affichée.
    still: bool,
    pub shapes: Shapes,
    /// La taille choisie pour les vidéos ordinaires, pendant qu'on exporte des shorts.
    usual: Option<u32>,
    job: Option<Job>,
    done: Option<Result<Vec<PathBuf>, String>>,
}

impl State {
    /// Prépare l'export de plusieurs shorts, à la taille que gardent les réseaux.
    pub fn shorts(&mut self, list: Vec<Short>) {
        self.usual.get_or_insert(self.settings.side);
        self.settings.side = 1080;
        self.shapes = Shapes::shorts(list);
        self.path = None;
    }

    /// Récupère le résultat d'un export terminé, même si la fenêtre est fermée.
    pub fn poll(&mut self, engine: &Engine, ctx: &Context) {
        let Some(j) = &self.job else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
        let r = j.result.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = r {
            self.done = match r {
                Ok(()) => Some(Ok(j.paths.clone())),
                Err(e) if e == CANCELLED => None,
                Err(e) => Some(Err(e)),
            };
            self.job = None;
            engine.pause(false);
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn png(&self) -> bool {
        self.settings.format == Format::Png
    }
}

/// Premier nom libre : on n'écrase jamais un fichier sans que l'utilisateur l'ait choisi.
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    (1..)
        .map(|i| if i == 1 { format!("{name}.{ext}") } else { format!("{name} ({i}).{ext}") })
        .map(|n| dir.join(n))
        .find(|p| !p.exists() && !p.with_extension("").is_dir())
        .unwrap()
}

fn default_path(p: &Project, png: bool, shorts: bool) -> PathBuf {
    let dirs = directories::UserDirs::new();
    let dir = dirs
        .as_ref()
        .and_then(|d| if png { d.picture_dir() } else { d.video_dir() }.or(Some(d.home_dir())))
        .map_or(PathBuf::from("."), |d| d.to_path_buf());
    if shorts {
        // Ils vont ensemble dans un dossier au nom de la vidéo.
        return dir.join(file_name(&format!("{} - shorts", p.name))).join(if png { "shorts.png" } else { "shorts.mp4" });
    }
    free_path(&dir, &file_name(&p.name), if png { "png" } else { "mp4" })
}

pub fn reveal(p: &Path) {
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg("/select,").arg(p).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(p).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn()
    };
    drop(r);
}

fn left(s: f32) -> String {
    match s as u32 {
        0..=4 => "presque fini".into(),
        s @ 5..=90 => format!("encore {s} s environ"),
        s => format!("encore {} min environ", (s + 30) / 60),
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let r = Modal::new(Id::unique("export")).frame(modal()).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.spacing_mut().item_spacing.y = 9.0;
        if app.export.job.is_some() {
            running(app, ui);
        } else if app.export.done.is_some() {
            finished(app, ui);
        } else {
            settings(app, ui);
        }
    });
    let close = r.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape));
    if close && app.export.job.is_none() && !r.any_popup_open {
        app.dialog = Dialog::None;
        app.export.done = None;
    }
    leave(app);
}

/// La fenêtre vient peut-être de se fermer : remet tout comme avant.
pub(super) fn leave(app: &mut App) {
    if app.dialog != Dialog::Export && !matches!(app.dialog, Dialog::Power(_)) {
        let e = &mut app.export;
        if e.shapes.are_shorts() {
            e.path = None;
            // Retour à la liste : il y en a peut-être d'autres à prendre.
            if app.dialog == Dialog::None && app.shorts.is_some() {
                app.dialog = Dialog::Shorts;
            }
        }
        if let Some(side) = e.usual.take() {
            e.settings.side = side;
        }
        e.shapes = Shapes::default();
    }
}

fn settings(app: &mut App, ui: &mut Ui) {
    ui.label(strong("Exporter", 20.0));
    shapes(app, ui);
    let e = &mut app.export;
    let was_png = e.png();
    let shorts = e.shapes.are_shorts();
    e.still &= !shorts;
    let mut kind = match (e.png(), e.still) {
        (false, _) => 0,
        (_, false) => 1,
        _ => 2,
    };
    let kinds = [(0, "Vidéo MP4"), (1, "Suite d'images PNG"), (2, "Image affichée")];
    if segmented(ui, &mut kind, &kinds[..if shorts { 2 } else { 3 }]) {
        e.settings.format = if kind == 0 { Format::Mp4 } else { Format::Png };
        e.still = kind == 2;
    }
    if was_png != e.png() {
        e.path = None;
    }
    ui.label(weak("Taille"));
    let names = SIDES.map(|(s, n)| (s, n.split(" (").next().unwrap()));
    segmented(ui, &mut e.settings.side, &names);
    if !e.still {
        ui.label(weak("Images par seconde"));
        segmented(ui, &mut e.settings.fps, &[(24, "24"), (25, "25"), (30, "30"), (50, "50"), (60, "60")]);
    }
    if e.png() {
        switch(ui, "Fond transparent", &mut e.settings.transparent);
    } else {
        ui.label(weak("Qualité"));
        let l = Level::ALL.map(|(l, n)| (l, n));
        segmented(ui, &mut e.settings.level, &l);
        if !shorts && !app.doc.scene().layers.iter().any(|l| l.visible && crate::track::fills(&app.doc.project, l)) {
            let s = "Il n'y a ni fond ni image en plein écran : une vidéo MP4 montrera le reste sur du noir. Choisis « Suite d'images PNG » pour garder la transparence.";
            ui.add(Label::new(RichText::new(s).color(LIME)).wrap());
        }
    }
    let png = e.png();
    let path = e.path.get_or_insert_with(|| default_path(&app.doc.project, png, shorts)).clone();
    let picked: Vec<Aspect> = app.export.shapes.picked();
    let many = picked.len() > 1 || shorts;
    ui.label(weak(if many { "Fichiers" } else { "Fichier" }));
    ui.horizontal(|ui| {
        if ui.button("Changer…").clicked() {
            app.ask_export_path(path.clone(), png);
        }
        let list = app.export.shapes.files(&path);
        let tip = list.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        let text = if many { format!("{} fichier{} dans {}", list.len(), if list.len() > 1 { "s" } else { "" }, path.parent().unwrap_or(&path).display()) } else { tip.clone() };
        ui.add(Label::new(text).truncate()).on_hover_text(tip);
    });
    let mut sizes: Vec<String> = app.export.shapes.chosen().map(|s| app.export.settings.size(&s.project)).map(|(w, h)| format!("{w} × {h}")).collect();
    sizes.dedup();
    let size = sizes.join(", ");
    let info = if shorts {
        let long: f64 = app.export.shapes.chosen().map(|s| s.project.duration()).sum();
        let kit = if app.export.shapes.chosen().any(|s| s.kit.is_some()) { ", avec couverture et texte à coller" } else { "" };
        format!("{size} pixels, {} en tout{kit}", crate::words::span(long))
    } else if app.export.still {
        format!("{size} pixels")
    } else {
        let n = app.doc.project.frame_count(app.export.settings.fps);
        let sound = match (Mix::is_mute(&app.doc.project), png) {
            (true, _) => "sans son",
            (_, false) => "avec le son",
            _ => "son à part (son.wav)",
        };
        format!("{size} pixels, {:.1} s, {n} images, {sound}", app.doc.project.duration())
    };
    ui.label(weak(info));
    crate::ui::power::row(app, ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let name = if shorts && picked.len() > 1 {
            format!("Exporter les {} shorts", picked.len())
        } else if many && !shorts {
            format!("Exporter les {} formats", picked.len())
        } else { "Lancer l'export".into() };
        if primary(ui, &name, 34.0).clicked() {
            start(app, &path, ui.ctx());
        }
        let tip = "Textes oubliés, fautes, son trop fort, images floues… un dernier regard sur toute la vidéo";
        if !app.export.still && !shorts && ui.add(Button::new("Vérifier d'abord").min_size(vec2(120.0, 34.0))).on_hover_text(tip).clicked() {
            crate::ui::check::open(app, ui.ctx(), picked.clone());
        }
        if ui.add(Button::new("Fermer").min_size(vec2(70.0, 34.0))).clicked() {
            app.dialog = Dialog::None;
        }
    });
}

/// Le montage dans ses trois formats, côte à côte. On coche ceux qu'on veut.
fn shapes(app: &mut App, ui: &mut Ui) {
    ui.label(weak(if app.export.shapes.are_shorts() { "Shorts à exporter" } else { "Formats à exporter" }));
    const HIGH: f32 = 128.0;
    let total: f32 = app.export.shapes.0.iter().map(|s| s.project.width as f32 / s.project.height as f32).sum();
    let gap = 12.0;
    let count = app.export.shapes.0.len().max(1) as f32;
    let high = ((ui.available_width() - gap * (count - 1.0) - 1.0) / total.max(0.1)).min(HIGH).floor();
    let only = app.export.shapes.chosen().count() == 1;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for i in 0..app.export.shapes.0.len() {
            let s = &app.export.shapes.0[i];
            let (a, on, key, p) = (s.aspect, s.on, s.key.clone(), s.project.clone());
            let size = vec2((high * p.width as f32 / p.height as f32).round(), high);
            let (r, resp) = ui.allocate_exact_size(vec2(size.x, high + 38.0), Sense::click());
            let img = Rect::from_min_size(r.min, size);
            let wide = (size.x * ui.pixels_per_point()).round() as u32;
            let time = s.short.unwrap_or(app.time);
            ui.painter().rect_filled(img, 6, Color32::BLACK);
            match app.thumbs.get(&app.engine, &format!("{key}:{wide}"), || (p, time, wide)) {
                Some(t) => {
                    let shade = if on { Color32::WHITE } else { Color32::from_gray(120) };
                    ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), shade);
                }
                None => ui.ctx().request_repaint_after(std::time::Duration::from_millis(60)),
            }
            if on || resp.hovered() {
                ui.painter().rect_stroke(img, 6, Stroke::new(2.0, if on { LIME } else { LINE }), StrokeKind::Outside);
            }
            let number = (i + 1).to_string();
            let (name, note) = if s.short.is_some() { (number.as_str(), "") } else { short(a) };
            let mark = Rect::from_min_size(pos2(img.left(), img.bottom() + 9.0), Vec2::splat(15.0));
            if on {
                ui.painter().rect_filled(mark, 4, LIME);
                let c = mark.center();
                let tick = vec![c + vec2(-4.0, 0.5), c + vec2(-1.0, 3.5), c + vec2(4.0, -3.0)];
                ui.painter().add(Shape::line(tick, Stroke::new(2.0, BG)));
            } else {
                ui.painter().rect_stroke(mark, 4, Stroke::new(1.5, WEAK), StrokeKind::Inside);
            }
            let x = mark.right() + 6.0;
            ui.painter().text(pos2(x, mark.center().y), Align2::LEFT_CENTER, name, FontId::new(13.0, bold()), TEXT);
            ui.painter().text(pos2(img.left(), mark.bottom() + 9.0), Align2::LEFT_CENTER, note, FontId::proportional(11.0), WEAK);
            resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("{name} {note}")));
            // Il en reste toujours un.
            if resp.clicked() && !(on && only) {
                app.export.shapes.0[i].on = !on;
            }
        }
    });
}

fn start(app: &mut App, path: &Path, ctx: &Context) {
    let paths = app.export.shapes.files(path);
    let progress: Vec<Arc<Progress>> = paths.iter().map(|_| Arc::default()).collect();
    let at = Arc::new(AtomicUsize::new(0));
    let work: Vec<_> = app.export.shapes.chosen().map(|s| (s.project.clone(), s.kit.clone())).zip(paths.clone()).zip(progress.clone()).collect();
    let result = Arc::new(Mutex::new(None));
    let (s, t) = (app.export.settings.clone(), app.time);
    let still = app.export.still;
    let (now, re, ctx) = (at.clone(), result.clone(), ctx.clone());
    app.engine.pause(true);
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for (i, (((p, kit), pa), pr)) in work.iter().enumerate() {
                now.store(i, Relaxed);
                if pr.cancel.load(Relaxed) {
                    return Err(CANCELLED.into());
                }
                if let Some(d) = pa.parent() {
                    std::fs::create_dir_all(d).map_err(|e| format!("Dossier inaccessible : {e}"))?;
                }
                match (still, s.format) {
                    (true, _) => snapshot(p, t, &s, pa),
                    // Une suite d'images va dans son propre dossier.
                    (_, Format::Png) => run(p, &s, &pa.with_extension(""), pr),
                    _ => run(p, &s, pa, pr),
                }?;
                if let Some(k) = kit {
                    k.write(pa, &|| !pr.cancel.load(Relaxed))?;
                }
            }
            Ok(())
        }));
        let r = r.unwrap_or_else(|_| Err("L'export s'est arrêté sur une erreur interne.".into()));
        *re.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        ctx.request_repaint();
    });
    app.export.job = Some(Job { progress, at, result, since: Instant::now(), paths });
}

fn running(app: &mut App, ui: &mut Ui) {
    let j = app.export.job.as_ref().unwrap();
    let (at, count) = (j.at.load(Relaxed).min(j.progress.len() - 1), j.progress.len());
    let now = &j.progress[at];
    let (done, total) = (now.done.load(Relaxed), now.total.load(Relaxed).max(1));
    let cutting = now.cutting.load(Relaxed) as f32 / 1000.0;
    let f = if cutting > 0.0 { cutting } else { (at as f32 + done as f32 / total as f32) / count as f32 };
    ui.label(strong(if cutting > 0.0 { "Préparation des images" } else { "Export en cours" }, 20.0));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().rect_filled(r, 6, ui.visuals().extreme_bg_color);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, r.height())), 6, LIME);
    let s = j.since.elapsed().as_secs_f32();
    if count > 1 {
        let name = j.paths[at].file_name().unwrap_or_default().to_string_lossy().into_owned();
        ui.add(Label::new(format!("Fichier {} sur {count} : {name}", at + 1)).truncate());
    }
    let eta = if done > 5 || at > 0 { left(s / f - s) } else { "préparation…".into() };
    ui.label(match cutting {
        c if c > 0.0 => format!("{:.0} %, l'export commence ensuite tout seul", c * 100.0),
        _ => format!("Image {done} sur {total}, {eta}"),
    });
    if ui.button("Annuler l'export").clicked() {
        j.progress.iter().for_each(|p| p.cancel.store(true, Relaxed));
    }
}

fn finished(app: &mut App, ui: &mut Ui) {
    let mut close = false;
    match app.export.done.as_ref().unwrap() {
        Ok(list) => {
            // Une suite d'images est rangée dans un dossier du même nom.
            let all: Vec<PathBuf> = list.iter().map(|p| if p.exists() { p.clone() } else { p.with_extension("") }).collect();
            let shown = all[0].clone();
            let title = match (all.len(), app.export.still) {
                (1, _) => "C'est prêt".into(),
                (n, true) => format!("Tes {n} images sont prêtes"),
                (n, _) => format!("Tes {n} vidéos sont prêtes"),
            };
            ui.label(strong(title, 20.0));
            for p in &all {
                ui.add(Label::new(p.display().to_string()).wrap());
            }
            if app.export.shapes.chosen().any(|s| s.kit.is_some()) {
                ui.label(weak("À côté de chaque vidéo : sa couverture et le texte à coller."));
            }
            ui.horizontal(|ui| {
                if primary(ui, "Ouvrir le dossier", 34.0).clicked() {
                    reveal(&shown);
                }
                close = ui.add(Button::new("Fermer").min_size(vec2(70.0, 34.0))).clicked();
            });
        }
        Err(e) => {
            ui.label(strong("L'export n'a pas abouti", 20.0));
            ui.add(Label::new(RichText::new(e).color(REC)).wrap());
            close = ui.button("Revenir aux réglages").clicked();
            if close {
                app.export.done = None;
                return;
            }
        }
    }
    if close {
        app.export.done = None;
        // Le prochain export prendra un nouveau nom au lieu d'écraser celui-ci.
        app.export.path = None;
        app.dialog = Dialog::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_shapes_have_their_own_names() {
        let p = Path::new("/nulle-part/Culte.mp4");
        assert_eq!(files(p, &[Aspect::Tall]), [p]);
        let all = files(p, &[Aspect::Wide, Aspect::Tall, Aspect::Square]);
        assert_eq!(all, ["Culte - large 16-9.mp4", "Culte - vertical 9-16.mp4", "Culte - carré 1-1.mp4"].map(|n| Path::new("/nulle-part").join(n)));
    }

    #[test]
    fn the_three_shapes_are_written_in_one_go() {
        use crate::monkey::Monkey;
        let mut m = Monkey::new(8);
        let l = m.app.doc.project.scenes[0].layers.first().cloned();
        let mut p = Project::fresh(Aspect::Wide);
        p.scenes[0].layers.extend(l);
        m.app.start(p, None);
        let d = std::env::temp_dir().join(format!("motion-formats-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        m.app.open_export();
        m.app.doc.project.scenes[0].duration = 0.4;
        let e = &mut m.app.export;
        e.shapes = Shapes::of(&m.app.doc.project, Aspect::Wide);
        assert_eq!(e.shapes.chosen().count(), 1);
        e.shapes.0.iter_mut().for_each(|s| s.on = true);
        e.settings.side = 360;
        let ctx = Context::default();
        start(&mut m.app, &d.join("a.mp4"), &ctx);
        let from = Instant::now();
        while m.app.export.busy() {
            assert!(from.elapsed().as_secs() < 90, "trop long");
            m.app.export.poll(&m.app.engine, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let made = m.app.export.done.take().unwrap().unwrap();
        assert_eq!(made.len(), 3);
        assert!(made.iter().all(|p| p.metadata().unwrap().len() > 500));
        // Le montage lui-même n'a pas bougé.
        assert_eq!(m.app.doc.aspect(), Aspect::Wide);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_existing_file_is_never_proposed() {
        let d = std::env::temp_dir().join(format!("motion-export-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_path(&d, "a", "mp4"), d.join("a.mp4"));
        std::fs::write(d.join("a.mp4"), "x").unwrap();
        assert_eq!(free_path(&d, "a", "mp4"), d.join("a (2).mp4"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
