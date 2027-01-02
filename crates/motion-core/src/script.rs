//! Le texte d'une voix, comme une page : chaque mot et chaque blanc y tient sa place dans le fichier. On monte en
//! retirant du texte, et ce qui est retiré reste écrit : le fichier, lui, n'est jamais touché.

use crate::Within;
use crate::audio::{Audio, RATE};
use crate::captions::Source;
use crate::listen::Heard;
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "w")]
    Word,
    /// Personne ne parle, et presque rien ne s'entend.
    #[serde(rename = "q")]
    Hush,
    /// Personne ne parle, mais il se passe quelque chose : musique, rires, applaudissements, autre langue.
    #[serde(rename = "n")]
    Noise,
}

/// Un mot ou un blanc. Ils se suivent sans trou : la fin de l'un est le début de l'autre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bit {
    #[serde(rename = "k")]
    pub kind: Kind,
    #[serde(rename = "t", default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Place dans le fichier, en secondes.
    #[serde(rename = "a")]
    pub from: f64,
    #[serde(rename = "b")]
    pub to: f64,
    /// Là où le mot lui-même est dit.
    #[serde(rename = "s")]
    pub said: [f64; 2],
}

impl Bit {
    pub fn len(&self) -> f64 {
        self.to - self.from
    }

    pub fn is_empty(&self) -> bool {
        self.len() <= 0.0
    }

    pub fn mid(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
}

/// Tout ce qui est dit dans la partie écoutée d'un fichier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub span: [f64; 2],
    pub bits: Vec<Bit>,
}

/// Blanc le plus court qu'on montre.
pub const BLANK: f64 = 0.5;
/// Ce qui reste de chaque côté d'un blanc retiré : la phrase respire, et rien n'est mordu.
const BREATH: f64 = 0.12;
/// Pas de la mesure du volume.
pub(crate) const STEP: f64 = 0.01;
/// Sous la voix, en décibels : on n'entend plus rien d'utile.
const DROP: f32 = 16.0;

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Force du son, en décibels, tous les centièmes de seconde.
pub(crate) fn levels(a: &Audio) -> Vec<f32> {
    let hop = (RATE as f64 * STEP) as usize;
    let one = |c: &[[i16; 2]]| {
        let e: f64 = c.iter().map(|f| ((f[0] as f64 + f[1] as f64) / 65536.0).powi(2)).sum();
        10.0 * (e / c.len() as f64).max(1e-10).log10() as f32
    };
    a.pcm.chunks(hop).map(one).collect()
}

/// Là où quelqu'un parle peut-être sous la voix, loin du micro par exemple. Une parole monte et descend plusieurs fois
/// par seconde ; le souffle d'une pièce reste égal, et une respiration ne monte qu'une fois.
fn murmur(db: &[f32], words: &[&Heard], voice: f32) -> Vec<bool> {
    let at = |t: f64| ((t / STEP).round().max(0.0) as usize).min(db.len());
    let mut free = vec![true; db.len()];
    for w in words {
        free[at(w.from)..at(w.to).max(at(w.from))].fill(false);
    }
    // Adouci : un échantillon isolé n'est pas une syllabe.
    let soft: Vec<f32> = (0..db.len()).map(|i| &db[i.saturating_sub(2)..(i + 3).min(db.len())]).map(|w| w.iter().sum::<f32>() / w.len() as f32).collect();
    const HALF: usize = 60;
    const EACH: usize = 10;
    let mut out = vec![false; db.len()];
    for i in (0..db.len()).step_by(EACH) {
        let near: Vec<f32> = (i.saturating_sub(HALF)..(i + HALF).min(db.len())).filter(|k| free[*k]).map(|k| soft[k]).collect();
        if near.len() < HALF {
            continue;
        }
        let mut by = near.clone();
        by.sort_by(f32::total_cmp);
        let (low, high) = (by[by.len() / 5], by[by.len() * 4 / 5]);
        if high - low < 7.0 || high < voice - 38.0 {
            continue;
        }
        let mid = (low + high) / 2.0;
        let (mut up, mut n) = (false, 0);
        for v in near {
            if !up && v > mid + 2.0 {
                (up, n) = (true, n + 1);
            } else if v < mid - 2.0 {
                up = false;
            }
        }
        if n >= 2 {
            out[i.saturating_sub(HALF / 2)..(i + HALF / 2).min(db.len())].fill(true);
        }
    }
    out
}

impl Script {
    /// Range les mots entendus, et trouve les blancs entre eux dans le son lui-même : les instants d'un mot ne sont
    /// pas assez sûrs, il garde souvent pour lui le silence qui le suit.
    pub fn write(words: &[Heard], a: &Audio, span: (f64, f64)) -> Script {
        let end = a.duration();
        let span = [round(span.0.within(0.0, end)), round(span.1.within(0.0, end))];
        let db = levels(a);
        let at = |t: f64| ((t / STEP).round().max(0.0) as usize).min(db.len());
        let mut loud: Vec<f32> = words.iter().flat_map(|w| &db[at(w.from)..at(w.to).max(at(w.from))]).copied().collect();
        loud.sort_by(f32::total_cmp);
        let voice = loud.get(loud.len() * 7 / 10).copied().unwrap_or(-20.0);
        let low = voice - DROP;

        let mut bits: Vec<Bit> = Vec::new();
        let push = |bits: &mut Vec<Bit>, kind: Kind, text: &str, from: f64, to: f64, said: [f64; 2]| {
            let [from, to] = [from, to].map(round);
            if to > from {
                bits.push(Bit { kind, text: text.into(), from, to, said: said.map(round) });
            }
        };
        let words: Vec<&Heard> = words.iter().filter(|w| !w.text.trim().is_empty() && w.from < span[1] && w.to > span[0]).collect();
        if words.is_empty() {
            return Script { span, bits };
        }
        // Quelqu'un peut parler bas, ou dans une autre langue, sans que l'écoute en écrive rien : ce n'est pas un silence.
        let mut talk = murmur(&db, &words, voice);
        for [x, y] in a.said() {
            talk[at(*x)..at(*y).max(at(*x))].fill(true);
        }

        // Ce qu'il y a dans un trou, de `gap[0]` à `gap[1]`, qu'on explore de `lo` à `hi`.
        let explore = |lo: f64, hi: f64, gap: [f64; 2]| -> Vec<(Kind, f64, f64)> {
            let (a, b) = (at(lo), at(hi).max(at(lo)));
            let still = |i: usize| db[i] <= low && !(talk[i] && i >= at(gap[0]) && i < at(gap[1]));
            let mut runs: Vec<[usize; 2]> = Vec::new();
            for i in (a..b).filter(|i| still(*i)) {
                match runs.last_mut() {
                    // Un petit bruit de bouche ou de chaise ne coupe pas un silence.
                    Some(r) if i - r[1] <= 5 => r[1] = i + 1,
                    _ => runs.push([i, i + 1]),
                }
            }
            runs.retain(|r| (r[1] - r[0]) as f64 * STEP >= BLANK);
            let mut out: Vec<(Kind, f64, f64)> = Vec::new();
            let mut from = gap[0];
            for r in runs {
                let (x, y) = (r[0] as f64 * STEP, r[1] as f64 * STEP);
                // Entre deux silences, tout ce qui n'est pas muet se montre ; contre un mot, il faut que ça dure.
                if x - from >= if out.is_empty() { 2.0 * BLANK } else { 0.05 } {
                    out.push((Kind::Noise, from, x));
                }
                out.push((Kind::Hush, x, y));
                from = y;
            }
            if gap[1] - from >= 2.0 * BLANK {
                out.push((Kind::Noise, from, gap[1]));
            }
            out
        };
        // Pose ces blancs à partir de `x`, en laissant respirer les mots de part et d'autre. Rend là où reprend la suite.
        let fill = |bits: &mut Vec<Bit>, all: &[(Kind, f64, f64)], mut x: f64, next: bool| -> f64 {
            for (i, (k, _, b)) in all.iter().enumerate() {
                let last = i + 1 == all.len();
                // Un silence rend un peu de sa durée à ce qui l'entoure.
                let end = match k {
                    _ if last && !next => span[1],
                    Kind::Hush => b - BREATH,
                    _ if last => *b,
                    _ => b + BREATH,
                };
                // Rien entre les deux : la fin du bruit touche déjà le mot.
                let end = if last { end } else { end.min(all[i + 1].2) }.max(x);
                push(bits, *k, "", x, end, [x, end]);
                x = end;
            }
            x
        };
        let first = words[0].from.max(span[0]);
        let mut x = fill(&mut bits, &explore(span[0], first, [span[0], first]), span[0], true);
        for (i, w) in words.iter().enumerate() {
            let next = words.get(i + 1);
            let stop = next.map_or(span[1], |n| n.from.max(w.from));
            // Le silence peut commencer dans la durée donnée au mot, et finir un peu après le début du suivant.
            let lo = (w.from + ((w.to - w.from) * 0.6).min(0.3)).max(x + 0.02).min(stop);
            let hi = next.map_or(span[1], |n| (n.from + 0.05).min(span[1]));
            let all = explore(lo, hi, [w.to.min(stop), stop]);
            let cut = if let Some((k, a, _)) = all.first() {
                if *k == Kind::Hush { a + BREATH } else { *a }
            } else {
                // Le creux le plus profond entre les deux mots : une coupe ne s'y entend pas.
                next.map_or(span[1], |n| {
                    let mid = ((w.to.min(n.from) + n.from) / 2.0).max(x + 0.02);
                    let (p, q) = (at((w.to.min(n.from) - 0.06).max(x + 0.02)), at(n.from + 0.04));
                    let near = |i: &usize| db[i.saturating_sub(1)..(i + 2).min(db.len())].iter().sum::<f32>() + (*i as f64 * STEP - mid).abs() as f32 * 40.0;
                    (p..q.min(db.len())).min_by(|a, b| near(a).total_cmp(&near(b))).map_or(mid, |i| (i as f64 + 0.5) * STEP)
                })
            };
            let cut = cut.max(x + 0.02);
            push(&mut bits, Kind::Word, &w.text, x, cut, [w.from.max(x), w.to.min(cut)]);
            x = fill(&mut bits, &all, cut, next.is_some());
        }
        Script { span, bits }
    }

    /// Les mots seuls, comme l'écoute les a donnés.
    pub fn words(&self) -> Vec<Heard> {
        let word = |b: &&Bit| b.kind == Kind::Word;
        self.bits.iter().filter(word).map(|b| Heard { text: b.text.clone(), from: b.said[0], to: b.said[1] }).collect()
    }

    /// Où retirer ou remettre ces morceaux, dans le fichier. Ceux qui se suivent n'en font qu'un.
    pub fn spans(&self, which: &[usize]) -> Vec<[f64; 2]> {
        let mut all: Vec<usize> = which.iter().copied().filter(|i| *i < self.bits.len()).collect();
        all.sort_unstable();
        all.dedup();
        let mut out: Vec<[f64; 2]> = Vec::new();
        for b in all.into_iter().map(|i| &self.bits[i]) {
            match out.last_mut() {
                Some(l) if (l[1] - b.from).abs() < 1e-6 => l[1] = b.to,
                _ => out.push([b.from, b.to]),
            }
        }
        out
    }

    pub(crate) fn sanitize(&mut self) {
        let fine = |b: &Bit| [b.from, b.to, b.said[0], b.said[1]].iter().all(|v| v.is_finite()) && b.from >= 0.0 && b.to > b.from;
        self.bits.retain(fine);
        self.bits.sort_by(|a, b| a.from.total_cmp(&b.from));
        if !self.span.iter().all(|v| v.is_finite()) {
            self.span = [0.0; 2];
        }
    }
}

impl Source {
    /// Le fichier d'où vient cette voix.
    pub fn file(self) -> u64 {
        let (Source::Video(id) | Source::Sound(id)) = self;
        id
    }
}

impl Project {
    pub fn script_of(&self, of: Source) -> Option<&Arc<Script>> {
        self.scripts.get(&of.file())
    }

    /// Le texte de cette voix, s'il couvre toute la partie qu'on en entend.
    pub fn whole_script(&self, of: Source) -> Option<&Arc<Script>> {
        let s = self.script_of(of)?;
        let covers = |p: [f64; 2]| p[0] > s.span[0] - 0.5 && p[1] < s.span[1] + 0.5;
        self.heard_parts(of).into_iter().all(covers).then_some(s)
    }

    /// Parties du fichier qu'on entend dans la vidéo.
    pub fn heard_parts(&self, of: Source) -> Vec<[f64; 2]> {
        self.voice_passages(of).iter().map(|p| p.span()).map(|(a, b)| [a, b]).collect()
    }

    /// Pour chaque morceau du texte, l'instant de la vidéo où il passe. Rien : il a été retiré.
    pub fn script_times(&self, of: Source, s: &Script) -> Vec<Option<f64>> {
        let all = self.voice_passages(of);
        // Les passages dans l'ordre du fichier, comme le texte : ceux qui sont ouverts là où on lit.
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by(|a, b| all[*a].span().0.total_cmp(&all[*b].span().0));
        let mut next = order.into_iter().peekable();
        let mut open: Vec<usize> = Vec::new();
        let one = |b: &Bit| {
            let m = b.mid();
            while let Some(i) = next.next_if(|i| all[*i].span().0 <= m) {
                open.push(i);
            }
            open.retain(|i| m < all[*i].span().1);
            let p = &all[*open.iter().min()?];
            Some(p.time(b.said[0].max(b.from)).within(p.start, p.end))
        };
        s.bits.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une note là où quelqu'un parle, un souffle ailleurs, un bruit fort de 6 à 8 s.
    pub(crate) fn voice(said: &[[f64; 2]], noise: &[[f64; 2]], long: f64) -> Audio {
        let one = |i: usize| {
            let t = i as f64 / 8000.0;
            let on = |l: &[[f64; 2]]| l.iter().any(|s| t >= s[0] && t < s[1]);
            let v = if on(said) || on(noise) { 9000.0 } else { 20.0 };
            [((t * 1400.0).sin() * v) as i16; 2]
        };
        Audio::decode("voix", crate::audio::wav(&(0..(long * 8000.0) as usize).map(one).collect::<Vec<_>>(), 8000)).unwrap()
    }

    fn word(text: &str, from: f64, to: f64) -> Heard {
        Heard { text: text.into(), from, to }
    }

    #[test]
    fn words_and_blanks_fill_the_whole_page() {
        let a = voice(&[[1.0, 1.4], [1.45, 2.0], [4.0, 4.5], [8.0, 8.6]], &[[4.5, 8.0]], 10.0);
        // Le deuxième mot garde pour lui une partie du silence, comme le fait souvent l'écoute.
        let words = [word("Nous", 1.0, 1.4), word("sommes", 1.42, 3.4), word("là.", 4.0, 4.5), word("Merci.", 8.0, 8.6)];
        let s = Script::write(&words, &a, (0.0, 30.0));
        let kinds: Vec<Kind> = s.bits.iter().map(|b| b.kind).collect();
        use Kind::*;
        assert_eq!(kinds, [Hush, Word, Word, Hush, Word, Noise, Word, Hush], "{s:?}");
        assert!(s.bits.windows(2).all(|w| w[0].to == w[1].from) && s.bits[0].from == 0.0 && s.bits[7].to == 10.0);
        let b = &s.bits[3];
        assert!((b.from - 2.12).abs() < 0.04 && (b.to - 3.88).abs() < 0.04, "{b:?}");
        assert!((s.bits[1].to - 1.425).abs() < 0.03, "{:?}", s.bits[1]);
        assert_eq!(s.words()[1].text, "sommes");
        assert_eq!(s.spans(&[2, 1, 4]), [[s.bits[1].from, s.bits[2].to], [s.bits[4].from, s.bits[4].to]]);
    }

    #[test]
    fn a_faint_voice_nobody_wrote_down_is_never_taken_for_a_silence() {
        let of = |b: &[u8]| Audio::decode("voix", b.to_vec()).unwrap();
        let (loud, faint) = (of(include_bytes!("../tests/voix/francais.ogg")), of(include_bytes!("../tests/voix/anglais.ogg")));
        let hush = |s: f64| vec![[0i16; 2]; (s * RATE as f64) as usize];
        // Vingt-cinq décibels sous l'autre : on l'entend, de loin.
        let soft: Vec<[i16; 2]> = faint.pcm.iter().map(|f| f.map(|v| v.saturating_mul(7))).collect();
        let pcm = [&loud.pcm[..], &hush(1.5), &soft, &hush(1.5)].concat();
        let a = Audio::decode("deux", crate::audio::wav(&pcm, RATE)).unwrap();
        let (x, y) = (loud.duration() + 1.5, loud.duration() + 1.5 + faint.duration());
        let words = crate::listen::listen(&loud, (0.0, loud.duration()), &crate::listen::Job::default()).unwrap();
        let s = Script::write(&words, &a, (0.0, a.duration()));
        let quiet: f64 = s.bits.iter().filter(|b| b.kind == Kind::Hush).map(|b| b.to.min(y - 0.6) - b.from.max(x + 0.6)).filter(|d| *d > 0.0).sum();
        assert!(quiet < 0.8, "{quiet} {:?}", s.bits);
        assert!(s.bits.iter().any(|b| b.kind == Kind::Noise) && s.bits.iter().filter(|b| b.kind == Kind::Hush && b.len() > 0.9).count() >= 2);
        assert!(s.bits.windows(2).all(|w| w[0].to == w[1].from));
    }

    #[test]
    fn nobody_speaking_gives_an_empty_page() {
        let a = voice(&[], &[], 3.0);
        assert!(Script::write(&[], &a, (0.0, 3.0)).bits.is_empty());
        let one = Script::write(&[word("Oui", 0.0, 3.0)], &a, (0.0, 3.0));
        assert_eq!(one.words().len(), 1);
    }

    #[test]
    fn a_real_voice_keeps_every_word_whole() {
        let a = Audio::decode("voix", include_bytes!("../tests/voix/francais.ogg").to_vec()).unwrap();
        let span = (0.0, a.duration());
        let words = crate::listen::listen(&a, span, &crate::listen::Job::default()).unwrap();
        let s = Script::write(&words, &a, span);
        assert_eq!(s.words().len(), words.len());
        assert!(s.bits.windows(2).all(|w| w[0].to == w[1].from));
        // Un blanc est vraiment muet : la reconnaissance de voix n'y entend personne.
        for b in s.bits.iter().filter(|b| b.kind == Kind::Hush) {
            let talk: f64 = a.said().iter().map(|r| (r[1].min(b.to) - r[0].max(b.from)).max(0.0)).sum();
            assert!(talk < 0.35 * b.len() + 0.1, "{b:?} {:?}", a.said());
        }
    }

    #[test]
    fn a_page_is_saved_and_reopened() {
        let a = voice(&[[0.2, 1.0]], &[], 3.0);
        let mut p = Project::blank(crate::Aspect::Wide);
        assert!(!p.to_json().unwrap().contains("scripts"));
        let id = p.keep_audio(Arc::new(voice(&[[0.2, 1.0]], &[], 3.0)));
        p.scripts.insert(id, Arc::new(Script::write(&[word("Bonjour", 0.2, 1.0)], &a, (0.0, 3.0))));
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(q == p && q.scripts[&id].words()[0].text == "Bonjour");
    }
}
