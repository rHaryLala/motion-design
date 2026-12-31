//! Clic droit dans un champ de texte : couper, copier, coller, tout sélectionner.
//! Un seul endroit pour tous les champs, d'où qu'ils viennent.

use crate::app::App;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Context, Event, Id, Key, Modifiers, Pos2, Popup, vec2, PopupCloseBehavior, SetOpenCommand, ViewportCommand};

/// Champ visé, et la partie du texte qui y était choisie.
#[derive(Clone, Copy)]
pub struct Aimed {
    id: Id,
    at: Pos2,
    range: Option<CCursorRange>,
    /// Choisi à l'image d'avant : ce clic-là, hors du champ, vient de lui faire perdre le clavier.
    todo: Option<What>,
}

fn menu_id() -> Id {
    Id::unique("menu d'un champ")
}

pub fn show(app: &mut App, ctx: &Context) {
    // Le champ se souvient de ce qu'on y avait choisi : le clic droit ne doit pas le défaire.
    let over = ctx.input(|i| i.pointer.secondary_pressed()).then(|| {
        let ids = ctx.interaction_snapshot(|s| s.contains_pointer.iter().copied().collect::<Vec<_>>());
        ids.into_iter().find_map(|id| Some((id, TextEditState::load(ctx, id)?)))
    });
    if let Some(found) = over {
        app.field = None;
        if let Some((id, state)) = found
            && let Some(at) = ctx.pointer_interact_pos()
        {
            app.field = Some(Aimed { id, at, range: state.cursor.char_range(), todo: None });
        }
    }
    let Some(f) = app.field else { return };
    if let Some(what) = f.todo {
        app.field = None;
        return run(ctx, f, what);
    }
    // Un menu s'ouvre quand on lâche le bouton, comme partout.
    let up = ctx.input(|i| i.pointer.secondary_released());
    if up {
        Popup::close_all(ctx);
    }
    let shown = Popup::new(menu_id(), ctx.clone(), f.at, eframe::egui::LayerId::background())
        .kind(eframe::egui::PopupKind::Menu)
        .open_memory(up.then_some(SetOpenCommand::Bool(true)))
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.set_min_width(170.0);
            let some = f.range.is_some_and(|r| !r.is_empty());
            let mut go = None;
            for (name, key, on, what) in [
                ("Couper", "Ctrl+X", some, What::Cut),
                ("Copier", "Ctrl+C", some, What::Copy),
                ("Coller", "Ctrl+V", true, What::Paste),
                ("Tout sélectionner", "Ctrl+A", true, What::All),
            ] {
                let b = eframe::egui::Button::new(name).right_text(crate::keys::say(key).into_owned()).min_size(vec2(180.0, 26.0));
                if ui.add_enabled(on, b).clicked() {
                    go = Some(what);
                }
            }
            go
        });
    if let Some(what) = shown.and_then(|r| r.inner) {
        app.field = Some(Aimed { todo: Some(what), ..f });
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy)]
enum What {
    Cut,
    Copy,
    Paste,
    All,
}

fn run(ctx: &Context, f: Aimed, what: What) {
    ctx.memory_mut(|m| m.request_focus(f.id));
    if let Some(mut s) = TextEditState::load(ctx, f.id) {
        if let What::All = what {
            // Le champ ramène lui-même la fin à la longueur du texte.
            s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(usize::MAX / 2))));
        } else if f.range.is_some() {
            s.cursor.set_char_range(f.range);
        }
        s.store(ctx, f.id);
    }
    match what {
        What::Cut => ctx.send_viewport_cmd(ViewportCommand::RequestCut),
        What::Copy => ctx.send_viewport_cmd(ViewportCommand::RequestCopy),
        What::Paste => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
        What::All => {}
    }
    ctx.request_repaint();
}

/// « Effacer le mot suivant » se fait en deux gestes : choisir ce mot, puis l'effacer. D'un seul, egui ferme le logiciel
/// à la fin d'un texte arabe ou hébreu, dont il compte une lettre de trop.
pub fn whole_words(ctx: &Context) {
    let Some(state) = ctx.memory(|m| m.focused()).and_then(|id| TextEditState::load(ctx, id)) else { return };
    if state.cursor.char_range().is_some_and(|r| !r.is_empty()) {
        return;
    }
    ctx.input_mut(|i| {
        let word = |e: &Event| matches!(e, Event::Key { key: Key::Delete, pressed: true, modifiers: m, .. } if (m.alt || m.ctrl) && !m.mac_cmd && !m.shift);
        let Some(at) = i.events.iter().position(word) else { return };
        let Event::Key { modifiers, .. } = i.events[at] else { return };
        let press = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        i.events[at] = press(Key::Delete, Modifiers::NONE);
        i.events.insert(at, press(Key::ArrowRight, modifiers | Modifiers::SHIFT));
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui::*;

    /// Ce qui reste d'un texte quand on efface le mot suivant, curseur posé à `at`.
    fn after(text: &str, at: usize) -> String {
        let ctx = Context::default();
        crate::theme::setup(&ctx);
        let (mut s, id) = (text.to_string(), Id::unique("champ"));
        for k in 0..3 {
            let events = if k == 2 {
                vec![Event::Key { key: Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL }]
            } else {
                vec![]
            };
            let _ = ctx.run_ui(RawInput { events, focused: true, ..Default::default() }, |ui| {
                super::whole_words(ui.ctx());
                let mut out = TextEdit::singleline(&mut s).id(id).show(ui);
                if k == 0 {
                    ui.memory_mut(|m| m.request_focus(id));
                    let end = out.galley.end().index.0;
                    out.state.cursor.set_char_range(Some(text::CCursorRange::one(text::CCursor::new(at.min(end)))));
                    out.state.store(ui.ctx(), id);
                }
            });
        }
        s
    }

    #[test]
    fn the_next_word_goes_and_the_end_of_an_arabic_text_is_safe() {
        assert_eq!(after("bonjour à tous", 0), " à tous");
        assert_eq!(after("bonjour à tous", 10), "bonjour à ");
        for t in ["مم", "٣-", "\u{200F}م", "fin"] {
            assert_eq!(after(t, 99), t);
        }
    }
}
