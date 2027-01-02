//! Corriger ce que l'écoute a mal écrit, avec l'aide d'une IA : la demande à lui donner, sa réponse, et les mots
//! remplacés là où ils sont dits.

use super::{Source, cut::ends, plain, slot, spread};
use crate::listen::Heard;
use crate::model::Project;
use crate::script::{Bit, Kind, Script};
use crate::text;
use std::ops::Range;
use std::sync::Arc;

/// Une phrase dite, telle qu'elle est écrite aujourd'hui.
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub of: Option<Source>,
    /// Ses mots, au temps de la voix.
    pub words: Vec<Heard>,
    /// Là où elle passe dans la vidéo.
    pub start: f64,
    pub end: f64,
}

/// Ce qui demande de regarder deux fois.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    Much,
    Number,
    Sense,
}

impl Doubt {
    pub fn label(self) -> &'static str {
        match self {
            Doubt::Much => "change presque toute la phrase",
            Doubt::Number => "change un nombre",
            Doubt::Sense => "peut changer le sens",
        }
    }
}

/// Une phrase corrigée.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub phrase: Phrase,
    pub text: String,
    pub doubt: Option<Doubt>,
}

const ASK: &str = "Voici les sous-titres d'une vidéo, phrase par phrase.";
/// Une phrase sans point s'arrête quand même.
const ENDLESS: usize = 45;
const LOST: f64 = 3.0;

impl Phrase {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

impl Fix {
    /// La correction, sauf si elle ne change rien.
    pub(crate) fn new(phrase: Phrase, text: &str) -> Option<Fix> {
        let old = phrase.text();
        let text = text::words(text).join(" ");
        if text.is_empty() || text == old {
            return None;
        }
        let doubt = doubt(&old, &text);
        Some(Fix { phrase, text, doubt })
    }

    /// La phrase, morceau par morceau : l'ancien et le nouveau, pareils là où rien ne change.
    pub fn parts(&self) -> Vec<[String; 2]> {
        let new = text::words(&self.text);
        let old: Vec<&str> = self.phrase.words.iter().map(|w| w.text.as_str()).collect();
        pair(&old, &new).into_iter().map(|(a, b)| [old[a].join(" "), new[b].join(" ")]).collect()
    }
}

fn doubt(old: &str, new: &str) -> Option<Doubt> {
    let numbers = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(String::from).collect::<Vec<_>>();
    let nots = |s: &str| text::words(s).iter().filter(|w| ["pas", "jamais", "rien", "aucun", "aucune", "not", "never", "no"].contains(&plain(w).as_str())).count();
    let chars = |s: &str| plain(s).chars().map(String::from).collect::<Vec<_>>();
    let (a, b) = (chars(old), chars(new));
    if numbers(old) != numbers(new) {
        Some(Doubt::Number)
    } else if nots(old) != nots(new) {
        Some(Doubt::Sense)
    } else if a.len().max(b.len()) < 1500 && (super::common(&a, &b)[0][0] as usize) * 10 < a.len().max(b.len()) * 6 {
        Some(Doubt::Much)
    } else {
        None
    }
}

/// Ce que devient chaque suite de mots. Un mot ajouté ou retiré va avec son voisin : aucun côté n'est vide.
fn pair(old: &[&str], new: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    if old.is_empty() || new.is_empty() {
        return Vec::new();
    }
    let bare = |l: &[&str]| l.iter().map(|w| plain(w)).collect::<Vec<_>>();
    let (a, b) = (bare(old), bare(new));
    let best = super::common(&a, &b);
    let mut raw: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (i0, j0) = (i, j);
        while i < a.len() && j < b.len() && a[i] != b[j] {
            if best[i + 1][j] >= best[i][j + 1] { i += 1 } else { j += 1 }
        }
        if i == a.len() || j == b.len() {
            (i, j) = (a.len(), b.len());
        }
        if i > i0 || j > j0 {
            raw.push((i0..i, j0..j));
        }
        if i < a.len() && j < b.len() {
            raw.push((i..i + 1, j..j + 1));
            (i, j) = (i + 1, j + 1);
        }
    }
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (x, y) in raw {
        match out.last_mut() {
            Some(l) if x.is_empty() || y.is_empty() || l.0.is_empty() || l.1.is_empty() => (l.0.end, l.1.end) = (x.end, y.end),
            _ => out.push((x, y)),
        }
    }
    out
}

/// Les phrases d'un texte écouté.
pub(crate) fn said(of: Source, s: &Script, at: usize, to: f64) -> Phrase {
    let words: Vec<Heard> = s.bits[at..]
        .iter()
        .take_while(|b| b.from < to - 1e-6)
        .filter(|b| b.kind == Kind::Word)
        .map(|b| Heard { text: b.text.trim().into(), from: b.said[0], to: b.said[1] })
        .collect();
    let (start, end) = (words.first().map_or(0.0, |w| w.from), words.last().map_or(0.0, |w| w.to));
    Phrase { of: Some(of), words, start, end }
}

/// Le numéro et la phrase d'une ligne de réponse.
pub(crate) fn numbered(row: &str) -> Option<(usize, String)> {
    let row = row.trim().replace(['*', '`'], "");
    let row = row.trim_start_matches(['[', '|', '-', '•', '=', ' ', '(']);
    let n = row.len() - row.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let number = row[..n].parse().ok()?;
    let rest = row[n..].trim_start_matches([']', ')']).trim_start();
    // « 1. 12 | … » : le premier nombre ne fait que compter.
    if (rest.starts_with('.') || row[n..].starts_with(')'))
        && let Some((n, t)) = rest.trim_start_matches('.').split_once('|')
        && let Ok(n) = n.trim().trim_matches(['[', ']']).parse()
    {
        return Some((n, last(t)));
    }
    let cut = rest.trim_start_matches(['|', ':', '.', '-', '–', '—']);
    (cut.len() < rest.len() || row[n..].starts_with(']')).then(|| (number, last(cut)))
}

/// La phrase finale, quand la ligne montre l'ancienne puis la nouvelle.
fn last(s: &str) -> String {
    let s = s.rsplit(['|', '→']).map(str::trim).find(|t| !t.is_empty()).unwrap_or("");
    // L'heure recopiée de la demande.
    let s = match s.strip_prefix('(').and_then(|r| r.split_once(')')) {
        Some((t, r)) if t.contains(':') && t.chars().all(|c| c.is_ascii_digit() || c == ':') => r.trim(),
        _ => s,
    };
    s.into()
}

/// Enlève les guillemets que l'IA a mis autour, pas ceux de la phrase.
pub(crate) fn unquote<'a>(new: &'a str, old: &str) -> &'a str {
    for (a, b) in [('"', '"'), ('«', '»'), ('“', '”')] {
        if !old.trim_start().starts_with(a) && let Some(s) = new.strip_prefix(a).and_then(|s| s.strip_suffix(b)) {
            return s.trim();
        }
    }
    new
}

/// Ce qu'une IA doit respecter en corrigeant.
pub(crate) const RULES: &str = "\
- corrige seulement ce que le logiciel a mal entendu, d'après le sens de la phrase et du reste, les noms propres, les références bibliques, l'orthographe et la ponctuation ;\n\
- garde les mots de la personne, même maladroits : ne reformule pas, ne résume pas, ne traduis pas, n'ajoute rien ;\n\
- si tu n'es pas sûr de ce qui a été dit, laisse la phrase comme elle est.";

/// La demande à donner à une IA.
pub fn question(all: &[Phrase]) -> String {
    let mut out = format!(
        "{ASK} Le numéro de la phrase est entre crochets. Un logiciel les a écrits en écoutant la voix, et il a mal entendu \
         certains mots. Corrige-les :\n\n{RULES}\n\n\
         Réponds seulement avec les phrases que tu changes, une par ligne, entières, sous cette forme : numéro, barre verticale, \
         phrase corrigée. Par exemple :\n12 | Pourquoi as-tu encore peur ?\n\
         S'il n'y a rien à changer, réponds seulement : Rien à corriger\n\nLes phrases :\n"
    );
    for (i, p) in all.iter().enumerate() {
        out += &format!("[{}] {}\n", i + 1, p.text());
    }
    out
}

/// Les corrections qu'une IA propose. Vide : elle n'a rien trouvé à changer.
pub fn answer(all: &[Phrase], given: &str) -> Result<Vec<Fix>, String> {
    if given.contains(ASK) {
        return Err("C'est le texte à envoyer à l'IA, pas sa réponse. Colle-le chez elle, puis copie ce qu'elle répond.".into());
    }
    let rows: Vec<_> = given.lines().filter_map(numbered).filter(|(n, t)| *n >= 1 && *n <= all.len() && !t.is_empty()).collect();
    if rows.is_empty() {
        let low = given.to_lowercase();
        if low.contains("rien à c") || low.contains("nothing to") {
            return Ok(Vec::new());
        }
        return Err("Je ne trouve pas de phrase corrigée dans ce texte. Copie toute la réponse de l'IA, puis colle-la ici.".into());
    }
    let mut seen = vec![false; all.len()];
    let mut out: Vec<(usize, Fix)> = Vec::new();
    for (n, t) in rows {
        let p = &all[n - 1];
        if !std::mem::replace(&mut seen[n - 1], true)
            && let Some(f) = Fix::new(p.clone(), unquote(&t, &p.text()))
        {
            out.push((n, f));
        }
    }
    out.sort_by_key(|f| f.0);
    Ok(out.into_iter().map(|f| f.1).collect())
}

/// Un mot là où il est écrit.
struct Place {
    at: [f64; 2],
    plain: String,
    /// Ce qu'il devient.
    new: Option<Vec<String>>,
}

/// Note ce que deviennent les mots. Ceux qui ne sont plus les mêmes restent comme ils sont.
fn mark(all: &mut [Place], f: &Fix) -> bool {
    let new = text::words(&f.text);
    let old: Vec<&str> = f.phrase.words.iter().map(|w| w.text.as_str()).collect();
    let mut done = false;
    for (a, b) in pair(&old, &new) {
        if old[a.clone()] == new[b.clone()] {
            continue;
        }
        let here = &f.phrase.words[a.clone()];
        let same = |i: usize| {
            all.get(i..i + here.len()).is_some_and(|l| {
                l.iter().zip(here).all(|(p, w)| p.new.is_none() && p.plain == plain(&w.text) && ((p.at[0] + p.at[1]) - (w.from + w.to)).abs() < 0.3)
            })
        };
        let Some(i) = (0..all.len()).find(|i| same(*i)) else { continue };
        let (n, m) = (a.len(), b.len());
        for k in 0..n {
            all[i + k].new = Some(new[b.start + k * m / n..b.start + (k + 1) * m / n].iter().map(|w| w.to_string()).collect());
        }
        done = true;
    }
    done
}

impl Project {
    /// Ce qui est dit dans la vidéo, phrase par phrase : les sous-titres, ou à défaut le texte écouté.
    pub fn phrases(&self) -> Vec<Phrase> {
        let mut out: Vec<Phrase> = Vec::new();
        if let Some(t) = self.captions.as_ref().filter(|t| !t.items.is_empty()) {
            let mut seen = std::collections::HashSet::new();
            let shown = self.subtitles();
            // Un sous-titre coupé en deux par le montage n'est lu qu'une fois.
            for s in shown.iter().filter(|s| seen.insert(s.id)) {
                let Some(c) = t.get(s.id).filter(|c| !c.text.trim().is_empty()) else { continue };
                let words = text::words(&c.text).into_iter().zip(&c.said).map(|(w, at)| Heard { text: w.into(), from: at[0], to: at[1] });
                let open = out.last_mut().filter(|p| {
                    let end = p.words.last();
                    p.of.is_some() && p.of == c.of && p.words.len() < ENDLESS && end.is_some_and(|w| !ends(&w.text) && (c.from - w.to).abs() < LOST)
                });
                match open {
                    Some(p) => {
                        p.words.extend(words);
                        p.end = s.end;
                    }
                    None => out.push(Phrase { of: c.of, words: words.collect(), start: s.start, end: s.end }),
                }
            }
            return out;
        }
        for of in self.voices() {
            let Some(s) = self.script_of(of) else { continue };
            let here = self.script_times(of, s);
            for (at, to) in crate::shorts::sentences(s, &|i| here[i].is_some()) {
                let mut p = said(of, s, at, to);
                let start = here[at].unwrap_or_default();
                (p.start, p.end) = (start, start + p.end - p.start);
                out.push(p);
            }
        }
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        out
    }

    /// Corrige ces phrases dans les sous-titres et dans le texte écouté. Chaque mot reste là où il est dit. Renvoie
    /// le nombre de phrases corrigées.
    pub fn correct(&mut self, fixes: &[Fix]) -> usize {
        let mut done = vec![false; fixes.len()];
        let mut voices: Vec<Option<Source>> = Vec::new();
        fixes.iter().for_each(|f| if !voices.contains(&f.phrase.of) { voices.push(f.phrase.of) });
        for of in voices {
            let own = || fixes.iter().enumerate().filter(|(_, f)| f.phrase.of == of);
            if let Some(t) = &mut self.captions {
                let mut order: Vec<usize> = (0..t.items.len()).filter(|i| t.items[*i].of == of).collect();
                order.sort_by(|a, b| t.items[*a].from.total_cmp(&t.items[*b].from));
                let mut all: Vec<Place> = Vec::new();
                let mut runs: Vec<(usize, Range<usize>)> = Vec::new();
                for i in order {
                    let c = &t.items[i];
                    let from = all.len();
                    all.extend(text::words(&c.text).into_iter().zip(&c.said).map(|(w, at)| Place { at: *at, plain: plain(w), new: None }));
                    runs.push((i, from..all.len()));
                }
                own().for_each(|(k, f)| done[k] |= mark(&mut all, f));
                for (i, r) in runs {
                    if all[r.clone()].iter().all(|p| p.new.is_none()) {
                        continue;
                    }
                    let c = &mut t.items[i];
                    let mut text = c.text.clone();
                    let slots: Vec<Range<usize>> = text::words(&c.text).into_iter().map(|w| slot(&c.text, w)).collect();
                    for (p, s) in all[r].iter().zip(slots).rev() {
                        if let Some(new) = &p.new {
                            text.replace_range(s, &new.join(" "));
                        }
                    }
                    // Les retours à la ligne voulus restent.
                    let rows: Vec<String> = text.split('\n').map(|l| text::words(l).join(" ")).filter(|l| !l.is_empty()).collect();
                    c.write(&rows.join("\n"));
                }
                t.items.retain(|c| c.of != of || !c.text.trim().is_empty());
            }
            let Some(s) = of.and_then(|of| self.scripts.get_mut(&of.file())) else { continue };
            let word = |b: &&Bit| b.kind == Kind::Word;
            let mut all: Vec<Place> = s.bits.iter().filter(word).map(|b| Place { at: b.said, plain: plain(&b.text), new: None }).collect();
            own().for_each(|(k, f)| done[k] |= mark(&mut all, f));
            if all.iter().any(|p| p.new.is_some()) {
                Arc::make_mut(s).rewrite(all.into_iter().map(|p| p.new));
            }
        }
        done.into_iter().filter(|d| *d).count()
    }
}

impl Script {
    /// Change des mots. Le découpage du son reste plein : un mot disparu laisse sa place à son voisin.
    fn rewrite(&mut self, new: impl Iterator<Item = Option<Vec<String>>>) {
        let mut new = new;
        let mut out: Vec<Bit> = Vec::with_capacity(self.bits.len());
        let mut lost: Option<[f64; 2]> = None;
        for mut b in std::mem::take(&mut self.bits) {
            let give = if b.kind == Kind::Word { new.next().flatten() } else { None };
            if let Some([from, said]) = lost.take() {
                if b.kind == Kind::Word && !give.as_ref().is_some_and(Vec::is_empty) {
                    (b.from, b.said[0]) = (from, said);
                } else {
                    out.push(Bit { kind: Kind::Noise, text: String::new(), from, to: b.from, said: [from, b.from] });
                }
            }
            match give {
                None => out.push(b),
                Some(l) if l.is_empty() => match out.last_mut() {
                    Some(p) if p.kind == Kind::Word && (p.to - b.from).abs() < 1e-6 => (p.to, p.said[1]) = (b.to, b.said[1]),
                    _ => lost = Some([b.from, b.said[0]]),
                },
                Some(l) if l.len() == 1 => {
                    b.text = l.into_iter().next().unwrap_or_default();
                    out.push(b);
                }
                Some(l) => {
                    let names: Vec<&str> = l.iter().map(String::as_str).collect();
                    let (at, said) = (spread(&names, b.from, b.to), spread(&names, b.said[0], b.said[1]));
                    out.extend(l.iter().zip(at).zip(said).map(|((w, a), s)| Bit { kind: Kind::Word, text: w.clone(), from: a[0], to: a[1], said: s }));
                }
            }
        }
        if let Some([from, _]) = lost {
            let to = self.span[1].max(from + 0.01);
            out.push(Bit { kind: Kind::Noise, text: String::new(), from, to, said: [from, to] });
        }
        self.bits = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, RATE, Sound, wav};

    fn words(s: &str) -> Vec<Heard> {
        s.split(' ').enumerate().map(|(i, w)| Heard { text: w.into(), from: i as f64 * 0.5, to: i as f64 * 0.5 + 0.4 }).collect()
    }

    /// Une voix, ses sous-titres et son texte.
    fn project(s: &str) -> (Project, Source) {
        let heard = words(s);
        let long = heard.len() as f64 * 0.5;
        let pcm: Vec<[i16; 2]> = (0..(long * RATE as f64) as usize).map(|i| [((i as f32 * 0.05).sin() * 6000.0) as i16; 2]).collect();
        let a = Arc::new(Audio::decode("voix", wav(&pcm, RATE)).unwrap());
        let mut p = Project::fresh(crate::Aspect::Wide);
        let asset = p.keep_audio(a.clone());
        let id = p.new_id();
        p.sounds.push(Sound::new(id, asset, &a, 0.0));
        p.fit_length();
        let of = Source::Sound(asset);
        p.scripts.insert(asset, Arc::new(Script::write(&heard, &a, (0.0, long))));
        p.caption_words(of, &heard);
        (p, of)
    }

    fn written(p: &Project) -> String {
        p.subtitles().iter().map(|s| s.text.replace('\n', " ")).collect::<Vec<_>>().join(" ")
    }

    fn script(p: &Project, of: Source) -> String {
        p.script_of(of).unwrap().words().iter().map(|w| w.text.clone()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn corrections_go_where_the_words_are_said() {
        let (mut p, of) = project("Pourquoi tu entrants peur ? Dieu a promis bête dans la barque. Et et tu n'es jamais seul.");
        let all = p.phrases();
        assert_eq!(all.len(), 3, "{all:?}");
        let q = question(&all);
        assert!(q.contains("\n[1] Pourquoi tu entrants peur ?\n[2] Dieu"), "{q}");
        let fixes = answer(&all, "Voici :\n\n1 | Pourquoi as-tu encore peur ?\n**2** | « Dieu a promis d'être dans la barque. »\n3 | Et tu n'es jamais seul.").unwrap();
        assert!(fixes.len() == 3 && fixes[1].doubt.is_none(), "{fixes:?}");
        let before = (p.subtitles().last().unwrap().end, p.script_of(of).unwrap().clone());
        assert_eq!(p.correct(&fixes), 3);
        let good = "Pourquoi as-tu encore peur ? Dieu a promis d'être dans la barque. Et tu n'es jamais seul.";
        assert_eq!((written(&p).as_str(), script(&p, of).as_str()), (good, good));
        // Les mots justes n'ont pas bougé, et le texte couvre toujours tout le son.
        let s = p.script_of(of).unwrap();
        let time = |s: &Script, w: &str| s.words().into_iter().find(|h| h.text == w).unwrap().from;
        ["Dieu", "barque.", "seul."].iter().for_each(|w| assert_eq!(time(s, w), time(&before.1, w)));
        assert!(s.bits.windows(2).all(|w| (w[0].to - w[1].from).abs() < 1e-6 && w[0].to > w[0].from), "{:?}", s.bits);
        assert_eq!((s.bits[0].from, s.bits.last().unwrap().to), (before.1.bits[0].from, before.1.bits.last().unwrap().to));
        assert_eq!(p.subtitles().last().unwrap().end, before.0);
        // Une deuxième fois, il n'y a plus rien à changer.
        assert_eq!(p.correct(&fixes), 0);
        let back = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!((written(&back), script(&back, of)), (good.into(), good.into()));
    }

    #[test]
    fn without_subtitles_the_text_is_read() {
        let (mut p, of) = project("Le partout n'est pas une émotion. Choisit la vie.");
        p.captions = None;
        let all = p.phrases();
        assert_eq!(all.iter().map(Phrase::text).collect::<Vec<_>>(), ["Le partout n'est pas une émotion.", "Choisit la vie."]);
        let fixes = answer(&all, "1: Le pardon n'est pas une émotion.\n2: Choisis la vie.").unwrap();
        assert_eq!(p.correct(&fixes), 2);
        assert!(p.captions.is_none() && script(&p, of) == "Le pardon n'est pas une émotion. Choisis la vie.");
    }

    #[test]
    fn a_retouched_subtitle_is_not_lost() {
        let (mut p, of) = project("Dieu a promis bête dans la barque.");
        let all = p.phrases();
        let id = p.subtitles()[0].id;
        p.captions.as_mut().unwrap().get_mut(id).unwrap().write("Dieu a promis\nd'être là.");
        // Ce que la personne a écrit entre-temps reste ; le texte écouté, lui, se corrige.
        let fixes = answer(&all, "1 | Dieu a promis d'être dans la barque.").unwrap();
        p.correct(&fixes);
        assert_eq!(p.captions.as_ref().unwrap().get(id).unwrap().text, "Dieu a promis\nd'être là.");
        assert!(script(&p, of).contains("d'être dans"));
    }

    #[test]
    fn what_looks_odd_is_doubted() {
        let d = |a: &str, b: &str| doubt(a, b);
        assert_eq!(d("à partir du 2705.", "à partir du verset 35."), Some(Doubt::Number));
        assert_eq!(d("Tu es seul.", "Tu n'es pas seul."), Some(Doubt::Sense));
        assert_eq!(d("Mezőn decisízió.", "Bonjour à toute l'église."), Some(Doubt::Much));
        assert_eq!(d("Pourquoi tu entrants peur", "Pourquoi as-tu encore peur ?"), None);
    }

    #[test]
    fn many_ways_to_answer() {
        let (p, _) = project("Un mot faut ici. Un autre mot.");
        let all = p.phrases();
        let good = "Un mot faux ici.";
        for row in ["[1] Un mot faux ici.", "1. Un mot faux ici.", "- **1** | Un mot faux ici.", "| 1 | Un mot faut ici. | Un mot faux ici. |", "1 | Un mot faut ici. → Un mot faux ici.", "1. 1 | Un mot faux ici.", "[1] (0:00) Un mot faux ici."] {
            let f = answer(&all, row).unwrap();
            assert!(f.len() == 1 && f[0].text == good, "{row} {f:?}");
        }
        assert_eq!(answer(&all, "Rien à corriger"), Ok(vec![]));
        assert_eq!(answer(&all, "1 | Un mot faut ici."), Ok(vec![]));
        for bad in ["", "Désolé.", "9 | Ailleurs", "0 | Rien", "99999999999999999999999 | Trop", &question(&all)] {
            assert!(answer(&all, bad).is_err(), "{bad}");
        }
        let f = &answer(&all, "1 | Un mot faux ici").unwrap()[0];
        assert_eq!(f.parts(), [["Un", "Un"], ["mot", "mot"], ["faut", "faux"], ["ici.", "ici"]].map(|p| p.map(String::from)));
    }
}
