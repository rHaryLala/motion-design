//! Monter une vidéo par son texte : la page des paroles, ce qu'on y choisit, et ce qu'on en retire ou y remet.

use crate::app::App;
use crate::doc::Doc;
use motion_core::script::{Bit, Kind};
use motion_core::{Lost, Project, Script, Source};
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Une voix écrite, et ce qu'on en entend dans la vidéo.
#[derive(Clone)]
pub struct Page {
    pub of: Source,
    pub script: Arc<Script>,
    /// L'instant de la vidéo où passe chaque morceau. Rien : il est retiré.
    pub times: Vec<Option<f64>>,
}

impl Page {
    pub fn new(p: &Project, of: Source) -> Option<Page> {
        let script = p.script_of(of)?.clone();
        let times = p.script_times(of, &script);
        Some(Page { of, script, times })
    }

    pub fn heard(&self, i: usize) -> bool {
        self.times.get(i).is_some_and(Option::is_some)
    }

    fn bit(&self, i: usize) -> &Bit {
        &self.script.bits[i]
    }

    /// Le passage retiré autour de ce morceau.
    pub fn gap(&self, i: usize) -> RangeInclusive<usize> {
        let back = (0..i).rev().take_while(|k| !self.heard(*k)).last().unwrap_or(i);
        let on = (i + 1..self.times.len()).take_while(|k| !self.heard(*k)).last().unwrap_or(i);
        back..=on
    }

    /// La phrase autour de ce mot, jusqu'au point.
    pub fn sentence(&self, i: usize) -> RangeInclusive<usize> {
        let ends = |k: usize| self.bit(k).text.trim_end_matches(['»', '"', ')', ' ']).ends_with(['.', '!', '?', '…']);
        let word = |k: &usize| self.bit(*k).kind == Kind::Word;
        let from = (0..i).rev().take_while(|k| !ends(*k)).filter(word).last().unwrap_or(i);
        let to = if ends(i) { i } else { (i + 1..self.times.len()).find(|k| ends(*k)).unwrap_or(self.times.len() - 1) };
        from..=to.max(i)
    }

    /// Ce qui part quand on retire ces morceaux. Une phrase entre deux blancs emporte celui qui la suit : il n'en reste
    /// pas deux de suite.
    pub fn taken(&self, r: RangeInclusive<usize>) -> Vec<usize> {
        let (a, b) = (*r.start(), *r.end());
        let blank = |i: usize| self.bit(i).kind == Kind::Hush;
        let before = (0..a).rev().find(|i| self.heard(*i)).is_none_or(blank);
        let next = b + 1;
        let more = before && next < self.times.len() && self.heard(next) && blank(next) && !blank(b);
        let all = a..=if more { next } else { b };
        all.filter(|i| self.heard(*i)).collect()
    }

    /// Les blancs encore dans la vidéo qui durent au moins `least` secondes. Ceux où un titre ou un bruitage est posé
    /// restent.
    pub fn blanks(&self, p: &Project, least: f64) -> Vec<usize> {
        let fits = |i: &usize| {
            let b = self.bit(*i);
            b.kind == Kind::Hush && b.len() >= least && self.heard(*i) && !p.holds(self.of, [b.from, b.to])
        };
        (0..self.times.len()).filter(fits).collect()
    }

    pub fn long(&self, which: &[usize]) -> f64 {
        which.iter().map(|i| self.bit(*i).len()).sum()
    }
}

impl Doc {
    /// Ce qu'on a entendu dans un fichier vaut pour toutes les étapes d'annulation : revenir en arrière ne fait pas
    /// réécouter.
    pub fn learn(&mut self, of: Source, script: Script) {
        let script = Arc::new(script);
        for p in self.steps() {
            p.scripts.insert(of.file(), script.clone());
        }
    }

    pub fn cut_words(&mut self, page: &Page, which: &[usize]) -> Result<Lost, &'static str> {
        self.commit();
        self.keep_rows();
        let done = self.project.cut_voice(page.of, &page.script.spans(which));
        self.sel = None;
        self.commit();
        done
    }

    /// Remet ces morceaux. Rend l'instant de la vidéo où passe le premier.
    pub fn restore_words(&mut self, page: &Page, which: &[usize]) -> Result<f64, &'static str> {
        self.commit();
        self.keep_rows();
        let parts = page.script.spans(which);
        let mut first = Err("Ce passage est déjà dans la vidéo");
        for x in &parts {
            first = first.or(self.project.bring_back(page.of, *x));
        }
        self.sel = None;
        self.commit();
        first
    }
}

impl App {
    /// Ouvre la page des paroles de cette voix. Pas encore écoutée, elle l'est maintenant.
    pub fn open_words(&mut self, of: Source) {
        self.outside();
        self.library.tab = crate::ui::library::Tab::Words;
        self.words.of = Some(of);
        self.words.sel = None;
        self.words.hush = None;
        if self.doc.project.whole_script(of).is_none() {
            self.write_words(of);
        }
    }

    /// Retire ce qui est choisi dans la page. Faux si rien ne l'est.
    pub fn drop_words(&mut self) -> bool {
        let Some((page, r)) = self.words.page.clone().zip(self.words.range()) else { return false };
        let which = page.taken(r);
        if which.is_empty() {
            return false;
        }
        self.cut_page(&page, &which);
        true
    }

    pub fn cut_page(&mut self, page: &Page, which: &[usize]) {
        match self.doc.cut_words(page, which) {
            Ok(l) => {
                self.words.sel = None;
                self.words.hush = None;
                self.seek(l.at);
                let undo = crate::keys::say("Ctrl+Z pour annuler.");
                let what = match &l.names[..] {
                    [] => undo.into(),
                    [one] => format!("« {one} » n'était posé que là : il est parti aussi. {undo}"),
                    all => format!("{} éléments posés là sont partis aussi. {undo}", all.len()),
                };
                self.say(format!("{} en moins. {what}", span(l.gone)));
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn restore_page(&mut self, page: &Page, which: &[usize]) {
        match self.doc.restore_words(page, which) {
            Ok(t) => {
                self.words.sel = None;
                self.seek(t);
                self.say("Passage remis à sa place");
            }
            Err(e) => self.fail(e),
        }
    }
}

/// « 4,2 s », ou « 1 min 05 ».
pub fn span(s: f64) -> String {
    if s < 59.95 { format!("{s:.1} s").replace('.', ",") } else { format!("{} min {:02}", (s / 60.0) as u32, (s % 60.0) as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::{Aspect, Audio, Sound};

    fn bit(kind: Kind, text: &str, from: f64, to: f64) -> Bit {
        Bit { kind, text: text.into(), from, to, said: [from, to] }
    }

    /// « Bonjour à tous. » (blanc) « Euh voilà. » (blanc) « Merci. »
    fn doc() -> (Doc, Source) {
        let mut p = Project::blank(Aspect::Wide).unrolled();
        p.scenes[0].layers.clear();
        let a = Arc::new(Audio::decode("voix", motion_core::audio::wav(&vec![[0, 0]; 80_000], 8_000)).unwrap());
        let id = p.keep_audio(a.clone());
        let s = p.new_id();
        p.sounds.push(Sound::new(s, id, &a, 0.0));
        p.fit_length();
        let mut d = Doc::new(p, None);
        use Kind::*;
        let bits = vec![
            bit(Word, "Bonjour", 0.0, 1.0),
            bit(Word, "à", 1.0, 1.5),
            bit(Word, "tous.", 1.5, 2.5),
            bit(Hush, "", 2.5, 4.0),
            bit(Word, "Euh", 4.0, 5.0),
            bit(Word, "voilà.", 5.0, 6.0),
            bit(Hush, "", 6.0, 6.5),
            bit(Word, "Merci.", 6.5, 10.0),
        ];
        let of = Source::Sound(id);
        d.learn(of, Script { span: [0.0, 10.0], bits });
        (d, of)
    }

    fn page(d: &Doc, of: Source) -> Page {
        Page::new(&d.project, of).unwrap()
    }

    fn heard(p: &Page) -> Vec<usize> {
        (0..p.times.len()).filter(|i| p.heard(*i)).collect()
    }

    #[test]
    fn a_sentence_goes_with_one_of_its_blanks_and_comes_back_in_one_click() {
        let (mut d, of) = doc();
        let p = page(&d, of);
        assert_eq!((p.sentence(4), p.sentence(1), p.sentence(7)), (4..=5, 0..=2, 7..=7));
        let which = p.taken(4..=5);
        assert_eq!(which, [4, 5, 6]);
        // Au milieu d'une phrase, rien de plus ne part.
        assert_eq!((p.taken(1..=1), p.taken(3..=3)), (vec![1], vec![3]));
        assert_eq!(d.cut_words(&p, &which).unwrap().gone, 2.5);
        let p = page(&d, of);
        assert_eq!((heard(&p), p.gap(5), p.times[7]), (vec![0, 1, 2, 3, 7], 4..=6, Some(4.0)));
        assert_eq!(d.restore_words(&p, &p.gap(5).collect::<Vec<_>>()), Ok(4.0));
        assert_eq!(heard(&page(&d, of)).len(), 8);
        assert_eq!((d.project.sounds.len(), d.project.duration()), (1, 10.0));
        // Chaque geste est une étape, et l'écoute n'en est pas une.
        d.undo();
        assert_eq!(d.project.duration(), 7.5);
        d.undo();
        d.undo();
        assert!(d.project.duration() == 10.0 && d.project.script_of(of).is_some());
    }

    #[test]
    fn blanks_leave_together_except_those_that_carry_something() {
        let (mut d, of) = doc();
        let p = page(&d, of);
        assert_eq!((p.blanks(&d.project, 0.4), p.blanks(&d.project, 1.0)), (vec![3, 6], vec![3]));
        let shape = motion_core::Kind::Shape(motion_core::ShapeProps::new(motion_core::ShapeKind::Rect, 10.0, 10.0));
        let id = d.project.new_id();
        d.project.scenes[0].layers.push(motion_core::Layer::new(id, "Titre", shape, 2.8, 3.8));
        assert_eq!(p.blanks(&d.project, 0.4), [6]);
        // À la main, on peut quand même le retirer : le titre part avec, et on le dit.
        assert_eq!(d.cut_words(&p, &[3]).unwrap().names, ["Titre"]);
    }

    #[test]
    fn a_length_is_said_simply() {
        assert_eq!((span(4.24), span(59.99), span(65.0)), ("4,2 s".into(), "0 min 59".into(), "1 min 05".into()));
    }
}
