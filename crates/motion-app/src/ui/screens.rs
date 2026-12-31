//! Une suite d'écrans : on écrit les points à droite, et chacun reçoit son écran.

use super::inspector::{section, wide_button};
use super::listing::{ROW, added, aim_at, drop_at, grip, sight};
use crate::ui::spell;
use crate::app::App;
use crate::theme::*;
use eframe::egui::*;
use motion_core::series::{MOST, Row, Series};

/// La suite où se trouve ce calque.
pub fn of(app: &App, id: u64) -> Option<usize> {
    app.doc.project.series.iter().position(|s| s.total == Some(id) || s.screen_of(id).is_some())
}

/// Celles à montrer quand rien n'est choisi : sous la tête de lecture, ou la seule du film.
pub fn near(app: &App) -> Vec<usize> {
    let p = &app.doc.project;
    let here = |s: &Series| s.screens.iter().filter_map(|c| p.screen_span(c)).any(|(a, b)| (a..b).contains(&app.time));
    let ours = |s: &Series| s.screens.iter().any(|c| c.slots.iter().any(|t| app.doc.scene().layer(t.id).is_some()));
    (0..p.series.len()).filter(|i| ours(&p.series[*i]) && (p.series.len() == 1 || here(&p.series[*i]))).collect()
}

/// Le champ d'un texte : il suit son écran quand celui-ci change de place.
fn field(slot: u64) -> Id {
    Id::unique((slot, "texte de l'écran"))
}

const HINTS: [&str; 2] = ["Titre", "Suite"];

pub fn panel(app: &mut App, ui: &mut Ui, i: usize) {
    let Some(s) = app.doc.project.series.get(i).cloned() else { return };
    let was = s.rows();
    let mut rows = was.clone();
    // Où écrire ensuite : l'écran, le texte, et si tout est choisi.
    let mut go: Option<(usize, usize, bool)> = None;
    if app.focus_text
        && let Some(id) = app.doc.sel
        && let Some(at) = s.screens.iter().enumerate().find_map(|(k, c)| Some((k, c.slots.iter().position(|t| t.id == id)?)))
    {
        app.focus_text = false;
        go = Some((at.0, at.1, true));
    }
    let mut seen = None;
    section(ui, &s.name, |ui| {
        if s.screens.iter().any(|c| c.crowded) {
            let s = "Un texte est trop long : même en petit, il se lira mal sur un téléphone. Raccourcis-le, ou fais-en deux points.";
            ui.add(Label::new(RichText::new(s).color(CAPTION).size(12.5)).wrap());
        }
        go = lines(ui, i, &s, &mut rows, &mut seen).or(go);
        if rows.len() < MOST && wide_button(ui, "+ Ajouter un point") {
            rows.push(blank(&s));
            go = Some((rows.len() - 1, 0, true));
        }
        ui.label(weak("Chaque point a son écran. Colle un texte de plusieurs lignes : chacune devient un point.").size(12.0));
    });
    if rows != was {
        app.doc.project.set_series(i, &rows);
    }
    let Some(s) = app.doc.project.series.get(i) else { return };
    if let Some((k, t, all)) = go
        && let Some(slot) = s.screens.get(k).and_then(|c| c.slots.get(t))
    {
        aim_at(ui, field(slot.id), &slot.text, all);
        seen = Some(k);
    }
    // L'image montre l'écran qu'on écrit, une fois ses textes arrivés.
    if let Some((a, b)) = seen.and_then(|k| app.doc.project.screen_span(s.screens.get(k)?))
        && app.play.is_none()
        && !(a..b).contains(&app.time)
    {
        app.seek(a + (b - a) * 0.7);
    }
}

fn blank(s: &Series) -> Row {
    Row { from: None, texts: vec![String::new(); s.screens.iter().map(|c| c.slots.len()).max().unwrap_or(1)] }
}

/// Répartit un champ où l'on vient d'aller à la ligne, ou de coller plusieurs lignes. Rend le point à écrire ensuite.
fn part(s: &Series, rows: &mut Vec<Row>, (i, t): (usize, usize), old: &str, pasted: Option<&str>) -> Option<usize> {
    let new = rows[i].texts[t].clone();
    // Ce qu'on vient de coller peut finir comme l'ancien texte : on le cherche tel quel.
    let (a, z) = pasted.and_then(|p| Some((new.find(p)?, new.find(p)? + p.len()))).unwrap_or_else(|| added(old, &new));
    let put = &new[a..z];
    if !put.contains('\n') {
        return None;
    }
    if put == "\n" {
        // Le texte ne se coupe pas : on passe au point suivant.
        rows[i].texts[t] = old.to_string();
        rows.insert(i + 1, blank(s));
        rows.truncate(MOST);
        return Some((i + 1).min(rows.len() - 1));
    }
    let mut all = put.lines().filter_map(|l| s.read(l)).collect::<Vec<_>>().into_iter();
    let (head, tail) = (new[..a].trim(), new[z..].trim());
    if head.is_empty() && tail.is_empty() && t == 0 {
        // Tout le champ est remplacé : la première ligne prend sa place.
        let first = all.next().unwrap_or_default();
        for (to, from) in rows[i].texts.iter_mut().zip(first.into_iter().chain(std::iter::repeat(String::new()))) {
            *to = from;
        }
    } else {
        rows[i].texts[t] = old.to_string();
    }
    let more: Vec<Row> = all.map(|texts| Row { from: None, texts }).collect();
    let last = i + more.len();
    rows.splice(i + 1..i + 1, more);
    rows.truncate(MOST);
    Some(last.min(rows.len() - 1))
}

fn lines(ui: &mut Ui, id: usize, s: &Series, rows: &mut Vec<Row>, seen: &mut Option<usize>) -> Option<(usize, usize, bool)> {
    let shown: Option<Id> = ui.data(|d| d.get_temp(sight()));
    let held = Id::unique(("écran tenu", id));
    let hand: Option<u64> = ui.data(|d| d.get_temp(held));
    let (mut go, mut gone, mut moved, mut parted) = (None, None, None, None);
    let mut mids = Vec::new();
    let pasted = ui.input(|i| i.events.iter().find_map(|e| if let Event::Paste(s) = e { Some(s.clone()) } else { None }));
    let n = rows.len();
    for (i, screen) in s.screens.iter().enumerate() {
        let key = screen.slots[0].id;
        let row = &mut rows[i];
        let r = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if grip(ui, (key, key), held, hand == Some(key)) {
                moved = ui.ctx().pointer_latest_pos().map(|p| (i, p.y));
            }
            ui.add_sized([18.0, ROW], Label::new(weak((i + 1).to_string())));
            let wide = ui.available_width() - 36.0;
            ui.vertical(|ui| {
                ui.set_width(wide);
                ui.spacing_mut().item_spacing.y = 3.0;
                for (t, slot) in screen.slots.iter().enumerate() {
                    let text = &mut row.texts[t];
                    let (field, old) = (field(slot.id), text.clone());
                    let writing = ui.memory(|m| m.has_focus(field));
                    let (enter, shift, back) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.key_pressed(Key::Backspace)));
                    let e = TextEdit::multiline(text).id(field).desired_rows(old.lines().count().max(1)).hint_text(HINTS[t.min(1)]);
                    let r = e.margin(Margin::symmetric(6, 5)).desired_width(f32::INFINITY).layouter(&mut spell::lay(None, true)).show(ui).response;
                    spell::under(ui, text);
                    if r.changed() && !(enter && shift) {
                        parted = Some(((i, t), old.clone()));
                    }
                    if r.gained_focus() || r.changed() {
                        *seen = Some(i);
                    }
                    if writing && back && old.is_empty() {
                        if t > 0 {
                            go = Some((i, t - 1, false));
                        } else if n > 1 && row.texts.iter().all(|t| t.is_empty()) {
                            gone = Some(i);
                            go = Some((i.saturating_sub(1), 0, false));
                        }
                    }
                    if shown == Some(field) {
                        ui.data_mut(|d| d.remove::<Id>(sight()));
                        ui.scroll_to_rect(r.rect.expand(24.0), None);
                    }
                }
            });
            if n > 1 && icon_button(ui, Icon::Close, "Retirer le point et son écran").clicked() {
                gone = Some(i);
            }
        });
        mids.push(r.response.rect);
        if hand == Some(key) {
            ui.painter().rect_stroke(r.response.rect.expand2(vec2(2.0, 1.0)), 5, Stroke::new(1.0, LIME), StrokeKind::Outside);
        }
        ui.add_space(4.0);
    }
    if let Some((at, old)) = parted
        && let Some(k) = part(s, rows, at, &old, pasted.as_deref())
    {
        go = Some((k, 0, false));
    }
    if let Some(i) = gone {
        rows.remove(i);
    }
    if let Some((i, y)) = moved {
        if let Some(to) = drop_at(&mids, i, y) {
            let r = rows.remove(i);
            rows.insert(to, r);
        }
        ui.ctx().request_repaint();
    }
    go
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use motion_core::{Aspect, Project, templates};

    fn key(k: Key) -> Vec<Event> {
        [true, false].map(|pressed| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).into()
    }

    fn writing(name: &str) -> Monkey {
        let mut m = Monkey::new(4);
        let mut p = Project::fresh(Aspect::Wide);
        p.lay((templates::ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Wide), 0.0, false);
        m.app.start(p, None);
        m.show(vec![], Modifiers::NONE);
        let id = m.app.doc.project.series[0].screens[0].slots[0].id;
        m.app.doc.choose(Some(id));
        m.app.focus_text = true;
        (0..4).for_each(|_| m.show(vec![], Modifiers::NONE));
        m
    }

    fn now(m: &Monkey) -> Vec<Vec<String>> {
        m.app.doc.project.series[0].rows().into_iter().map(|r| r.texts).collect()
    }

    #[test]
    fn points_are_written_at_the_keyboard() {
        let mut m = writing("3 choses à savoir");
        let was = m.app.doc.project.clone();
        m.show(vec![Event::Text("Dormir".into())], Modifiers::NONE);
        assert_eq!(now(&m)[0][0], "Dormir", "tout était choisi");
        m.show(key(Key::Enter), Modifiers::NONE);
        assert_eq!(now(&m).len(), 4);
        m.show(vec![Event::Text("Manger".into())], Modifiers::NONE);
        assert_eq!((&now(&m)[0][0][..], &now(&m)[1][0][..], &now(&m)[2][0][..]), ("Dormir", "Manger", "La deuxième"));
        // L'image montre l'écran qu'on écrit.
        let p = &m.app.doc.project;
        let (a, b) = p.screen_span(&p.series[0].screens[1]).unwrap();
        assert!((a..b).contains(&m.app.time));
        (0..6).for_each(|_| m.show(key(Key::Backspace), Modifiers::NONE));
        assert_eq!(now(&m).len(), 4);
        m.show(key(Key::Backspace), Modifiers::NONE);
        assert_eq!(now(&m).len(), 3);
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        (0..40).for_each(|_| m.app.doc.undo());
        assert!(m.app.doc.project.series == was.series && m.app.doc.project.scenes == was.scenes);
    }

    #[test]
    fn pasted_lines_make_screens() {
        let mut m = writing("Intro journal");
        // Rien de choisi : les points se montrent avec toute la vidéo.
        m.app.doc.choose(None);
        m.show(vec![], Modifiers::NONE);
        m.show(vec![Event::Paste("- La vie étudiante\n- Culte et louange\n\n- Sport".into())], Modifiers::NONE);
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        let p = &m.app.doc.project;
        for c in &p.series[0].screens {
            let end = p.screen_span(c).unwrap().1;
            let here = p.layers().filter(|l| matches!(l.kind, motion_core::Kind::Pass(_)) && (l.end - end).abs() < 0.01).count();
            assert_eq!(here, 1, "une transition à chaque coupe");
        }
        assert_eq!(now(&m)[..3], [["La vie", "étudiante"], ["Culte", "et louange"], ["Sport", ""]]);
        assert_eq!(now(&m).len(), 6);
        // La fin du texte collé ressemble à celle du texte remplacé.
        let mut m = writing("3 choses à savoir");
        m.show(vec![Event::Paste("Lire\nPrier avant l'épreuve".into())], Modifiers::NONE);
        assert_eq!((&now(&m)[0][0][..], &now(&m)[1][0][..], now(&m).len()), ("Lire", "Prier avant l'épreuve", 4));
    }
}
