//! Les lignes d'une liste : on les écrit, on en ajoute, on les range, et la mise en page suit.

use super::inspector::{color_row, font_picker, label, num, section, wide_button};
use crate::ui::spell;
use crate::app::App;
use crate::theme::*;
use eframe::egui::*;
use motion_core::{Kind, Layer, List, ListItem, ListStyle};

pub(super) const ROW: f32 = 28.0;

/// La ligne où écrire maintenant, et si tout son texte est choisi.
type Next = (usize, bool);

/// Le champ d'une ligne : il la suit quand elle change de place.
fn field(id: u64, item: &ListItem, i: usize) -> Id {
    Id::unique((id, item.ids.first().copied().unwrap_or(i as u64), "texte de la ligne"))
}

pub(super) fn sight() -> Id {
    Id::unique("ligne à montrer")
}

/// Place le curseur dans une ligne. Tout de suite : ce qu'on tape vite ne doit pas aller dans la précédente.
fn aim(ui: &Ui, id: u64, l: &List, (i, all): Next) {
    if let Some(item) = l.items.get(i) {
        aim_at(ui, field(id, item, i), &item.text, all);
    }
}

pub(super) fn aim_at(ui: &Ui, to: Id, s: &str, all: bool) {
    let end = text::CCursor::new(s.chars().count());
    let from = if all { text::CCursor::new(0) } else { end };
    let mut st = text_edit::TextEditState::load(ui.ctx(), to).unwrap_or_default();
    st.cursor.set_char_range(Some(text::CCursorRange::two(from, end)));
    st.store(ui.ctx(), to);
    ui.memory_mut(|m| m.request_focus(to));
    ui.data_mut(|d| d.insert_temp(sight(), to));
    ui.ctx().request_repaint();
}

/// Les listes parmi ces calques, ou celles qu'on voit à cet instant.
pub fn show(app: &mut App, ui: &mut Ui, of: Option<&[u64]>) {
    let now = app.time;
    let ours = |l: &&Layer| l.list().is_some() && !l.locked && of.map_or(l.start <= now && l.end > now, |ids| ids.contains(&l.id));
    let ids: Vec<u64> = app.doc.scene().layers.iter().filter(ours).map(|l| l.id).collect();
    ids.into_iter().for_each(|id| panel(app, ui, id));
}

pub fn panel(app: &mut App, ui: &mut Ui, id: u64) {
    let Some(old) = app.doc.scene().layer(id).and_then(|l| l.list()).cloned() else { return };
    let mut l = old.clone();
    let mut go: Option<Next> = None;
    if app.doc.sel == Some(id) && std::mem::take(&mut app.focus_text) {
        go = Some((app.focus_row.take().unwrap_or(0), true));
    }
    let sw = app.doc.project.palette();
    let side = app.doc.project.width.min(app.doc.project.height) as f32;
    section(ui, "Liste", |ui| {
        if old.crowded {
            let s = "Il y a trop à lire : même en petit, ce sera difficile sur un téléphone. Partage cette liste en deux.";
            ui.add(Label::new(RichText::new(s).color(CAPTION).size(12.5)).wrap());
        }
        go = rows(ui, id, &mut l).or(go);
        if l.items.len() < motion_core::list::MOST && wide_button(ui, "+ Ajouter une ligne") {
            l.items.push(l.blank());
            go = Some((l.items.len() - 1, true));
        }
        if l.items.len() < 4 {
            ui.label(weak("Colle un texte de plusieurs lignes : chacune devient un élément. La mise en page se fait toute seule.").size(12.0));
        }
    });
    section(ui, "Style de la liste", |ui| {
        let mut style = l.style;
        if super::inspector::choice(ui, "Style", &mut style, &ListStyle::ALL) {
            l.restyle(style, side);
        }
        let mut font = l.font.clone().unwrap_or_else(|| l.text_font().to_string());
        let was = font.clone();
        ui.horizontal(|ui| {
            label(ui, "Police", super::inspector::LABEL);
            font_picker(ui, &mut font);
        });
        if font != was {
            l.font = Some(font);
        }
        color_row(ui, "Texte", &mut l.ink, &sw);
        if l.style != ListStyle::Dots || l.ink != l.accent {
            color_row(ui, "Accent", &mut l.accent, &sw);
        }
        let unit = side / 1080.0;
        num(ui, "Taille", &mut l.scale, 40.0..=200.0, 100.0 / unit, " %");
        // Agrandie d'un côté, elle reste contre le même bord.
        let mut wide = l.zone[2] - l.zone[0];
        if num(ui, "Largeur", &mut wide, 20.0..=100.0, 100.0 / app.doc.project.width as f32, " %") {
            if l.right { l.zone[0] = l.zone[2] - wide } else { l.zone[2] = l.zone[0] + wide }
        }
        let mut tall = l.zone[3] - l.zone[1];
        if num(ui, "Hauteur", &mut tall, 10.0..=100.0, 100.0 / app.doc.project.height as f32, " %") {
            l.zone[3] = l.zone[1] + tall;
        }
        if l.style == ListStyle::Words {
            num(ui, "Vide au milieu", &mut l.free, 0.0..=70.0, 100.0 / app.doc.project.width as f32, " %");
        }
        num(ui, "Rythme", &mut l.step, 0.0..=3.0, 1.0, " s");
        if matches!(l.style, ListStyle::Figures | ListStyle::Bars) {
            switch(ui, "Contre le bord droit", &mut l.right);
        }
        switch(ui, "Ombre des textes", &mut l.shade);
    });
    if l != old {
        app.doc.project.set_list(id, l);
    }
    if let (Some(go), Some(l)) = (go, app.doc.project.layer(id).and_then(|l| l.list())) {
        aim(ui, id, l, go);
    }
}

/// La partie de `new` qui n'était pas dans `old` : son début et sa fin, en octets.
pub(super) fn added(old: &str, new: &str) -> (usize, usize) {
    let a: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|c| c.0.len_utf8()).sum();
    let same = old[a..].chars().rev().zip(new[a..].chars().rev()).take_while(|(a, b)| a == b);
    let z: usize = same.map(|c| c.0.len_utf8()).sum();
    (a, new.len() - z)
}

/// Répartit un champ où l'on vient d'aller à la ligne, ou de coller plusieurs lignes. Rend le numéro de la ligne à
/// écrire ensuite.
fn part(l: &mut List, i: usize, old: &str) -> Option<usize> {
    let new = l.items[i].text.clone();
    let (a, z) = added(old, &new);
    let put = &new[a..z];
    if !put.contains('\n') {
        return None;
    }
    let (head, tail) = (&new[..a], &new[z..]);
    let mut all: Vec<ListItem> = Vec::new();
    if put == "\n" {
        all.extend([head, tail].map(|s| ListItem { text: s.trim().into(), ..l.blank() }));
    } else {
        all.extend(put.lines().filter_map(|s| ListItem::read(s, l.style)));
        if !head.trim().is_empty() {
            match all.first_mut().filter(|_| !put.starts_with('\n')) {
                Some(f) => f.text = format!("{head}{}", f.text),
                None => all.insert(0, ListItem::new("", head.trim())),
            }
        }
        if !tail.trim().is_empty() {
            match all.last_mut().filter(|_| !put.ends_with('\n')) {
                Some(f) => f.text.push_str(tail),
                None => all.push(ListItem::new("", tail.trim())),
            }
        }
    }
    let mut all = all.into_iter();
    let first = all.next().unwrap_or_default();
    let mine = &mut l.items[i];
    mine.text = first.text;
    if !first.lead.is_empty() && put != "\n" {
        mine.lead = first.lead;
    }
    let more: Vec<ListItem> = all.collect();
    let last = i + more.len();
    l.items.splice(i + 1..i + 1, more);
    l.items.truncate(motion_core::list::MOST);
    Some(last.min(l.items.len() - 1))
}

/// Les six points d'une ligne. Vrai tant qu'on la tient.
pub(super) fn grip(ui: &mut Ui, (id, key): (u64, u64), held: Id, on: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, ROW), Sense::hover());
    let grip = ui.interact(r, Id::unique((id, key, "poignée")), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
    grip.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Déplacer la ligne"));
    let c = if on || grip.hovered() { Color32::WHITE } else { Color32::from_gray(110) };
    for k in 0..6 {
        ui.painter().circle_filled(r.center() + vec2((k % 2) as f32 * 5.0 - 2.5, (k / 2) as f32 * 5.0 - 5.0), 1.3, c);
    }
    if grip.drag_started() {
        ui.data_mut(|d| d.insert_temp(held, key));
    }
    if grip.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if grip.drag_stopped() {
        ui.data_mut(|d| d.remove::<u64>(held));
    }
    grip.dragged()
}

/// La ligne tenue prend la place de celle qu'on survole, une fois son milieu passé.
pub(super) fn drop_at(mids: &[Rect], i: usize, y: f32) -> Option<usize> {
    let to = mids.iter().enumerate().filter(|(k, r)| *k < i && y < r.center().y || *k > i && y > r.center().y);
    let mut to = to.map(|x| x.0);
    if y < mids[i].center().y { to.next() } else { to.last() }
}

/// Les lignes, l'une sous l'autre. Rend celle où écrire ensuite.
fn rows(ui: &mut Ui, id: u64, l: &mut List) -> Option<Next> {
    let shown: Option<Id> = ui.data(|d| d.get_temp(sight()));
    let mut go: Option<Next> = None;
    let (mut gone, mut moved, mut parted) = (None, None, None);
    let mut mids = Vec::new();
    let held = Id::unique(("ligne tenue", id));
    let hand: Option<u64> = ui.data(|d| d.get_temp(held));
    let small = matches!(l.style, ListStyle::Numbers);
    let has_lead = l.style.lead().is_some();
    let n = l.items.len();
    for i in 0..n {
        let key = l.items[i].ids.first().copied().unwrap_or(i as u64);
        let field = field(id, &l.items[i], i);
        let item = &mut l.items[i];
        let r = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if grip(ui, (id, key), held, hand == Some(key)) {
                moved = ui.ctx().pointer_latest_pos().map(|p| (i, p.y));
            }
            if small {
                ui.add_sized([18.0, ROW], Label::new(weak((i + 1).to_string())));
            }
            if has_lead {
                let e = TextEdit::singleline(&mut item.lead).id_salt((id, key, "devant")).desired_width(66.0).margin(Margin::symmetric(5, 5));
                ui.add(e);
            }
            let old = item.text.clone();
            let writing = ui.memory(|m| m.has_focus(field));
            let (enter, shift, back) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.key_pressed(Key::Backspace)));
            let lines = item.text.lines().count().max(1);
            let e = TextEdit::multiline(&mut item.text).id(field).desired_rows(lines).hint_text("Écris ici").margin(Margin::symmetric(6, 5));
            let out = e.desired_width(ui.available_width() - 36.0).layouter(&mut spell::lay(None, true)).show(ui);
            if out.response.changed() && !(enter && shift) {
                parted = Some((i, old.clone()));
            }
            if writing && back && old.is_empty() && n > 1 {
                gone = Some(i);
                go = Some((i.saturating_sub(1), false));
            }
            if shown == Some(field) {
                ui.data_mut(|d| d.remove::<Id>(sight()));
                ui.scroll_to_rect(out.response.rect.expand(20.0), None);
            }
            if icon_button(ui, Icon::Close, "Retirer la ligne").clicked() {
                gone = Some(i);
            }
        });
        spell::under(ui, &mut item.text);
        mids.push(r.response.rect);
        if hand == Some(key) {
            ui.painter().rect_stroke(r.response.rect.expand2(vec2(2.0, 1.0)), 5, Stroke::new(1.0, LIME), StrokeKind::Outside);
        }
    }
    if let Some((i, old)) = parted
        && let Some(k) = part(l, i, &old)
    {
        go = Some((k, false));
    }
    if let Some(i) = gone {
        l.items.remove(i);
    }
    if let Some((i, y)) = moved {
        let to = drop_at(&mids, i, y);
        if let Some(to) = to {
            let it = l.items.remove(i);
            l.items.insert(to, it);
        }
        ui.ctx().request_repaint();
    }
    go
}

/// Un clic sur une liste, dans l'image : la ligne visée s'écrit à droite.
pub fn write(app: &mut App, id: u64, row: Option<usize>) {
    if app.doc.scene().layer(id).is_none_or(|l| !matches!(l.kind, Kind::Block(_)) || l.list().is_none()) {
        return;
    }
    if app.doc.sel != Some(id) {
        app.doc.choose(Some(id));
    }
    app.focus_text = true;
    app.focus_row = row;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(style: ListStyle, texts: &[&str]) -> List {
        List { style, items: texts.iter().map(|t| ListItem::new("", t)).collect(), ..List::default() }
    }

    fn typed(l: &mut List, i: usize, new: &str) -> Option<usize> {
        let old = std::mem::replace(&mut l.items[i].text, new.into());
        part(l, i, &old)
    }

    fn texts(l: &List) -> Vec<&str> {
        l.items.iter().map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn enter_starts_a_new_line_and_cuts_a_text_in_two() {
        let mut l = list(ListStyle::Numbers, &["Un", "Deux trois"]);
        assert_eq!(typed(&mut l, 0, "Un\n"), Some(1));
        assert_eq!(texts(&l), ["Un", "", "Deux trois"]);
        assert_eq!(typed(&mut l, 2, "Deux \ntrois"), Some(3));
        assert_eq!(texts(&l), ["Un", "", "Deux", "trois"]);
        assert_eq!(typed(&mut l, 0, "Une"), None);
    }

    #[test]
    fn a_wanted_line_break_stays_when_we_write_beside_it() {
        let mut l = list(ListStyle::Words, &["Nos moments\nde gloire"]);
        assert_eq!(typed(&mut l, 0, "Nos grands moments\nde gloire"), None);
        assert_eq!(l.items.len(), 1);
    }

    #[test]
    fn a_pasted_text_fills_the_lines() {
        let mut l = list(ListStyle::Program, &["Accueil", "Fin"]);
        assert_eq!(typed(&mut l, 0, "08 H 30 – Culte\r\n\r\n10 H Conférence\n12 H Repas\n"), Some(2));
        assert_eq!(texts(&l), ["Culte", "Conférence", "Repas", "Fin"]);
        assert_eq!(l.items[1].lead, "10 H");
        let mut l = list(ListStyle::Dots, &["avant après"]);
        typed(&mut l, 0, "avant - Un\n- Deuxaprès");
        assert_eq!(texts(&l), ["avant Un", "Deuxaprès"]);
        let mut l = list(ListStyle::Dots, &[""]);
        typed(&mut l, 0, &"Une ligne\n".repeat(200));
        assert_eq!(l.items.len(), motion_core::list::MOST);
    }

    use crate::doc::Element;
    use crate::monkey::Monkey;
    use motion_core::{Aspect, Project};

    fn key(k: Key) -> Vec<Event> {
        [true, false].map(|pressed| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).into()
    }

    /// Un projet avec une liste, dont la première ligne attend qu'on l'écrive.
    fn writing() -> (Monkey, u64) {
        let mut m = Monkey::new(4);
        m.app.start(Project::fresh(Aspect::Wide), None);
        m.show(vec![], Modifiers::NONE);
        m.app.insert(Element::List, None);
        let id = m.app.doc.sel.unwrap();
        m.app.open_block(id);
        assert!(!m.app.doc.inside(), "une liste s'écrit à droite, elle ne s'ouvre pas");
        (0..4).for_each(|_| m.show(vec![], Modifiers::NONE));
        (m, id)
    }

    fn now(m: &Monkey, id: u64) -> Vec<String> {
        m.app.doc.project.layer(id).unwrap().list().unwrap().items.iter().map(|i| i.text.clone()).collect()
    }

    #[test]
    fn lines_are_written_at_the_keyboard() {
        let (mut m, id) = writing();
        m.show(vec![Event::Text("Accueil".into())], Modifiers::NONE);
        assert_eq!(now(&m, id), ["Accueil", "Deuxième point", "Troisième point"], "tout était choisi");
        m.show(key(Key::Enter), Modifiers::NONE);
        assert_eq!(now(&m, id).len(), 4);
        // Rien ne se perd, même en tapant plus vite que l'image.
        m.show(vec![Event::Text("Culte".into())], Modifiers::NONE);
        assert_eq!(now(&m, id)[..2], ["Accueil", "Culte"]);
        // Vider une ligne, puis effacer encore, la retire.
        (0..5).for_each(|_| m.show(key(Key::Backspace), Modifiers::NONE));
        assert_eq!(now(&m, id)[..2], ["Accueil", ""]);
        m.show(key(Key::Backspace), Modifiers::NONE);
        assert_eq!(now(&m, id), ["Accueil", "Deuxième point", "Troisième point"]);
        // Tout est annulable.
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        (0..40).for_each(|_| m.app.doc.undo());
        assert!(m.app.doc.project.layers().all(|l| l.list().is_none()));
    }

    #[test]
    fn six_pasted_lines_make_six_points() {
        let (mut m, id) = writing();
        m.show(vec![Event::Paste("1. Un\n2. Deux\n3. Trois\n4. Quatre\n5. Cinq\n6. Six".into())], Modifiers::NONE);
        (0..3).for_each(|_| m.show(vec![], Modifiers::NONE));
        assert_eq!(now(&m, id)[..6], ["Un", "Deux", "Trois", "Quatre", "Cinq", "Six"]);
    }
}
