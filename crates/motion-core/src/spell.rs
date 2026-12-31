//! Orthographe, sans connexion, en français, en anglais et en malgache.
//!
//! Le correcteur ne change jamais un texte tout seul : il montre les mots qu'aucune des trois langues ne connaît, avec ce
//! qu'on a sans doute voulu écrire. Un nom propre n'est pas une faute : un mot qui commence par une majuscule n'est
//! signalé que si un mot connu lui ressemble de très près.

use std::collections::BTreeSet;
use std::io::Read;
use std::ops::Range;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    French,
    English,
    Malagasy,
}

impl Tongue {
    pub const ALL: [Tongue; 3] = [Tongue::French, Tongue::Malagasy, Tongue::English];

    pub fn name(self) -> &'static str {
        match self {
            Tongue::French => "français",
            Tongue::English => "anglais",
            Tongue::Malagasy => "malgache",
        }
    }

    fn book(self) -> &'static Book {
        static ALL: [OnceLock<Book>; 3] = [const { OnceLock::new() }; 3];
        let (i, data): (usize, &[u8]) = match self {
            Tongue::French => (0, include_bytes!("../mots/fr.bin")),
            Tongue::English => (1, include_bytes!("../mots/en.bin")),
            Tongue::Malagasy => (2, include_bytes!("../mots/mg.bin")),
        };
        ALL[i].get_or_init(|| Book::read(data))
    }
}

/// Lit les trois dictionnaires à l'avance, pour que le premier texte n'attende pas.
pub fn warm() {
    Tongue::ALL.iter().for_each(|t| {
        t.book();
    });
}

/// Mots que la personne a elle-même ajoutés, en minuscules.
static OWN: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

pub fn learn(words: impl IntoIterator<Item = String>) {
    OWN.write().unwrap_or_else(|e| e.into_inner()).extend(words.into_iter().map(|w| w.to_lowercase()));
}

pub fn learnt() -> Vec<String> {
    OWN.read().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

/// Noms qu'on rencontre dans presque toutes les vidéos, et qu'aucun dictionnaire ne donne.
const NAMES: &str = " zurcher hetsika uaz tiktok whatsapp instagram facebook youtube reels reel gmail wifi email emails hashtag vlog podcast podcasts teaser live lives feedback replay playlist story stories followers abonne \
ariary fianar gasy mada tana jirama telma orange airtel lova rija haja hery aina fara soa tiana ny timeline macos windows iphone android samsung canva drone selfie ok ";

/// Les mots d'une langue, triés.
struct Book {
    text: Vec<u8>,
    at: Vec<u32>,
    /// Les mêmes sans leurs accents, pour les titres en capitales : on y écrit souvent « ETUDES ».
    bare: Vec<u64>,
    /// Première lettre et rang de son premier mot, puis la fin.
    heads: Vec<(char, usize)>,
}

impl Book {
    fn read(data: &[u8]) -> Book {
        let mut raw = Vec::new();
        let _ = flate2::read::ZlibDecoder::new(data).read_to_end(&mut raw);
        let (mut text, mut at) = (Vec::with_capacity(raw.len() * 3), vec![0u32]);
        let (mut i, mut last) = (0, 0..0);
        // Chaque mot garde le début du précédent.
        while i + 2 <= raw.len() {
            let (keep, more) = (raw[i] as usize, raw[i + 1] as usize);
            let from = text.len();
            text.extend_from_within(last.start..last.start + keep);
            text.extend_from_slice(&raw[i + 2..i + 2 + more]);
            last = from..text.len();
            at.push(text.len() as u32);
            i += 2 + more;
        }
        let mut b = Book { text, at, bare: Vec::new(), heads: Vec::new() };
        b.bare = b.words().map(|w| hash(&strip(&w.to_lowercase()))).collect();
        b.bare.sort_unstable();
        let mut heads: Vec<(char, usize)> = Vec::new();
        for (i, w) in b.words().enumerate() {
            let c = w.chars().next().unwrap_or(' ');
            if heads.last().is_none_or(|h| h.0 != c) {
                heads.push((c, i));
            }
        }
        b.heads = heads;
        b
    }

    fn word(&self, i: usize) -> &str {
        std::str::from_utf8(&self.text[self.at[i] as usize..self.at[i + 1] as usize]).unwrap_or("")
    }

    fn words(&self) -> impl Iterator<Item = &str> {
        (0..self.at.len() - 1).map(|i| self.word(i))
    }

    fn has(&self, w: &str) -> bool {
        let (mut a, mut b) = (0, self.at.len() - 1);
        while a < b {
            let m = (a + b) / 2;
            match self.word(m).as_bytes().cmp(w.as_bytes()) {
                std::cmp::Ordering::Equal => return true,
                std::cmp::Ordering::Less => a = m + 1,
                std::cmp::Ordering::Greater => b = m,
            }
        }
        false
    }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Une lettre sans son accent. Les deux lettres liées restent à part.
fn bare(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ÿ' => 'y',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    }
}

fn strip(s: &str) -> String {
    s.replace('œ', "oe").replace('æ', "ae").chars().map(bare).collect()
}

/// Comment un mot est écrit.
#[derive(Clone, Copy, PartialEq)]
enum Case {
    Low,
    Title,
    Caps,
}

fn case(w: &str) -> Case {
    let mut c = w.chars();
    match (c.next().is_some_and(char::is_uppercase), c.next().is_some_and(char::is_uppercase)) {
        (true, true) => Case::Caps,
        (true, _) => Case::Title,
        _ => Case::Low,
    }
}

/// « campus » écrit comme `like`.
fn dress(w: &str, like: Case) -> String {
    let title = |w: &str| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    match like {
        Case::Low => w.into(),
        Case::Title => title(w),
        Case::Caps => w.to_uppercase(),
    }
}

fn knows(t: Tongue, w: &str) -> bool {
    let (b, low, how) = (t.book(), w.to_lowercase(), case(w));
    b.has(w)
        || b.has(&low)
        || b.has(&dress(&low, Case::Title))
        || how == Case::Caps && b.bare.binary_search(&hash(&strip(&low))).is_ok()
        || t == Tongue::Malagasy && (built(b, &low) || b.bare.binary_search(&hash(&tones(&low))).is_ok())
}

/// Un mot malgache sans les accents qui n'en marquent que l'appui : « tanàna ». Les autres accents n'y existent pas.
fn tones(w: &str) -> String {
    w.replace('à', "a").replace(['ò', 'ô'], "o").replace('ì', "i").replace('ỳ', "y")
}

/// « tranon' », « mponin' » : un mot malgache raccourci devant le suivant.
fn cut_short(w: &str) -> bool {
    let (b, w) = (Tongue::Malagasy.book(), tones(&w.to_lowercase()));
    let stem = w.trim_end_matches(['n', 'm', 't', 'k', 'r']);
    let known = |s: &str| b.has(s) || built(b, s);
    stem.len() > 2 && ["", "a", "na", "ka", "tra", "ny", "y"].iter().any(|e| known(&format!("{stem}{e}")) || known(&format!("{w}{e}")))
}

/// Vrai si un mot malgache peut s'écrire ainsi.
fn could_be_malagasy(w: &str) -> bool {
    !w.chars().any(|c| "cquwxéèêëîïûüç".contains(c)) && w.ends_with(['a', 'e', 'o', 'y', 'à', 'ô'])
}

/// Vrai pour un mot malgache tiré d'un autre : le temps, celui qui fait, à qui c'est. Un dictionnaire ne les donne jamais tous.
fn built(b: &Book, w: &str) -> bool {
    const HEADS: [&str; 34] = [
        "mpampi", "mpanka", "mpan", "mpam", "mpi", "mpa", "fampi", "fanka", "fan", "fam", "fi", "fa", "hampi", "mampi", "nampi", "ampi", "mifan", "nifan", "hifan", "maha", "naha", "haha", "faha",
        "man", "nan", "han", "mi", "ni", "hi", "ma", "na", "ha", "voa", "tafa",
    ];
    const TAILS: [&str; 13] = ["ntsika", "nareo", "tsika", "nay", "nao", "ny", "ko", "nareo", "ana", "ina", "na", "vana", "zana"];
    if w.chars().any(|c| "cquwx".contains(c)) {
        return false;
    }
    let stems = |s: &str| -> bool {
        // « mianatra » suffit à connaître « nianatra » et « hianatra ».
        let same = |s: &str| b.has(s) || s.strip_prefix(['m', 'n', 'h', 'f']).is_some_and(|r| r.len() > 3 && ["m", "n", "h", "f", "mp"].iter().any(|h| b.has(&format!("{h}{r}"))));
        s.len() > 3 && (same(s) || HEADS.iter().any(|h| s.strip_prefix(h).is_some_and(|r| r.len() > 3 && b.has(r))))
    };
    stems(w) || TAILS.iter().filter_map(|t| w.strip_suffix(t)).any(|s| ["", "y", "a", "na", "ka", "tra"].iter().any(|e| stems(&format!("{s}{e}"))))
}

/// Un mot douteux.
#[derive(Clone, Debug, PartialEq)]
pub struct Slip {
    /// Où il est dans le texte, en octets.
    pub at: Range<usize>,
    pub word: String,
    /// Ce qu'on a sans doute voulu écrire, le plus probable d'abord.
    pub ideas: Vec<String>,
}

/// Les mots à relire d'un texte : sans les nombres, les adresses et les comptes.
pub fn split(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    for part in text.split_inclusive(char::is_whitespace) {
        let start = from;
        from += part.len();
        let core = part.trim_end().trim_end_matches(['.', ',', ';', ':', '!', '?', '…', ')', '»', '"', '”', '/']);
        // « uaz.mg », « @compte », « 18h30 ».
        let dotted = core.char_indices().any(|(i, c)| c == '.' && core[..i].ends_with(char::is_alphanumeric) && core[i + 1..].starts_with(char::is_alphanumeric));
        if dotted || core.contains(['@', '#', '_', '/', '\\', '=']) || core.contains(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let mut open = None;
        for (i, c) in part.char_indices().chain([(part.len(), ' ')]) {
            match (c.is_alphabetic(), open) {
                (true, None) => open = Some(i),
                (false, Some(a)) => {
                    out.push(start + a..start + i);
                    open = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// La langue d'un texte, et la part de ses mots qu'elle connaît.
fn tongue(words: &[&str]) -> (Tongue, f32) {
    let mut best = (Tongue::French, 0.0);
    for t in Tongue::ALL {
        let k = words.iter().filter(|w| knows(t, w)).count() as f32 / words.len().max(1) as f32;
        if k > best.1 {
            best = (t, k);
        }
    }
    best
}

/// La langue dans laquelle un texte est écrit, s'il y en a assez pour le savoir.
pub fn written_in(text: &str) -> Option<Tongue> {
    let words: Vec<&str> = split(text).into_iter().map(|r| &text[r]).filter(|w| w.chars().count() > 2).collect();
    Some(tongue(&words)).filter(|t| t.1 >= 0.6).map(|t| t.0)
}

/// Les mots douteux d'un texte, dans l'ordre.
pub fn check(text: &str) -> Vec<Slip> {
    let spans = split(text);
    let words: Vec<&str> = spans.iter().map(|r| &text[r.clone()]).filter(|w| w.chars().count() > 1).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let (main, _) = tongue(&words);
    let known = words.iter().filter(|w| knows(main, w)).count();
    let own = OWN.read().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for r in spans {
        let w = &text[r.clone()];
        let (low, how, len) = (w.to_lowercase(), case(w), w.chars().count());
        // Trop court pour être sûr, ou un sigle ; « jusqu' », « qu' ».
        let elided = text[r.end..].starts_with(['\'', '’']) && (len < 3 || low.ends_with("qu"));
        if len < 3 || elided || how == Case::Caps && len < 5 || own.contains(&low) || NAMES.contains(&format!(" {low} ")) || knows(main, w) {
            continue;
        }
        if main == Tongue::Malagasy && text[r.end..].starts_with(['\'', '’', '-']) && cut_short(w) {
            continue;
        }
        let elsewhere = Tongue::ALL.iter().any(|t| *t != main && knows(*t, w));
        // Vrai si le reste du texte est bien dans cette langue.
        let sure = known >= 2 && known as f32 >= (words.len() - 1) as f32 * 0.6;
        // Ce qui passe pour un nom propre, ou un mot isolé, doit ressembler de très près à un mot connu.
        let alone = !sure || how == Case::Title && r.start > 0;
        let far = match (elsewhere, alone) {
            (true, _) => NEAR_ACCENT,
            (_, true) => NEAR,
            // Aucune liste ne donne tous les mots malgaches : un mot bien formé est sans doute juste.
            _ if main == Tongue::Malagasy && could_be_malagasy(&low) => 0.72,
            _ => FAR,
        };
        // Un mot connu ailleurs n'est une faute que si la langue du texte ne laisse pas de doute.
        if elsewhere && (!sure || how != Case::Low) {
            continue;
        }
        let near: Vec<Tongue> = if sure { vec![main] } else { Tongue::ALL.to_vec() };
        let mut ideas: Vec<(f32, String)> = near.iter().flat_map(|t| guess(*t, &low, far)).collect();
        ideas.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Une capitale en tête d'un nom de famille : « Ravel » n'est pas « ravel ».
        let least = ideas.first().map(|i| i.0);
        let ideas: Vec<String> = ideas.into_iter().filter(|i| i.0 < least.unwrap_or(0.0) + 0.75).map(|i| dress(&i.1, how)).collect();
        let ideas: Vec<String> = ideas.iter().enumerate().filter(|(i, w)| !ideas[..*i].contains(w)).map(|(_, w)| w.clone()).take(3).collect();
        // Sans rien de ressemblant, seul un mot ordinaire dans un texte bien compris est douteux. Le malgache forme trop de mots pour cela.
        if ideas.is_empty() && (alone || how != Case::Low || main == Tongue::Malagasy) {
            continue;
        }
        out.push(Slip { at: r, word: w.into(), ideas });
    }
    if main == Tongue::French {
        out.extend(grave(text));
        out.sort_by_key(|s| s.at.start);
    }
    out
}

/// « Bienvenue a tous », « a partir de » : le « a » sans accent, là où il ne peut pas être le verbe avoir.
fn grave(text: &str) -> Vec<Slip> {
    const BEFORE: [&str; 9] = ["bienvenue", "merci", "grâce", "grace", "jusqu", "face", "bravo", "quant", "rapport"];
    const AFTER: [&str; 6] = ["partir", "bientôt", "bientot", "demain", "travers", "ne pas"];
    let all = split(text);
    let mut out = Vec::new();
    for (i, r) in all.iter().enumerate().filter(|(_, r)| &text[(*r).clone()] == "a") {
        let near = |r: Option<&Range<usize>>| r.map_or(String::new(), |r| text[r.clone()].to_lowercase());
        let (last, next) = (i.checked_sub(1).and_then(|i| all.get(i)), all.get(i + 1));
        let ahead = format!("{} {}", near(next), near(all.get(i + 2)));
        // Une virgule entre les deux : ce sont deux phrases.
        let tied = |a: usize, b: usize| text[a..b].chars().all(|c| c == ' ' || c == '\'' || c == '’');
        let at = if let Some(l) = last.filter(|l| BEFORE.contains(&near(Some(l)).as_str()) && tied(l.end, r.start)) {
            l.start..r.end
        } else if let Some(n) = next.filter(|n| AFTER.iter().any(|a| ahead.split(' ').next() == Some(a) || ahead == *a) && tied(r.end, n.start)) {
            r.start..n.end
        } else {
            continue;
        };
        let word = text[at.clone()].to_string();
        let idea = format!("{}à{}", &text[at.start..r.start], &text[r.end..at.end]);
        out.push(Slip { at, word, ideas: vec![idea] });
    }
    out
}

/// À un accent près.
const NEAR_ACCENT: f32 = 0.35;
/// À un son près : « univercité », « comunication ».
const NEAR: f32 = 0.6;
const FAR: f32 = 1.35;

/// Les mots de cette langue les plus proches, avec leur écart.
fn guess(t: Tongue, w: &str, most: f32) -> Vec<(f32, String)> {
    let b = t.book();
    let a: Vec<char> = w.chars().collect();
    // Dans un mot court, une seule lettre change tout.
    let most = if a.len() < 5 { most.min(NEAR) } else { most };
    let mut out: Vec<(f32, String)> = Vec::new();
    let mut c = Vec::new();
    let mut rows = Rows::default();
    let far = most.ceil() as usize;
    // Presque personne ne se trompe de première lettre ; le vérifier d'abord écarte presque tout le dictionnaire.
    let head = |f: char| swap(a[0], f) < 0.6 || a.get(1) == Some(&f) || (a[0], f) == ('o', 'œ') || (a[0], f) == ('f', 'p');
    let ends = b.heads.iter().skip(1).map(|h| h.1).chain([b.at.len() - 1]);
    let near = b.heads.iter().zip(ends).filter(|(h, _)| h.0.to_lowercase().next().is_some_and(head)).flat_map(|(h, end)| h.1..end);
    for i in near {
        let len = (b.at[i + 1] - b.at[i]) as usize;
        if len + 2 * far < w.len() || len > w.len() + 2 * far + 2 {
            continue;
        }
        let x = b.word(i);
        c.clear();
        c.extend(x.chars().flat_map(char::to_lowercase));
        if c.len().abs_diff(a.len()) > far {
            continue;
        }
        if let Some(d) = rows.gap(&a, &c, most) {
            let name = x.starts_with(char::is_uppercase);
            out.push((d + if name { 0.3 } else { 0.0 }, x.into()));
        }
    }
    out.retain(|o| o.0 <= most + 1e-4);
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.len().cmp(&b.1.len())));
    out.dedup_by(|a, b| a.1 == b.1);
    out.truncate(4);
    out
}

/// Ce que coûte une lettre prise pour une autre.
fn swap(a: char, b: char) -> f32 {
    if a == b {
        return 0.0;
    }
    if bare(a) == bare(b) {
        // L'accent oublié est le plus souvent aigu.
        return if a == 'é' || b == 'é' { 0.28 } else { 0.3 };
    }
    // Lettres qui se prononcent pareil.
    const SAME: [(char, char); 9] = [('c', 's'), ('c', 'k'), ('i', 'y'), ('s', 'z'), ('g', 'j'), ('ç', 's'), ('c', 'q'), ('k', 'q'), ('m', 'n')];
    if SAME.iter().any(|p| *p == (a, b) || *p == (b, a)) { 0.55 } else { 1.0 }
}

/// Distance entre deux mots : lettres changées, oubliées, en trop ou échangées.
#[derive(Default)]
struct Rows([Vec<f32>; 3]);

impl Rows {
    fn gap(&mut self, a: &[char], b: &[char], most: f32) -> Option<f32> {
        // Une lettre doublée ou non : l'erreur la plus courante.
        let one = |s: &[char], i: usize| if i > 0 && s[i] == s[i - 1] || i + 1 < s.len() && s[i] == s[i + 1] { 0.5 } else { 1.0 };
        let [old, last, now] = &mut self.0;
        [&mut *old, &mut *last, &mut *now].into_iter().for_each(|r| r.resize(b.len() + 1, 0.0));
        last[0] = 0.0;
        for j in 1..=b.len() {
            last[j] = last[j - 1] + one(b, j - 1);
        }
        for i in 1..=a.len() {
            now[0] = last[0] + one(a, i - 1);
            let mut least = now[0];
            for j in 1..=b.len() {
                let mut d = (last[j - 1] + swap(a[i - 1], b[j - 1])).min(last[j] + one(a, i - 1)).min(now[j - 1] + one(b, j - 1));
                // « étudient » et « étudiant » se disent pareil.
                if matches!((a[i - 1], b[j - 1]), ('e', 'a') | ('a', 'e')) && i < a.len() && j < b.len() && a[i] == b[j] && matches!(a[i], 'n' | 'm') {
                    d = d.min(last[j - 1] + 0.55);
                }
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d = d.min(old[j - 2] + 0.7);
                }
                // « coeur » et « cœur », « farmacie » et « pharmacie ».
                if i > 1 && (a[i - 2], a[i - 1], b[j - 1]) == ('o', 'e', 'œ') {
                    d = d.min(old[j - 1] + 0.2);
                }
                if j > 1 && (a[i - 1], b[j - 2], b[j - 1]) == ('f', 'p', 'h') {
                    d = d.min(last[j - 2] + 0.5);
                }
                now[j] = d;
                least = least.min(d);
            }
            // « œ » et « ph » valent deux lettres : on laisse sa chance à la ligne suivante.
            if least > most + 1.0 {
                return None;
            }
            std::mem::swap(old, last);
            std::mem::swap(last, now);
        }
        Some(last[b.len()]).filter(|d| *d <= most)
    }
}

/// Le texte, avec un mot corrigé partout où il est écrit ainsi. Rien s'il n'y est pas.
pub fn mend(text: &str, word: &str, to: &str) -> Option<String> {
    let mut out = text.to_string();
    let edge = |s: Option<char>| s.is_none_or(|c| !c.is_alphabetic());
    // Deux mots à la fois se cherchent tels quels ; un mot seul, parmi ceux qu'on relit.
    let at: Vec<_> = if word.chars().all(char::is_alphabetic) {
        split(text).into_iter().filter(|r| &text[r.clone()] == word).collect()
    } else {
        let whole = |i: usize| edge(text[..i].chars().next_back()) && edge(text[i + word.len()..].chars().next());
        text.match_indices(word).map(|(i, _)| i).filter(|i| whole(*i)).map(|i| i..i + word.len()).collect()
    };
    at.iter().rev().for_each(|r| out.replace_range(r.clone(), to));
    (!at.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(s: &str) -> Vec<(String, String)> {
        check(s).into_iter().map(|s| (s.word, s.ideas.first().cloned().unwrap_or_default())).collect()
    }

    #[test]
    fn good_texts_are_left_alone() {
        for s in [
            "Bienvenue à l'Université Adventiste Zurcher",
            "INSCRIPTIONS OUVERTES JUSQU'AU 12 MARS",
            "ETUDES, SPIRITUALITE ET SPORT",
            "Rakotomalala Jean, étudiant en théologie",
            "Aujourd'hui, qu'est-ce qu'on fait ? Peut-être un match.",
            "Suis-nous sur @uaz_officiel ou uaz.mg, à 18h30",
            "Welcome to our graduation ceremony, don't be late!",
            "Tongasoa eto amin'ny oniversite",
            "Misaotra anareo rehetra nanatrika ny lanonana",
            "UAZ INFOS",
            "Sambaina, Antsirabe – Madagascar",
            "Our programme: colour, honour and good neighbours",
            "Il a tout donné, il a la foi, et merci. A demain !",
            "Tranon'ny mpianatra ao an-tanàna",
            "Fisoratana anarana : 5 janvier",
            "",
        ] {
            assert!(check(s).is_empty(), "{s} : {:?}", check(s));
        }
    }

    #[test]
    fn slips_are_found_with_the_right_word() {
        for (s, word, idea) in [
            ("Un evenement a ne pas manquer", "evenement", "événement"),
            ("Univercité Adventiste Zurcher", "Univercité", "Université"),
            ("Les étudients de la faculté", "étudients", "étudiants"),
            ("Bienvenue a la céremonie de fin d'année", "céremonie", "cérémonie"),
            ("INSCRIPTIONS OUVERTTES AUX ÉTUDIANTS", "OUVERTTES", "OUVERTES"),
            ("Le developement de la comunication", "developement", "développement"),
            ("Un grand merci du fond du coeur", "coeur", "cœur"),
            ("La farmacie de l'université", "farmacie", "pharmacie"),
            ("Toutes les oeuvres des étudiants", "oeuvres", "œuvres"),
            ("Une soirée a ne pas manquer", "a ne", "à ne"),
            ("Bienvenue a tous les étudiants", "Bienvenue a", "Bienvenue à"),
            ("Ouvert jusqu'a demain", "jusqu'a", "jusqu'à"),
            ("We recieve new students every year", "recieve", "receive"),
            ("Our univercity is open to all students", "univercity", "university"),
            ("Misaotri anareo rehetra tonga teto", "Misaotri", "Misaotra"),
            ("Tongasoa eto amin'ny oniversité", "oniversité", "oniversite"),
        ] {
            let got = first(s);
            assert!(got.iter().any(|g| g.0 == word && g.1 == idea), "{s} : {got:?}");
        }
        assert_eq!(first("Le developement de la comunication").len(), 2);
    }

    #[test]
    fn a_word_is_mended_in_place_and_can_be_learnt() {
        let s = "Un evenement, l'evenement du mois";
        let at = check(s);
        assert_eq!((at.len(), &s[at[1].at.clone()]), (2, "evenement"));
        assert_eq!(mend(s, "evenement", "événement").unwrap(), "Un événement, l'événement du mois");
        assert_eq!(mend(s, "autre", "x"), None);
        assert_eq!(mend("Il a dit : a partir de lundi", "a partir", "à partir").unwrap(), "Il a dit : à partir de lundi");
        assert_eq!(check("Une soirée au kalanoro avec nous").len(), 1);
        learn(["Kalanoro".to_string()]);
        assert!(check("Une soirée au kalanoro avec nous").is_empty() && learnt().contains(&"kalanoro".into()));
    }

    #[test]
    fn the_language_of_a_text_is_known() {
        assert_eq!(written_in("Les étudiants de la faculté"), Some(Tongue::French));
        assert_eq!(written_in("The students of our university"), Some(Tongue::English));
        assert_eq!(written_in("Ny mpianatra eto amin'ny oniversite"), Some(Tongue::Malagasy));
        assert_eq!(written_in("Rakotomalala Rasoanaivo"), None);
    }
}
