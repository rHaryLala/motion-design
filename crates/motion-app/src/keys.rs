//! Le clavier. Les touches de Premiere Pro et d'After Effects marchent toutes les deux en même temps : là où elles se
//! contredisent, ce qui est choisi tranche.

use crate::app::{App, Dialog, Pick};
use eframe::egui::{Context, Event, Key, Modifiers, Popup};
use motion_core::captions::Edge;
use std::borrow::Cow;

/// Ce qu'une touche demande.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Save,
    SaveAs,
    Open,
    Import,
    Export,
    Undo,
    Redo,
    Duplicate,
    Delete,
    /// Ne plus rien choisir, et quitter la lame.
    Leave,
    None,
    /// Choisir tous les clips.
    All,
    /// L'outil qui choisit tout ce qui suit.
    After,
    /// Lier ce qui est choisi, ou le délier.
    Link,
    /// Fusionner les calques choisis en un bloc, ou défaire ce bloc.
    Merge,
    Unmerge,
    /// Décaler ce qui est choisi de tant d'images, ou de tant de pistes.
    Nudge(f64),
    Rise(i32),
    Toggle,
    /// J, K et L : reculer, arrêter, lire.
    Back,
    Stop,
    Forward,
    Start,
    End,
    /// Flèches : déplacer le calque choisi, sinon changer d'image ou de coupe.
    Arrow(f32, f32),
    /// Tant d'images plus loin.
    Frames(f64),
    Cut,
    /// Couper tout ce qui passe sous la tête de lecture.
    CutAll,
    Blade(bool),
    /// Rogner ce côté jusqu'à la tête de lecture.
    Trim(Edge),
    /// Amener ce côté à la tête de lecture.
    Bring(Edge),
    /// Aller à ce côté.
    Reach(Edge),
    /// Montrer un réglage.
    Show(&'static [&'static str]),
    Soften,
    /// Changer l'ordre des calques : d'un rang, ou tout au bout.
    Raise(bool),
    Lower(bool),
    Rename,
    /// Grossir la timeline de tant ; rien : la voir en entier.
    Zoom(Option<f32>),
}

/// Ce que demande cette touche, exactement avec ces touches tenues.
pub fn act(key: Key, m: Modifiers) -> Option<Do> {
    use Do::*;
    // AltGr arrive comme Ctrl+Alt : sur un clavier français, il ne sert qu'à écrire « [ », « ] » et « \ ».
    let typed = m.command && m.alt && matches!(key, Key::OpenBracket | Key::CloseBracket | Key::Backslash);
    let (ctrl, alt) = if typed { (false, false) } else { (m.command, m.alt) };
    let far = if m.shift { 10.0 } else { 1.0 };
    Some(match (ctrl, alt, m.shift, key) {
        (true, false, false, Key::S) => Save,
        (true, false, true, Key::S) => SaveAs,
        (true, false, false, Key::O) => Open,
        (true, false, false, Key::I) => Import,
        (true, false, false, Key::E | Key::M) => Export,
        (true, false, false, Key::Z) => Undo,
        (true, false, true, Key::Z) | (true, false, false, Key::Y) => Redo,
        (true, false, false, Key::D) => Duplicate,
        (true, false, false, Key::K) | (true, false, true, Key::D) => Cut,
        (true, false, true, Key::K) => CutAll,
        (true, false, false, Key::A) => All,
        (true, false, true, Key::A) => None,
        (true, false, false, Key::L) => Link,
        // Ctrl+Maj+C : la précomposition d'After Effects.
        (true, false, false, Key::G) | (true, false, true, Key::C) => Merge,
        (true, false, true, Key::G) => Unmerge,
        (false, true, _, Key::ArrowLeft) => Nudge(if m.shift { -5.0 } else { -1.0 }),
        (false, true, _, Key::ArrowRight) => Nudge(if m.shift { 5.0 } else { 1.0 }),
        (false, true, _, Key::ArrowUp) => Rise(1),
        (false, true, _, Key::ArrowDown) => Rise(-1),
        (true, false, far, Key::CloseBracket) => Raise(far),
        (true, false, far, Key::OpenBracket) => Lower(far),
        (false, true, _, Key::OpenBracket) => Trim(Edge::Start),
        (false, true, _, Key::CloseBracket) => Trim(Edge::End),
        // Sur certains claviers, « + » et « \ » demandent Maj.
        (false, false, _, Key::Plus | Key::Equals) => Zoom(Some(1.4)),
        (false, false, _, Key::Minus) => Zoom(Some(1.0 / 1.4)),
        (false, false, _, Key::Backslash) => Zoom(Option::None),
        (false, false, _, Key::OpenBracket) => Bring(Edge::Start),
        (false, false, _, Key::CloseBracket) => Bring(Edge::End),
        (false, false, _, Key::Delete | Key::Backspace) => Delete,
        (false, false, _, Key::ArrowLeft) => Arrow(-far, 0.0),
        (false, false, _, Key::ArrowRight) => Arrow(far, 0.0),
        (false, false, _, Key::ArrowUp) => Arrow(0.0, -far),
        (false, false, _, Key::ArrowDown) => Arrow(0.0, far),
        (false, false, _, Key::PageUp) => Frames(-far as f64),
        (false, false, _, Key::PageDown) => Frames(far as f64),
        (false, false, false, k) => match k {
            Key::Space => Toggle,
            Key::Escape => Leave,
            Key::Home => Start,
            Key::End => End,
            Key::Enter => Rename,
            Key::J => Back,
            Key::K => Stop,
            Key::L => Forward,
            Key::C => Blade(true),
            Key::A => After,
            Key::V => Blade(false),
            Key::Q => Trim(Edge::Start),
            Key::W => Trim(Edge::End),
            Key::I => Reach(Edge::Start),
            Key::O => Reach(Edge::End),
            Key::P => Show(&["Position", "Écart", "Hauteur"]),
            Key::S => Show(&["Échelle", "Taille"]),
            Key::R => Show(&["Rotation"]),
            Key::T => Show(&["Opacité"]),
            Key::F9 => Soften,
            _ => return Option::None,
        },
        _ => return Option::None,
    })
}

/// Un texte de l'interface, avec le nom que les touches ont sur cet ordinateur.
pub fn say(text: &str) -> Cow<'_, str> {
    if cfg!(target_os = "macos") { Cow::Owned(on_mac(text)) } else { Cow::Borrowed(text) }
}

fn on_mac(text: &str) -> String {
    if text == "Suppr" {
        return "Retour arrière".into();
    }
    let names = [("Ctrl", "Cmd"), ("Alt+", "Option+"), ("de l'Explorateur", "du Finder"), ("l'Explorateur", "le Finder")];
    names.iter().fold(text.into(), |t, (a, b)| t.replace(a, b))
}

impl Do {
    /// Une touche gardée enfoncée recommence.
    fn repeats(self) -> bool {
        matches!(self, Do::Undo | Do::Redo | Do::Arrow(..) | Do::Frames(_) | Do::Zoom(_) | Do::Back | Do::Nudge(_) | Do::Rise(_))
    }

    /// Déplace petit à petit.
    fn slides(self) -> bool {
        matches!(self, Do::Arrow(..) | Do::Nudge(_) | Do::Rise(_))
    }

    /// Marche aussi pendant qu'on écrit.
    fn always(self) -> bool {
        matches!(self, Do::Save | Do::SaveAs | Do::Open | Do::Export)
    }
}

impl App {
    pub fn shortcuts(&mut self, ctx: &Context) {
        let busy = ctx.egui_wants_keyboard_input() || self.dialog != Dialog::None;
        // Un menu ouvert se ferme d'abord.
        let menu = Popup::is_any_open(ctx);
        let mut todo = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key { key, pressed: true, repeat, modifiers, .. } = e else { return true };
                let Some(d) = act(*key, *modifiers).filter(|d| !busy || d.always()) else { return true };
                if d == Do::Leave && menu {
                    return true;
                }
                if !repeat || d.repeats() {
                    todo.push(d);
                }
                false
            });
        });
        if busy {
            crate::ui::field::whole_words(ctx);
        }
        let free = !menu && !ctx.input(|i| i.pointer.any_down());
        for d in todo {
            if free {
                self.new_step(Some(d));
            }
            if self.color.open { self.perform_grading(d) } else { self.perform(d) }
        }
        if busy {
            return;
        }
        // Le système transforme Ctrl+C / Ctrl+V en événements à part.
        let (copy, cut, paste) = ctx.input(|i| {
            let has = |f: fn(&Event) -> bool| i.events.iter().any(f);
            (
                has(|e| matches!(e, Event::Copy)),
                has(|e| matches!(e, Event::Cut)),
                has(|e| matches!(e, Event::Paste(_) | Event::PasteImage(_))),
            )
        });
        if free && (cut || paste || copy) {
            self.new_step(None);
        }
        if self.color.open {
            if copy {
                self.copy_grade();
            } else if paste {
                self.paste_grade();
            }
            return;
        }
        if copy || cut {
            self.copy(ctx);
        }
        if cut {
            self.doc.delete(self.time);
        }
        if paste {
            self.paste();
        }
    }

    /// Deux touches frappées vite s'annulent l'une après l'autre. Seuls des décalages qui se suivent n'en font qu'un.
    fn new_step(&mut self, d: Option<Do>) {
        let slides = d.is_some_and(Do::slides);
        if !(slides && self.sliding) {
            self.doc.settle_captions();
            self.doc.commit();
        }
        self.sliding = slides;
    }

    pub fn perform(&mut self, d: Do) {
        let (now, frame) = (self.time, self.frame_len());
        match d {
            Do::Save => self.save(false),
            Do::SaveAs => self.save(true),
            Do::Open => self.ask_open(),
            Do::Import => self.ask_media(None, Pick::Both),
            Do::Export => self.open_export(),
            Do::Undo => {
                self.doc.undo();
                self.seek(self.time);
            }
            Do::Redo => {
                self.doc.redo();
                self.seek(self.time);
            }
            Do::Duplicate => self.doc.duplicate(),
            // Des mots choisis dans la page des paroles, et rien dans la timeline.
            Do::Delete if self.words_held() => _ = self.drop_words(),
            Do::Delete => self.doc.delete(self.time),
            Do::Leave if self.words_held() => (self.words.sel, self.words.hush) = (None, None),
            Do::Leave => {
                let blade = std::mem::take(&mut self.timeline.blade) | std::mem::take(&mut self.timeline.after);
                let star = self.stage.star.take().map(|s| s.0);
                if self.stage.pick.take().or(self.stage.aim.take()).or(star).is_none() && !blade && self.doc.sel.take().is_none() && self.doc.inside() {
                    self.close_block();
                }
            }
            Do::None => self.doc.sel = None,
            Do::Toggle => self.toggle_play(),
            Do::Stop if self.play.is_some() => self.toggle_play(),
            Do::Back | Do::Stop if self.play.is_none() && self.doc.has_keys() => {
                let to = self.doc.next_key(now, d == Do::Stop, frame);
                to.into_iter().for_each(|t| self.seek(t));
            }
            Do::Stop => {}
            Do::Back => {
                let on = self.reading();
                self.seek(now - 1.0);
                if on {
                    self.toggle_play();
                }
            }
            Do::Forward if self.play.is_none() => self.toggle_play(),
            Do::Forward => {}
            Do::Start => self.seek(0.0),
            Do::End => self.seek(self.doc.project.duration()),
            Do::Arrow(x, y) => self.arrow(x, y),
            Do::Frames(n) => self.seek(now + n * frame),
            Do::Cut => self.split(),
            // Caméra choisie, C passe d'un outil à l'autre, comme dans After Effects.
            Do::Blade(true) if self.doc.camera().is_some() => self.stage.tool = self.stage.tool.next(),
            Do::Blade(on) => (self.timeline.blade, self.timeline.after) = (on, false),
            Do::After => (self.timeline.blade, self.timeline.after) = (false, !self.timeline.after),
            Do::All => self.doc.choose_all(),
            Do::Link => self.link(),
            Do::Merge => self.merge(),
            Do::Unmerge => self.unmerge(),
            Do::CutAll => {
                self.doc.cut_through(now);
            }
            Do::Nudge(n) => self.on_choice(|a| _ = a.doc.shift(n * frame, 0)),
            Do::Rise(n) => self.on_choice(|a| _ = a.doc.shift(0.0, n)),
            Do::Trim(e) => self.on_choice(|a| a.doc.trim(e, now)),
            Do::Bring(e) => self.on_choice(|a| a.doc.bring(e, now)),
            Do::Reach(e) => {
                let to = self.doc.extent().map(|(a, b)| if e == Edge::Start { a } else { b - frame });
                self.on_choice(|a| to.into_iter().for_each(|t| a.seek(t)));
            }
            Do::Show(names) => self.on_choice(|a| a.show = Some(names)),
            Do::Soften => {
                let t = self.time;
                if !self.doc.soften(t, frame) {
                    self.fail("Place la tête de lecture sur une image clé du calque choisi");
                }
            }
            Do::Raise(far) => self.doc.stack(true, far),
            Do::Lower(far) => self.doc.stack(false, far),
            Do::Rename => self.timeline.rename(&self.doc),
            Do::Zoom(k) => self.timeline.zoom_by = Some(k),
        }
    }

    /// Dans l'étalonnage, la timeline ne se voit pas : aucune touche ne doit y couper ou déplacer quelque chose.
    fn perform_grading(&mut self, d: Do) {
        match d {
            Do::Save | Do::SaveAs | Do::Open | Do::Export | Do::Undo | Do::Redo | Do::Toggle | Do::Back | Do::Stop | Do::Forward | Do::Start | Do::End | Do::Frames(_) => self.perform(d),
            Do::Arrow(x, _) if x != 0.0 => self.perform(Do::Frames(x as f64)),
            Do::Leave => self.leave_grading(),
            Do::Delete => self.erase_shape(),
            _ => {}
        }
    }

    fn on_choice(&mut self, f: impl FnOnce(&mut App)) {
        if self.doc.extent().is_some() {
            f(self);
        } else {
            self.fail("Choisis d'abord un calque, un son ou un sous-titre");
        }
    }

    fn arrow(&mut self, x: f32, y: f32) {
        let (t, rec) = (self.time, self.rec);
        if self.doc.layer().is_some() || self.doc.crowd() {
            for (id, p) in self.doc.followers_of_hand(self.time) {
                self.doc.place(id, motion_core::vec2(p.x + x, p.y + y), self.time, rec);
            }
            if let Some(l) = self.doc.layer_mut().filter(|l| !l.locked) {
                let lt = t - l.start;
                let p = l.pos.at(lt);
                l.pos.set(lt, motion_core::vec2(p.x + x, p.y + y), rec);
            }
        } else if x != 0.0 {
            self.seek(self.time + x as f64 * self.frame_len());
        } else {
            let half = self.frame_len() / 2.0;
            let cuts = self.doc.cuts();
            let to = match y > 0.0 {
                true => cuts.iter().copied().find(|c| *c > self.time + half),
                false => cuts.iter().copied().rfind(|c| *c < self.time - half),
            };
            to.into_iter().for_each(|c| self.seek(c));
            if self.doc.caption().is_some() {
                // Le sous-titre où l'on arrive devient celui qu'on corrige.
                self.doc.pick_near(self.time + half);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_gets_its_own_words() {
        assert_eq!(on_mac("Ctrl+K coupe. Alt+molette zoome."), "Cmd+K coupe. Option+molette zoome.");
        assert_eq!(on_mac("Suppr"), "Retour arrière");
        assert_eq!(on_mac("Supprimer le fond"), "Supprimer le fond");
        assert_eq!(on_mac("Glisse-le de l'Explorateur, ou depuis l'Explorateur."), "Glisse-le du Finder, ou depuis le Finder.");
    }

    #[test]
    fn the_keys_learned_elsewhere_do_the_same_here() {
        let (no, ctrl, shift, alt) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::ALT);
        // Premiere Pro.
        assert_eq!(act(Key::K, ctrl), Some(Do::Cut));
        assert_eq!(act(Key::C, no), Some(Do::Blade(true)));
        assert_eq!(act(Key::V, no), Some(Do::Blade(false)));
        assert_eq!(act(Key::Q, no), Some(Do::Trim(Edge::Start)));
        assert_eq!(act(Key::W, no), Some(Do::Trim(Edge::End)));
        assert_eq!(act(Key::M, ctrl), Some(Do::Export));
        assert_eq!(act(Key::I, ctrl), Some(Do::Import));
        assert_eq!([act(Key::A, ctrl), act(Key::A, ctrl | shift), act(Key::A, no)], [Some(Do::All), Some(Do::None), Some(Do::After)]);
        assert_eq!([act(Key::L, ctrl), act(Key::K, ctrl | shift)], [Some(Do::Link), Some(Do::CutAll)]);
        assert_eq!([act(Key::G, ctrl), act(Key::C, ctrl | shift), act(Key::G, ctrl | shift)], [Some(Do::Merge), Some(Do::Merge), Some(Do::Unmerge)]);
        assert_eq!([act(Key::ArrowLeft, alt), act(Key::ArrowRight, alt | shift)], [Some(Do::Nudge(-1.0)), Some(Do::Nudge(5.0))]);
        assert_eq!([act(Key::ArrowUp, alt), act(Key::ArrowDown, alt)], [Some(Do::Rise(1)), Some(Do::Rise(-1))]);
        // After Effects.
        assert_eq!(act(Key::D, ctrl | shift), Some(Do::Cut));
        assert_eq!(act(Key::OpenBracket, no), Some(Do::Bring(Edge::Start)));
        assert_eq!(act(Key::CloseBracket, alt), Some(Do::Trim(Edge::End)));
        assert_eq!(act(Key::OpenBracket, ctrl), Some(Do::Lower(false)));
        assert_eq!(act(Key::CloseBracket, ctrl | shift), Some(Do::Raise(true)));
        assert!(matches!(act(Key::S, no), Some(Do::Show(n)) if n[0] == "Échelle"));
        assert_eq!(act(Key::F9, no), Some(Do::Soften));
        assert_eq!(act(Key::PageUp, shift), Some(Do::Frames(-10.0)));
    }

    #[test]
    fn held_keys_make_different_requests() {
        let (no, ctrl, shift, alt) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::ALT);
        assert_eq!([act(Key::S, ctrl), act(Key::S, ctrl | shift)], [Some(Do::Save), Some(Do::SaveAs)]);
        assert_eq!([act(Key::Z, ctrl), act(Key::Z, ctrl | shift)], [Some(Do::Undo), Some(Do::Redo)]);
        assert_eq!([act(Key::ArrowLeft, no), act(Key::ArrowLeft, shift)], [Some(Do::Arrow(-1.0, 0.0)), Some(Do::Arrow(-10.0, 0.0))]);
        // Ctrl+C reste au système, et Alt+une lettre ne fait rien.
        assert_eq!([act(Key::C, ctrl), act(Key::V, ctrl), act(Key::S, alt)], [None; 3]);
        // Sur un clavier français, les crochets s'écrivent avec AltGr et « + » avec Maj.
        assert_eq!(act(Key::OpenBracket, ctrl | alt), Some(Do::Bring(Edge::Start)));
        assert_eq!(act(Key::Plus, shift), act(Key::Plus, no));
    }
}
