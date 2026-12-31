//! Fenêtre d'export : réglages simples, progression, puis accès au fichier.

use crate::app::{App, Dialog, file_name};
use crate::engine::Engine;
use crate::theme::*;
use eframe::egui::*;
use motion_core::audio::Mix;
use motion_core::export::{CANCELLED, Format, Level, Progress, SIDES, Settings, run, snapshot};
use motion_core::Project;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Job {
    progress: Arc<Progress>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    since: Instant,
    path: PathBuf,
}

#[derive(Default)]
pub struct State {
    pub path: Option<PathBuf>,
    pub settings: Settings,
    /// Une seule image, celle qui est affichée.
    still: bool,
    job: Option<Job>,
    done: Option<Result<PathBuf, String>>,
}

impl State {
    /// Récupère le résultat d'un export terminé, même si la fenêtre est fermée.
    pub fn poll(&mut self, engine: &Engine, ctx: &Context) {
        let Some(j) = &self.job else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
        let r = j.result.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = r {
            self.done = match r {
                Ok(()) => Some(Ok(j.path.clone())),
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

fn default_path(p: &Project, png: bool) -> PathBuf {
    let dirs = directories::UserDirs::new();
    let dir = dirs
        .as_ref()
        .and_then(|d| if png { d.picture_dir() } else { d.video_dir() }.or(Some(d.home_dir())))
        .map_or(PathBuf::from("."), |d| d.to_path_buf());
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
}

fn settings(app: &mut App, ui: &mut Ui) {
    ui.label(strong("Exporter", 20.0));
    let e = &mut app.export;
    let was_png = e.png();
    let mut kind = match (e.png(), e.still) {
        (false, _) => 0,
        (_, false) => 1,
        _ => 2,
    };
    if segmented(ui, &mut kind, &[(0, "Vidéo MP4"), (1, "Suite d'images PNG"), (2, "Image affichée")]) {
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
        if !app.doc.scene().layers.iter().any(|l| l.visible && crate::track::fills(&app.doc.project, l)) {
            let s = "Il n'y a ni fond ni image en plein écran : une vidéo MP4 montrera le reste sur du noir. Choisis « Suite d'images PNG » pour garder la transparence.";
            ui.add(Label::new(RichText::new(s).color(LIME)).wrap());
        }
    }
    let png = e.png();
    let path = e.path.get_or_insert_with(|| default_path(&app.doc.project, png)).clone();
    ui.label(weak("Fichier"));
    ui.horizontal(|ui| {
        if ui.button("Changer…").clicked() {
            app.ask_export_path(path.clone(), png);
        }
        ui.add(Label::new(path.display().to_string()).truncate()).on_hover_text(path.display().to_string());
    });
    let (w, h) = app.export.settings.size(&app.doc.project);
    let info = if app.export.still {
        format!("{w} × {h} pixels")
    } else {
        let n = app.doc.project.frame_count(app.export.settings.fps);
        let sound = match (Mix::is_mute(&app.doc.project), png) {
            (true, _) => "sans son",
            (_, false) => "avec le son",
            _ => "son à part (son.wav)",
        };
        format!("{w} × {h} pixels, {:.1} s, {n} images, {sound}", app.doc.project.duration())
    };
    ui.label(weak(info));
    crate::ui::power::row(app, ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if primary(ui, "Lancer l'export", 34.0).clicked() {
            start(app, path, ui.ctx());
        }
        let tip = "Textes oubliés, fautes, son trop fort, images floues… un dernier regard sur toute la vidéo";
        if !app.export.still && ui.add(Button::new("Vérifier d'abord").min_size(vec2(120.0, 34.0))).on_hover_text(tip).clicked() {
            crate::ui::check::open(app, ui.ctx());
        }
        if ui.add(Button::new("Fermer").min_size(vec2(70.0, 34.0))).clicked() {
            app.dialog = Dialog::None;
        }
    });
}

fn start(app: &mut App, path: PathBuf, ctx: &Context) {
    let progress = Arc::new(Progress::default());
    let result = Arc::new(Mutex::new(None));
    let (p, s, t) = (app.doc.project.clone(), app.export.settings.clone(), app.time);
    let still = app.export.still;
    let (pr, re, pa, ctx) = (progress.clone(), result.clone(), path.clone(), ctx.clone());
    app.engine.pause(true);
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(d) = pa.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("Dossier inaccessible : {e}"))?;
            }
            match (still, s.format) {
                (true, _) => snapshot(&p, t, &s, &pa),
                // Une suite d'images va dans son propre dossier.
                (_, Format::Png) => run(&p, &s, &pa.with_extension(""), &pr),
                _ => run(&p, &s, &pa, &pr),
            }
        }));
        let r = r.unwrap_or_else(|_| Err("L'export s'est arrêté sur une erreur interne.".into()));
        *re.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        ctx.request_repaint();
    });
    app.export.job = Some(Job { progress, result, since: Instant::now(), path });
}

fn running(app: &mut App, ui: &mut Ui) {
    let j = app.export.job.as_ref().unwrap();
    let (done, total) = (j.progress.done.load(Relaxed), j.progress.total.load(Relaxed).max(1));
    let cutting = j.progress.cutting.load(Relaxed) as f32 / 1000.0;
    let f = if cutting > 0.0 { cutting } else { done as f32 / total as f32 };
    ui.label(strong(if cutting > 0.0 { "Détourage en cours" } else { "Export en cours" }, 20.0));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().rect_filled(r, 6, ui.visuals().extreme_bg_color);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, r.height())), 6, LIME);
    let s = j.since.elapsed().as_secs_f32();
    let eta = if done > 5 { left(s / f - s) } else { "préparation…".into() };
    ui.label(match cutting {
        c if c > 0.0 => format!("{:.0} %, l'export commence ensuite tout seul", c * 100.0),
        _ => format!("Image {done} sur {total}, {eta}"),
    });
    if ui.button("Annuler l'export").clicked() {
        j.progress.cancel.store(true, Relaxed);
    }
}

fn finished(app: &mut App, ui: &mut Ui) {
    let mut close = false;
    match app.export.done.as_ref().unwrap() {
        Ok(p) => {
            // Une suite d'images est rangée dans un dossier du même nom.
            let shown = if p.exists() { p.clone() } else { p.with_extension("") };
            ui.label(strong("C'est prêt", 20.0));
            ui.add(Label::new(shown.display().to_string()).wrap());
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
    fn an_existing_file_is_never_proposed() {
        let d = std::env::temp_dir().join(format!("motion-export-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_path(&d, "a", "mp4"), d.join("a.mp4"));
        std::fs::write(d.join("a.mp4"), "x").unwrap();
        assert_eq!(free_path(&d, "a", "mp4"), d.join("a (2).mp4"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
