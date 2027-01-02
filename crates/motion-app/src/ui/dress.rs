//! « Habillage » des shorts : la couleur, le logo, les noms et la phrase de fin, réglés une fois pour tous.

use crate::app::{App, FileMsg, data_dir, open_image};
use crate::theme::*;
use eframe::egui::{self, *};
use motion_core::dress::Dress;
use motion_core::templates::logo;
use motion_core::{Asset, Color, Project};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Zurcher,
    Own,
    Bare,
}

/// En service, couleur, logo (« zurcher », « autre » ou « sans »), maison, nom, phrase de fin.
type Saved = (bool, Color, String, [String; 3]);

pub struct State {
    pub on: bool,
    pub dress: Dress,
    mark: Mark,
    /// Change à chaque réglage : les shorts se préparent de nouveau.
    pub turn: u64,
    /// Quelque chose reste à écrire sur le disque.
    dirty: bool,
}

const FILE: &str = "habillage.json";
const LOGO: &str = "habillage-logo";

impl State {
    fn fresh() -> State {
        State { on: true, dress: Dress::zurcher(), mark: Mark::Zurcher, turn: 1, dirty: false }
    }

    /// Ce qui a été réglé la dernière fois.
    pub fn open() -> State {
        let dir = if cfg!(test) { None } else { data_dir() };
        dir.and_then(|d| State::read(&d)).unwrap_or_else(State::fresh)
    }

    fn read(dir: &Path) -> Option<State> {
        let (on, color, kind, [house, speaker, ending]): Saved = serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).ok()?).ok()?;
        let own = || std::fs::read(dir.join(LOGO)).ok().and_then(|b| Asset::decode("Logo", b).ok()).map(Arc::new);
        let (image, mark) = match &*kind {
            "zurcher" => (Some(logo()), Mark::Zurcher),
            "autre" => own().map_or((None, Mark::Bare), |a| (Some(a), Mark::Own)),
            _ => (None, Mark::Bare),
        };
        let dress = Dress { color, logo: image, house, speaker, ending };
        Some(State { on, dress, mark, turn: 1, dirty: false })
    }

    fn write(&self, dir: &Path) -> std::io::Result<()> {
        let d = &self.dress;
        let kind = match self.mark {
            Mark::Zurcher => "zurcher",
            Mark::Own => "autre",
            Mark::Bare => "sans",
        };
        let s: Saved = (self.on, d.color, kind.into(), [d.house.clone(), d.speaker.clone(), d.ending.clone()]);
        std::fs::create_dir_all(dir)?;
        if let (Mark::Own, Some(a)) = (self.mark, &d.logo) {
            std::fs::write(dir.join(LOGO), &a.bytes)?;
        }
        let draft = dir.join(format!("{FILE}.part"));
        std::fs::write(&draft, serde_json::to_string(&s)?)?;
        std::fs::rename(draft, dir.join(FILE))
    }

    /// Garde les réglages pour la prochaine fois.
    pub fn keep(&mut self) {
        if std::mem::take(&mut self.dirty)
            && !cfg!(test)
            && let Some(d) = data_dir()
        {
            _ = self.write(&d);
        }
    }

    fn touch(&mut self) {
        self.turn += 1;
        self.dirty = true;
    }

    pub fn switch(&mut self, on: bool) {
        self.on = on;
        self.touch();
        self.keep();
    }

    pub fn set_logo(&mut self, a: Arc<Asset>) {
        (self.dress.logo, self.mark) = (Some(a), Mark::Own);
        self.touch();
        self.keep();
    }

    /// Ce short, tel qu'il se publiera.
    pub fn on(&self, p: &Arc<Project>, title: &str) -> Arc<Project> {
        if self.on { Arc::new(p.dressed(&self.dress, title)) } else { p.clone() }
    }
}

fn choose(app: &mut App) {
    app.ask(|d, tx| {
        if let Some(p) = d.set_title("Choisir un logo").add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() {
            _ = tx.send(FileMsg::Shorts(super::shorts::Msg::Logo(read(p))));
        }
    });
}

fn read(p: PathBuf) -> Result<Arc<Asset>, String> {
    open_image(&p).map(|a| Arc::new(a.lighter(1400)))
}

/// Les réglages. `see` montre le premier short, à un instant donné.
pub fn panel(app: &mut App, ui: &mut Ui, sample: Option<(&Arc<Project>, u64)>) {
    let wide = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(if sample.is_some() { wide - 300.0 } else { wide - 8.0 });
            let st = &mut app.dress;
            let mut moved = false;
            let mut pick = false;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(weak("Couleur"));
                    moved |= color_button(ui, &mut st.dress.color, &[], vec2(64.0, 32.0));
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(weak("Logo"));
                    ui.horizontal(|ui| {
                        let button = |ui: &mut Ui, s: &str| ui.add(Button::new(s).min_size(vec2(0.0, 32.0))).clicked();
                        pick = button(ui, "Changer…");
                        if st.mark != Mark::Bare && button(ui, "Retirer") {
                            (st.dress.logo, st.mark, moved) = (None, Mark::Bare, true);
                        }
                        if st.mark != Mark::Zurcher && button(ui, "Zurcher") {
                            (st.dress.logo, st.mark, moved) = (Some(logo()), Mark::Zurcher, true);
                        }
                    });
                });
            });
            // La couleur d'un bandeau ne laisse pas voir au travers.
            st.dress.color.a = 255;
            let mut line = |ui: &mut Ui, name: &str, hint: &str, s: &mut String, rows: usize| {
                ui.add_space(4.0);
                ui.label(weak(name));
                let w = ui.available_width() - 8.0;
                let e = if rows > 1 { TextEdit::multiline(s).desired_rows(rows) } else { TextEdit::singleline(s) };
                moved |= ui.add(e.desired_width(w).hint_text(hint).char_limit(120)).changed();
            };
            line(ui, "Université, église ou chaîne", "Le nom à côté du logo", &mut st.dress.house, 1);
            line(ui, "Qui parle", "Prénom Nom. Change-le à chaque prédication", &mut st.dress.speaker, 1);
            line(ui, "Phrase de fin", "Ce qu'on lit sous le logo", &mut st.dress.ending, 2);
            if moved {
                st.touch();
            }
            if pick {
                choose(app);
            }
        });
        let Some((p, look)) = sample else { return };
        let end = p.duration();
        for (name, t) in [("Au début", 1.7), ("Ensuite", (end * 0.55).min(8.0)), ("À la fin", end - 0.1)] {
            ui.vertical(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(90.0, 160.0), Sense::hover());
                picture(app, ui, r, &format!("habit:{name}"), look, p, t, Color32::WHITE);
                ui.label(weak(name).size(12.0));
            });
        }
    });
}

/// Une image d'un short. En attendant la nouvelle, la précédente reste.
#[allow(clippy::too_many_arguments)]
pub fn picture(app: &mut App, ui: &Ui, r: Rect, slot: &str, look: u64, p: &Arc<Project>, t: f64, shade: Color32) {
    ui.painter().rect_filled(r, 6, Color32::BLACK);
    let wide = (r.width() * ui.pixels_per_point()).round() as u32;
    let id = egui::Id::unique(("vignette", slot.to_string()));
    let key = |n: u64| format!("{slot}:{n}:{wide}");
    let mut of = |n: u64| app.thumbs.get(&app.engine, &key(n), || (p.clone(), t, wide)).map(|t| t.id());
    let old: Option<u64> = ui.data(|d| d.get_temp(id));
    let now = of(look);
    if now.is_some() {
        ui.data_mut(|d| d.insert_temp(id, look));
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
    if let Some(tex) = now.or_else(|| old.filter(|o| *o != look).and_then(of)) {
        ui.painter().image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), shade);
    }
    super::home::round_corners(ui.painter(), r, 6.0, CARD);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back() {
        let dir = std::env::temp_dir().join(format!("hetsika-essai-habit-{}", std::process::id()));
        let mut s = State::fresh();
        (s.dress.speaker, s.dress.color) = ("Hery".into(), Color::hex(0x8A1538));
        s.write(&dir).unwrap();
        let b = State::read(&dir).unwrap();
        assert!(b.on && b.dress.speaker == "Hery" && b.dress.color == s.dress.color && b.mark == Mark::Zurcher && b.dress.logo.is_some());
        // Son propre logo est gardé avec les réglages, et son absence ne casse rien.
        s.set_logo(Arc::new(Asset::decode("x", logo().bytes.clone()).unwrap()));
        s.on = false;
        s.write(&dir).unwrap();
        let b = State::read(&dir).unwrap();
        assert!(!b.on && b.mark == Mark::Own && b.dress.logo.is_some());
        std::fs::remove_file(dir.join(LOGO)).unwrap();
        assert!(State::read(&dir).unwrap().mark == Mark::Bare);
        std::fs::write(dir.join(FILE), "{").unwrap();
        assert!(State::read(&dir).is_none());
        _ = std::fs::remove_dir_all(&dir);
    }
}
