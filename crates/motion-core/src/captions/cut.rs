//! Couper une parole en sous-titres : à la fin des phrases et dans les silences d'abord, puis là où ça gêne le moins.

use crate::voice::spread;
use std::ops::Range;

/// Un mot dit, ses instants et sa largeur une fois écrit.
#[derive(Clone, Debug)]
pub(super) struct Word {
    pub text: String,
    pub at: [f64; 2],
    pub width: f32,
}

/// Ce qu'un sous-titre peut contenir.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    /// Mots au plus ; 0 : autant qu'il en tient.
    pub words: usize,
    pub rows: usize,
    pub width: f32,
    pub space: f32,
}

/// Silence qui sépare toujours deux sous-titres.
const PAUSE: f64 = 0.6;
/// Au-delà, un même texte reste trop longtemps.
const LONG: f64 = 7.0;
/// Le texte reste un peu après la voix, le temps de finir de lire.
const HOLD: f64 = 0.3;
/// Durée sous laquelle on n'a pas le temps de lire.
const READ: f64 = 0.9;
/// Trou trop court pour faire disparaître le texte.
const BLINK: f64 = 0.35;

/// Mots qui vont avec celui d'après : une ligne ne finit pas par eux.
const WEAK: &str = " le la les l un une des du de d à au aux et ou où mais que qu qui ne n se s ce c cet cette ces mon ma mes ton ta tes son \
sa ses notre votre leur leurs en dans sur sous par pour avec sans chez vers entre je j tu il elle on nous vous ils elles m t très plus moins si \
comme quand est sont a ont the an of to in on at for with from by and or but my your his her its our their is are was were be i he she it we \
they you this that these those not no as if so very ";

fn bare(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Vrai pour un petit mot qui ne dit rien tout seul.
pub(super) fn weak(w: &str) -> bool {
    WEAK.contains(&format!(" {} ", bare(w)))
}

pub(crate) fn ends(w: &str) -> bool {
    w.trim_end_matches(['»', '”', '"', ')', '\u{a0}', ' ']).ends_with(['.', '!', '?', '…'])
}

/// Gêne d'une coupure après un mot. `rest` : silence qui le sépare du suivant.
fn harm(word: &str, next: &str, rest: f64) -> f64 {
    if ends(word) {
        0.0
    } else if rest > 0.25 || word.ends_with([',', ';', ':']) {
        0.7
    } else if WEAK.contains(&format!(" {} ", bare(word))) {
        5.0
    } else if rest > 0.12 || WEAK.contains(&format!(" {} ", bare(next))) {
        1.5
    } else {
        2.2
    }
}

/// Répartit des mots sur le moins de lignes possible : des lignes à peu près égales, coupées là où ça se lit bien.
/// Renvoie le nombre de mots de chacune.
pub(super) fn rows(words: &[String], sizes: &[f32], gap: f32, most: f32) -> Vec<usize> {
    let n = spread(sizes, gap, most).len();
    // Pour chaque nombre de lignes, et les `i` premiers mots : la gêne, et le début de la dernière ligne.
    let mut best = vec![vec![(f64::MAX, 0usize); words.len() + 1]; n + 1];
    best[0][0] = (0.0, 0);
    for k in 1..=n {
        for i in k..=words.len() {
            let mut wide = -gap;
            for j in (k - 1..i).rev() {
                wide += gap + sizes[j];
                if wide > most && j + 1 < i {
                    break;
                }
                if best[k - 1][j].0 == f64::MAX {
                    continue;
                }
                let full = (wide / most) as f64;
                let cut = if i < words.len() { 0.3 * harm(&words[i - 1], &words[i], 0.0) } else { 0.0 };
                let cost = best[k - 1][j].0 + 3.0 * full * full + cut;
                if cost < best[k][i].0 {
                    best[k][i] = (cost, j);
                }
            }
        }
    }
    let (mut out, mut i) = (Vec::new(), words.len());
    for k in (1..=n).rev() {
        out.push(i - best[k][i].1);
        i = best[k][i].1;
    }
    out.reverse();
    out
}

/// Les groupes de mots à montrer ensemble.
pub(super) fn cut(words: &[Word], room: Room) -> Vec<Range<usize>> {
    let few = room.words > 0;
    let after: Vec<f64> = (0..words.len())
        .map(|i| words.get(i + 1).map_or(0.0, |n| harm(&words[i].text, &n.text, n.at[0] - words[i].at[1])))
        .collect();
    // Pour les `i` premiers mots : la gêne totale, et le début du dernier groupe.
    let mut best = vec![(0.0f64, 0usize)];
    for i in 1..=words.len() {
        let mut top = (f64::MAX, i - 1);
        let (mut inside, mut rows, mut wide) = (0.0, 1, -room.space);
        for j in (0..i).rev() {
            let w = &words[j];
            // Les lignes se comptent à l'envers, ce qui donne le même nombre.
            if wide + room.space + w.width > room.width && wide > 0.0 {
                (rows, wide) = (rows + 1, -room.space);
            }
            wide += room.space + w.width;
            if j + 1 < i {
                let split = words[j + 1].at[0] - w.at[1] > PAUSE || (few && ends(&w.text));
                let much = rows > room.rows || (few && i - j > room.words) || words[i - 1].at[1] - w.at[0] > LONG;
                if split || much {
                    break;
                }
                inside += if ends(&w.text) { 2.5 } else { 0.0 };
            }
            let n = i - j;
            let whole = (j == 0 || after[j - 1] == 0.0) && after[i - 1] == 0.0;
            let short = match few {
                true => if n == 1 && !whole { 1.4 } else { 0.0 },
                false => if !whole && (n < 3 || words[i - 1].at[1] - w.at[0] < READ) { 1.8 } else { 0.0 },
            };
            let cost = best[j].0 + 1.0 + after[i - 1] + inside + short;
            if cost < top.0 {
                top = (cost, j);
            }
        }
        best.push(top);
    }
    let (mut out, mut i) = (Vec::new(), words.len());
    while i > 0 {
        out.push(best[i].1..i);
        i = best[i].1;
    }
    out.reverse();
    out
}

/// Laisse le temps de lire, sans jamais mordre sur le suivant.
pub(super) fn breathe(spans: &mut [(f64, f64)]) {
    for i in 0..spans.len() {
        let next = spans.get(i + 1).map_or(f64::MAX, |n| n.0);
        let (from, to) = spans[i];
        let to = (to + HOLD).max(from + READ);
        spans[i].1 = if to > next - BLINK { next.max(from) } else { to };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des mots dits à la suite, tous de la largeur de leurs lettres. « / » marque un silence d'une seconde.
    fn say(s: &str) -> Vec<Word> {
        let mut t = 0.0;
        let mut out = Vec::new();
        for w in s.split(' ') {
            if w == "/" {
                t += 1.0;
                continue;
            }
            let n = w.chars().count();
            out.push(Word { text: w.into(), at: [t, t + 0.06 * n as f64], width: n as f32 });
            t += 0.06 * n as f64 + 0.04;
        }
        out
    }

    fn cuts(s: &str, room: Room) -> Vec<String> {
        let w = say(s);
        cut(&w, room).into_iter().map(|r| w[r].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).collect()
    }

    const FILM: Room = Room { words: 0, rows: 2, width: 36.0, space: 1.0 };
    const FEW: Room = Room { words: 4, rows: 2, width: 14.0, space: 1.0 };

    #[test]
    fn sentences_are_kept_whole_when_they_fit() {
        let out = cuts("Au lever du jour, les familles descendent vers les rizières. Le travail commence avant la chaleur.", FILM);
        assert_eq!(out, ["Au lever du jour, les familles descendent vers les rizières.", "Le travail commence avant la chaleur."]);
    }

    #[test]
    fn rows_break_where_it_reads_well() {
        let split = |s: &str, most: f32| {
            let w: Vec<String> = s.split(' ').map(String::from).collect();
            let sizes: Vec<f32> = w.iter().map(|w| w.chars().count() as f32).collect();
            let mut rest = &w[..];
            rows(&w, &sizes, 1.0, most)
                .into_iter()
                .map(|n| {
                    let (a, b) = rest.split_at(n);
                    rest = b;
                    a.join(" ")
                })
                .collect::<Vec<_>>()
        };
        let s = "Ce n'est jamais une question de chance, c'est une question de travail.";
        assert_eq!(split(s, 44.0), ["Ce n'est jamais une question de chance,", "c'est une question de travail."]);
        assert_eq!(split(s, 100.0), [s]);
        assert_eq!(split("anticonstitutionnellement", 5.0).len(), 1);
        assert_eq!(split("un anticonstitutionnellement long", 5.0).len(), 3);
        assert!(rows(&[], &[], 1.0, 5.0).is_empty());
    }

    #[test]
    fn a_silence_always_cuts() {
        assert_eq!(cuts("Nous sommes venus / pour étudier ici.", FILM), ["Nous sommes venus", "pour étudier ici."]);
    }

    #[test]
    fn long_sentences_are_cut_where_it_reads_well() {
        let out = cuts(
            "Les étudiants qui arrivent chaque année de toute l'île découvrent ici une vie simple où le travail et la prière gardent leur place dans la journée.",
            FILM,
        );
        assert!(out.len() >= 2);
        for c in &out {
            assert!(!WEAK.contains(&format!(" {} ", bare(c.split(' ').next_back().unwrap()))), "{out:?}");
            assert!(c.split(' ').count() >= 3, "{out:?}");
        }
    }

    #[test]
    fn a_few_words_at_a_time() {
        let out = cuts("Chaque jour tu avances un peu, même quand personne ne regarde. Oui. Fais de cette année la meilleure.", FEW);
        assert!(out.iter().all(|c| c.split(' ').count() <= 4), "{out:?}");
        assert!(out.contains(&"Oui.".to_string()), "{out:?}");
        assert_eq!(out.join(" ").split(' ').count(), 18);
        assert!(out.iter().all(|c| !["un", "ne", "de", "la", "tu"].contains(&c.split(' ').next_back().unwrap())), "{out:?}");
    }

    #[test]
    fn a_word_too_wide_is_alone_and_nothing_is_lost() {
        let out = cuts(&format!("Voici {} enfin", "a".repeat(200)), FILM);
        assert_eq!(out.join(" ").len(), 5 + 1 + 200 + 1 + 5);
        assert!(cut(&[], FILM).is_empty());
    }

    #[test]
    fn there_is_time_to_read() {
        let mut s = [(0.0, 0.2), (3.0, 4.0), (4.5, 6.0), (6.1, 7.0)];
        breathe(&mut s);
        assert_eq!(s, [(0.0, 0.9), (3.0, 4.5), (4.5, 6.1), (6.1, 7.3)]);
    }
}
