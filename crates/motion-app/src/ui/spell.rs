//! Le correcteur dans les champs de texte : le mot douteux est souligné, et ce qu'on a sans doute voulu écrire
//! attend dessous, à un clic. Rien ne change tout seul.

use crate::app::data_dir;
use crate::theme::*;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::*;
use motion_core::spell::{self, Slip};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// On attend que la personne ait fini son mot.
const PAUSE: Duration = Duration::from_millis(700);

fn file() -> Option<PathBuf> {
    Some(data_dir()?.join("mots"))
}

/// Relit les mots ajoutés par la personne et ouvre les dictionnaires, sans faire attendre l'écran.
pub fn start() {
    std::thread::spawn(|| {
        if let Some(s) = file().and_then(|f| std::fs::read_to_string(f).ok()) {
            spell::learn(s.lines().filter(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()));
        }
        spell::warm();
    });
}

/// Ce mot est juste : il ne sera plus signalé, dans aucun projet.
pub fn learn(word: &str) {
    spell::learn([word.to_string()]);
    if let Some(f) = file() {
        _ = std::fs::write(f, spell::learnt().join("\n"));
    }
    let mut d = desk();
    d.read.clear();
    d.bad.clear();
}

struct Desk {
    /// Textes déjà relus.
    read: HashMap<String, Arc<Vec<Slip>>>,
    /// Mots douteux déjà rencontrés : ils restent soulignés pendant qu'on écrit la suite.
    bad: HashMap<String, Vec<String>>,
    /// Textes qui attendent, et depuis quand.
    wait: HashMap<String, Option<Instant>>,
    ask: Sender<(String, Context)>,
}

fn desk() -> MutexGuard<'static, Desk> {
    static DESK: LazyLock<Mutex<Desk>> = LazyLock::new(|| {
        let (ask, get) = channel::<(String, Context)>();
        std::thread::spawn(move || {
            for (text, ctx) in get {
                let slips = Arc::new(spell::check(&text));
                let mut d = desk();
                if d.read.len() > 600 {
                    d.read.clear();
                }
                d.wait.remove(&text);
                d.bad.extend(slips.iter().map(|s| (s.word.clone(), s.ideas.clone())));
                d.read.insert(text, slips);
                drop(d);
                ctx.request_repaint();
            }
        });
        Mutex::new(Desk { read: HashMap::new(), bad: HashMap::new(), wait: HashMap::new(), ask })
    });
    DESK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Les mots douteux de ce texte, dès qu'il a été relu.
fn slips(ctx: &Context, text: &str) -> Arc<Vec<Slip>> {
    if text.trim().len() < 3 || text.len() > 4000 {
        return Arc::default();
    }
    let mut d = desk();
    if let Some(s) = d.read.get(text) {
        return s.clone();
    }
    if d.wait.len() > 200 {
        d.wait.clear();
    }
    match d.wait.get(text).copied() {
        None => {
            d.wait.insert(text.into(), Some(Instant::now()));
            ctx.request_repaint_after(PAUSE);
        }
        Some(Some(since)) if since.elapsed() >= PAUSE => {
            d.wait.insert(text.into(), None);
            _ = d.ask.send((text.into(), ctx.clone()));
        }
        Some(Some(since)) => ctx.request_repaint_after(PAUSE.saturating_sub(since.elapsed())),
        Some(None) => {}
    }
    let old = spell::split(text).into_iter().filter_map(|at| {
        let word = text[at.clone()].to_string();
        Some(Slip { ideas: d.bad.get(&word)?.clone(), at, word })
    });
    Arc::new(old.collect())
}

/// Écrit un champ en soulignant ses mots douteux. À donner à `TextEdit::layouter`.
pub fn lay(size: Option<f32>, lines: bool) -> impl FnMut(&Ui, &dyn TextBuffer, f32) -> Arc<Galley> {
    move |ui, text, wrap| {
        let s = text.as_str();
        let font = size.map_or_else(|| TextStyle::Body.resolve(ui.style()), FontId::proportional);
        let ink = ui.visuals().override_text_color.unwrap_or(ui.visuals().widgets.inactive.text_color());
        let plain = TextFormat::simple(font, ink);
        let mut job = LayoutJob::default();
        job.wrap.max_width = if lines { wrap } else { f32::INFINITY };
        job.break_on_newline = lines;
        let mut from = 0;
        for slip in slips(ui.ctx(), s).iter() {
            job.append(&s[from..slip.at.start], 0.0, plain.clone());
            job.append(&s[slip.at.clone()], 0.0, TextFormat { underline: Stroke::new(1.5, REC), ..plain.clone() });
            from = slip.at.end;
        }
        job.append(&s[from..], 0.0, plain);
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

/// Sous le champ, de quoi corriger ses mots douteux. Vrai si le texte a changé.
pub fn under(ui: &mut Ui, text: &mut String) -> bool {
    let all = slips(ui.ctx(), text);
    let mut new = None;
    for slip in all.iter().take(3) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(&slip.word).color(REC).size(12.5));
            for idea in slip.ideas.iter().take(2) {
                if ui.button(RichText::new(idea).size(12.5)).on_hover_text("Écrire ce mot à la place").clicked() {
                    new = spell::mend(text, &slip.word, idea);
                }
            }
            let tip = format!("« {} » est juste : l'ajouter au dictionnaire", slip.word);
            if slip.word.chars().all(char::is_alphabetic) && icon_button(ui, Icon::Plus, &tip).clicked() {
                learn(&slip.word);
            }
        });
    }
    new.map(|n| *text = n).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_doubtful_word_is_shown_once_the_text_is_read() {
        let ctx = Context::default();
        let text = "Une céremonie pour la rentrée";
        assert!(slips(&ctx, text).is_empty());
        let until = Instant::now() + Duration::from_secs(20);
        while slips(&ctx, text).is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(slips(&ctx, text)[0].word, "céremonie");
        // Pendant qu'on écrit la suite, il reste signalé.
        assert_eq!(slips(&ctx, "Une céremonie pour la rentrée prochaine")[0].at, 4..14);
    }
}
