//! Les sous-titres : une piste de textes datés, posée sur toute la vidéo. Ils naissent d'une voix écoutée ou sont
//! écrits à la main, et se retouchent un par un.

pub(crate) mod cut;
mod clear;
mod draw;
mod look;
pub mod mend;
mod place;
mod stack;

use crate::Within;
pub use draw::area;
pub(crate) use draw::draw;
pub use look::{Look, SIZES, Style};

use crate::forms::Frame;
use crate::listen::Heard;
use crate::model::Project;
use crate::text;
use cut::Word;
pub(crate) use place::Passage;
use place::{Spot, TOUCH};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// La voix d'où vient un sous-titre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Une vidéo du projet.
    Video(u64),
    /// Un son du projet.
    Sound(u64),
}

/// Tous les sous-titres et leur apparence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub items: Vec<Caption>,
    pub look: Look,
    #[serde(default = "yes")]
    pub shown: bool,
    #[serde(default)]
    pub locked: bool,
    /// Vrai dès qu'un bloc a été déplacé, coupé ou fusionné à la main : changer de style ne redécoupe plus.
    #[serde(default)]
    pub arranged: bool,
    /// Leur place dans les autres formats : celle de tous, puis celles des sous-titres réglés à part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) forms: Vec<(crate::forms::Size, Vec<(Option<u64>, crate::forms::Frame)>)>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: u64,
    pub text: String,
    /// Début et fin, au temps de la voix ou, écrit à la main, au temps de la vidéo.
    pub from: f64,
    pub to: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Source>,
    /// Début et fin de chaque mot, au même temps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<[f64; 2]>,
    /// Apparence propre à ce sous-titre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// Mots mis en valeur, choisis à la main. Rien : le logiciel choisit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strong: Option<Vec<String>>,
}

/// Un sous-titre tel qu'il passe dans la vidéo.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: u64,
    /// Rang parmi les morceaux du même sous-titre.
    pub piece: usize,
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// Instants de chaque mot dans la vidéo.
    pub said: Vec<[f64; 2]>,
    /// Vrai s'il touche celui d'avant, celui d'après.
    pub joined: [bool; 2],
    /// Mots mis en valeur, choisis à la main.
    pub strong: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Plus court sous-titre.
pub const LEAST: f64 = 0.1;
/// Durée d'un sous-titre écrit à la main.
const NEW: f64 = 2.0;

impl Track {
    pub fn new(w: u32, h: u32) -> Track {
        Track { items: Vec::new(), look: Look::new(Style::Film, w, h), shown: true, locked: false, arranged: false, forms: Vec::new() }
    }

    pub fn get(&self, id: u64) -> Option<&Caption> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Caption> {
        self.items.iter_mut().find(|c| c.id == id)
    }

    pub(crate) fn sanitize(&mut self) {
        self.look.sanitize();
        let ok = |v: f64| v.is_finite() && v.abs() < 1e6;
        self.items.retain(|c| ok(c.from) && ok(c.to) && c.to > c.from);
        for c in &mut self.items {
            c.look.iter_mut().for_each(Look::sanitize);
            if c.said.len() != text::words(&c.text).len() || !c.said.iter().flatten().all(|v| ok(*v)) {
                c.said = spread(&text::words(&c.text), c.from, c.to);
            }
        }
    }
}

/// Répartit des mots entre deux instants, selon leur longueur.
fn spread(words: &[&str], from: f64, to: f64) -> Vec<[f64; 2]> {
    let long = |w: &&str| w.chars().count() as f64 + 1.5;
    let total = words.iter().map(long).sum::<f64>().max(1.0);
    let mut done = 0.0;
    let one = |w| {
        let a = done;
        done += long(w);
        [a, done].map(|v| from + (to - from) * v / total)
    };
    words.iter().map(one).collect()
}

/// Place d'un mot dans son texte.
fn slot(text: &str, word: &str) -> Range<usize> {
    let a = word.as_ptr() as usize - text.as_ptr() as usize;
    a..a + word.len()
}

/// La partie d'un texte qui contient ces mots.
fn part<'a>(s: &'a str, words: &Range<usize>) -> &'a str {
    let all = text::words(s);
    if *words == (0..all.len()) {
        return s;
    }
    match all.get(words.clone()) {
        Some([a, .., b]) => &s[slot(s, a).start..slot(s, b).end],
        Some([a]) => a,
        _ => "",
    }
}

/// Un mot sans sa ponctuation ni ses majuscules.
fn plain(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Longueur de la plus longue suite de mots communs, à partir de chaque couple de mots.
fn common(a: &[String], b: &[String]) -> Vec<Vec<u32>> {
    let mut best = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
        }
    }
    best
}

/// Moments où deux projets ne montrent pas les mêmes sous-titres.
pub fn changes(a: &Project, b: &Project) -> Vec<Range<f64>> {
    fn seen(p: &Project) -> HashMap<(u64, usize), (Shown, &Look)> {
        let Some(t) = p.captions.as_ref().filter(|t| t.shown) else { return HashMap::new() };
        let looks: HashMap<u64, &Look> = t.items.iter().map(|c| (c.id, c.look.as_ref().unwrap_or(&t.look))).collect();
        p.subtitles().into_iter().map(|s| ((s.id, s.piece), (looks[&s.id], s))).map(|(k, (l, s))| (k, (s, l))).collect()
    }
    if a.captions == b.captions && a.scenes == b.scenes && a.sounds == b.sounds {
        return Vec::new();
    }
    let (x, y) = (seen(a), seen(b));
    let other = |m: &HashMap<(u64, usize), (Shown, &Look)>, n: &HashMap<(u64, usize), (Shown, &Look)>| -> Vec<Range<f64>> {
        m.iter().filter(|(k, v)| n.get(k) != Some(v)).map(|(_, v)| v.0.start..v.0.end).collect()
    };
    let mut all = [other(&x, &y), other(&y, &x)].concat();
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut out: Vec<Range<f64>> = Vec::new();
    for r in all {
        match out.last_mut() {
            Some(l) if r.start <= l.end + 1e-6 => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Instant de chaque mot d'un texte écrit, d'après les mots entendus. Rien si la voix dit autre chose.
pub fn follow(text: &str, heard: &[Heard]) -> Option<Vec<f64>> {
    let (first, last) = (heard.first()?, heard.last()?);
    let old: Vec<&str> = heard.iter().map(|w| w.text.as_str()).collect();
    let new = text::words(text);
    let bare = |l: &[&str]| l.iter().map(|w| plain(w)).collect::<Vec<_>>();
    if common(&bare(&old), &bare(&new))[0][0] as usize * 3 < new.len() {
        return None;
    }
    let said: Vec<[f64; 2]> = heard.iter().map(|w| [w.from, w.to]).collect();
    Some(retime(&old, &said, &new, (first.from, last.to)).into_iter().map(|w| w[0]).collect())
}

/// Les mots d'un texte corrigé, avec leurs instants : ceux qui n'ont pas changé gardent le leur.
fn retime(old: &[&str], said: &[[f64; 2]], new: &[&str], (from, to): (f64, f64)) -> Vec<[f64; 2]> {
    let (a, b): (Vec<String>, Vec<String>) = (old.iter().map(|w| plain(w)).collect(), new.iter().map(|w| plain(w)).collect());
    let (n, m) = (a.len(), b.len());
    let best = common(&a, &b);
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(m);
    let (mut i, mut j) = (0, 0);
    while j < m {
        let (i0, j0) = (i, j);
        while i < n && j < m && a[i] != b[j] {
            if best[i + 1][j] >= best[i][j + 1] { i += 1 } else { j += 1 }
        }
        if j < m && i == n {
            j = m;
        }
        // Les mots nouveaux prennent la place de ceux qu'ils remplacent, sinon celle qui reste entre leurs voisins.
        if j > j0 {
            let before = out.last().map_or(from, |w| w[1]);
            let after = said.get(i).map_or(to, |w| w[0]);
            let (mut lo, hi) = if i > i0 { (said[i0][0], said[i - 1][1]) } else { (before, after) };
            if hi - lo < 0.06 * (j - j0) as f64
                && let Some(w) = out.last_mut()
            {
                lo = (w[0] + w[1]) / 2.0;
                w[1] = lo;
            }
            out.extend(spread(&new[j0..j], lo.min(hi), hi));
        }
        if j < m {
            out.push(said[i]);
            (i, j) = (i + 1, j + 1);
        }
    }
    out
}

impl Track {
    /// Change de format. Ce qu'on avait réglé dans celui-ci revient ; sinon, chaque réglage prend la valeur prévue.
    pub(crate) fn turn(&mut self, from: crate::forms::Size, to: crate::forms::Size) {
        let mut all = vec![(None, Frame::of(&self.look))];
        all.extend(self.items.iter().filter_map(|c| Some((Some(c.id), Frame::of(c.look.as_ref()?)))));
        self.forms.retain(|f| f.0 != from);
        self.forms.push((from, all));
        self.forms.sort_by_key(|f| f.0);
        let known = self.forms.iter().find(|f| f.0 == to).map_or(Vec::new(), |f| f.1.clone());
        let give = |look: &mut Look, id: Option<u64>| match known.iter().find(|k| k.0 == id) {
            Some((_, spot)) => spot.give(look),
            None => look.fit(from, to),
        };
        give(&mut self.look, None);
        for c in &mut self.items {
            let id = c.id;
            c.look.iter_mut().for_each(|l| give(l, Some(id)));
        }
    }
}

impl Project {
    /// Les sous-titres dans l'ordre où ils passent, sans jamais deux en même temps.
    pub fn subtitles(&self) -> Vec<Shown> {
        let passages = self.passages();
        let spots = self.spots(&passages);
        (0..spots.len()).map(|i| self.show(&passages, &spots, i)).collect()
    }

    /// Le sous-titre à l'écran à cet instant.
    pub fn subtitle_at(&self, t: f64) -> Option<Shown> {
        self.captions.as_ref().filter(|c| !c.items.is_empty())?;
        let passages = self.passages();
        let spots = self.spots(&passages);
        let i = spots.iter().position(|s| t >= s.start - 1e-9 && t < s.end - 1e-9)?;
        Some(self.show(&passages, &spots, i))
    }

    /// Apparence d'un sous-titre.
    pub fn look_of(&self, id: u64) -> Option<&Look> {
        let t = self.captions.as_ref()?;
        Some(t.get(id)?.look.as_ref().unwrap_or(&t.look))
    }

    fn show(&self, passages: &[Passage], spots: &[Spot], i: usize) -> Shown {
        let s = &spots[i];
        let c = &self.captions.as_ref().expect("une piste").items[s.item];
        let time = |w: &[f64; 2]| {
            let own = || passages[s.first..=s.last].iter().filter(|p| p.of == c.of);
            let u = (w[0] + w[1]) / 2.0;
            let p = own().find(|p| p.time(u) < p.end + 1e-6).or(own().last()).expect("un passage");
            w.map(|u| p.time(u).within(s.start, s.end))
        };
        Shown {
            id: c.id,
            piece: s.piece,
            start: s.start,
            end: s.end,
            text: part(&c.text, &s.words).to_string(),
            said: c.said[s.words.clone()].iter().map(time).collect(),
            joined: [
                i > 0 && s.start - spots[i - 1].end < TOUCH,
                spots.get(i + 1).is_some_and(|n| n.start - s.end < TOUCH),
            ],
            strong: c.strong.clone(),
        }
    }

    /// Les voix du projet : celles des vidéos et des sons posés, dans l'ordre où elles passent.
    pub fn voices(&self) -> Vec<Source> {
        let mut out: Vec<Source> = Vec::new();
        for p in self.passages() {
            if let Some(of) = p.of.filter(|of| !out.contains(of)) {
                out.push(of);
            }
        }
        out
    }

    /// Là où passe cette voix, dans l'ordre de la vidéo.
    pub(crate) fn voice_passages(&self, of: Source) -> Vec<Passage> {
        self.passages().into_iter().filter(|p| p.of == Some(of)).collect()
    }

    /// Partie d'une voix utilisée dans la vidéo, avec un peu de marge : rallonger un clip ne demande pas de réécouter.
    pub fn voice_span(&self, of: Source) -> Option<(f64, f64)> {
        const SPARE: f64 = 20.0;
        let spans = self.passages().into_iter().filter(|p| p.of == Some(of)).map(|p| p.span());
        let (a, b) = spans.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        Some(((a - SPARE).max(0.0), b + SPARE))
    }

    /// Range les mots d'une voix à la place de ses anciens sous-titres. Renvoie le nombre de sous-titres.
    pub fn caption_words(&mut self, of: Source, words: &[Heard]) -> usize {
        let (w, h) = (self.width, self.height);
        let track = self.captions.get_or_insert_with(|| Track::new(w, h));
        track.items.retain(|c| c.of != Some(of));
        track.shown = true;
        if track.items.iter().all(|c| c.of.is_none()) {
            track.arranged = false;
        }
        let look = track.look.clone();
        let items = self.compose(of, &look, words, &[]);
        let n = items.len();
        self.captions.as_mut().expect("une piste").items.extend(items);
        n
    }

    /// Découpe des mots en sous-titres. `ids` : à qui appartient chaque mot, pour ne pas changer d'identité.
    fn compose(&mut self, of: Source, look: &Look, heard: &[Heard], ids: &[u64]) -> Vec<Caption> {
        let mut known: HashMap<String, f32> = HashMap::new();
        let mut width = |s: &str| *known.entry(s.into()).or_insert_with(|| draw::width(self, look, s));
        let space = width("n n") - width("nn");
        let words: Vec<Word> =
            heard.iter().map(|w| Word { width: width(&w.text), text: w.text.clone(), at: [w.from, w.to] }).collect();
        let cuts = cut::cut(&words, look.room(self, space));
        let mut spans: Vec<(f64, f64)> = cuts.iter().map(|r| (words[r.start].at[0], words[r.end - 1].at[1])).collect();
        cut::breathe(&mut spans);
        let mut used = Vec::new();
        let mut out = Vec::new();
        for (r, (from, to)) in cuts.into_iter().zip(spans) {
            let id = match ids.get(r.start).filter(|id| !used.contains(*id)) {
                Some(id) => *id,
                None => self.new_id(),
            };
            used.push(id);
            let part = &words[r];
            let text = part.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let said = align(&text, part);
            out.push(Caption { id, text, from, to: to.max(from + LEAST), of: Some(of), said, look: None, strong: None });
        }
        out
    }

    /// Redécoupe les sous-titres des voix selon leur style. Le texte et l'heure des mots ne changent pas.
    pub fn recut(&mut self) {
        let Some(track) = &mut self.captions else { return };
        track.arranged = false;
        let look = track.look.clone();
        let mut items = std::mem::take(&mut track.items);
        items.sort_by(|a, b| a.from.total_cmp(&b.from));
        // Les mots mis en valeur à la main le restent dans le nouveau découpage.
        let strong: HashMap<u64, Vec<String>> = items.iter().filter_map(|c| Some((c.id, c.strong.clone()?))).collect();
        let mut out = Vec::new();
        let mut open: Vec<(Source, Vec<Heard>, Vec<u64>)> = Vec::new();
        let mut done = Vec::new();
        for c in items {
            // Ce qui est écrit à la main ou a sa propre apparence reste tel quel.
            let Some(of) = c.of.filter(|_| c.look.is_none()) else {
                if let Some(k) = open.iter().position(|o| Some(o.0) == c.of) {
                    done.push(open.remove(k));
                }
                out.push(c);
                continue;
            };
            let k = open.iter().position(|o| o.0 == of).unwrap_or_else(|| {
                open.push((of, Vec::new(), Vec::new()));
                open.len() - 1
            });
            for (w, at) in text::words(&c.text).into_iter().zip(&c.said) {
                open[k].1.push(Heard { text: w.into(), from: at[0], to: at[1] });
                open[k].2.push(c.id);
            }
        }
        done.extend(open);
        for (of, words, ids) in done {
            let mut from = 0;
            for mut c in self.compose(of, &look, &words, &ids) {
                let n = c.said.len();
                let was = ids.iter().skip(from).take(n).zip(words.iter().skip(from));
                let kept = was.filter_map(|(id, w)| Some((strong.get(id)?, plain(&w.text))));
                let list: Vec<(bool, String)> = kept.map(|(l, w)| (l.contains(&w), w)).collect();
                if !list.is_empty() {
                    let chosen: Vec<String> = list.iter().filter(|l| l.0).map(|l| l.1.clone()).collect();
                    // « Aucun » ne vaut que si tout le bloc vient de sous-titres sans mot fort.
                    let none = list.len() == n && ids[from..from + n].iter().all(|id| strong[id].is_empty());
                    c.strong = if chosen.is_empty() && !none { None } else { Some(chosen) };
                }
                from += n;
                out.push(c);
            }
        }
        self.captions.as_mut().expect("une piste").items = out;
    }

    /// Change l'apparence commune ; ceux qui ont la leur la gardent. Renvoie vrai s'il faut ensuite redécouper.
    pub fn set_look(&mut self, look: Look) -> bool {
        let Some(track) = &mut self.captions else { return false };
        let cut = !track.arranged && track.look.breaks(&look);
        track.look = look;
        cut
    }

    /// Change le style de tous les sous-titres ; ceux qui en avaient un à eux le prennent aussi.
    pub fn restyle(&mut self, look: Look) {
        let Some(track) = &mut self.captions else { return };
        track.look = look;
        track.items.iter_mut().for_each(|c| c.look = None);
        if !track.arranged {
            self.recut();
        }
    }

    /// Adapte les sous-titres à un nouveau format.
    pub(crate) fn fit_captions(&mut self, old: (u32, u32)) {
        let new = (self.width, self.height);
        let Some(track) = &mut self.captions else { return };
        track.look.fit(old, new);
        track.items.iter_mut().filter_map(|c| c.look.as_mut()).for_each(|l| l.fit(old, new));
        if !track.arranged {
            self.recut();
        }
    }

    // ------------------------------------------------------------ retouches

    /// Le sous-titre visé et ses voisins.
    fn spot(&self, id: u64, piece: usize) -> Option<(Vec<Passage>, Vec<Spot>, usize)> {
        let items = &self.captions.as_ref()?.items;
        let passages = self.passages();
        let spots = self.spots(&passages);
        let i = spots.iter().position(|s| items[s.item].id == id && s.piece == piece)?;
        Some((passages, spots, i))
    }

    /// Fait d'un morceau un sous-titre à part entière, quand la voix a été coupée au milieu. Renvoie son nouveau rang.
    fn detach(&mut self, id: u64, piece: usize) -> Option<usize> {
        let (passages, spots, i) = self.spot(id, piece)?;
        let s = &spots[i];
        let (k, words, start) = (s.item, s.words.clone(), s.start);
        let track = self.captions.as_ref()?;
        let c = track.items[k].clone();
        if words == (0..c.said.len()) {
            return Some(piece);
        }
        let (from, to) = (passages[s.first].source(s.start), passages[s.last].source(s.end));
        let all = c.said.len();
        let take = |c: &Caption, id: u64, r: Range<usize>, from: f64, to: f64| Caption {
            id,
            text: part(&c.text, &r).to_string(),
            said: c.said[r].to_vec(),
            from,
            to: to.max(from + 1e-3),
            ..c.clone()
        };
        let mut new = vec![take(&c, id, words.clone(), from, to)];
        if words.start > 0 {
            let id = self.new_id();
            new.push(take(&c, id, 0..words.start, c.from, from));
        }
        if words.end < all {
            let id = self.new_id();
            new.push(take(&c, id, words.end..all, to, c.to));
        }
        new.iter_mut().for_each(Caption::keep_strong);
        self.captions.as_mut()?.items.splice(k..=k, new);
        let (_, spots, _) = self.spot(id, 0)?;
        let items = &self.captions.as_ref()?.items;
        spots.iter().find(|s| items[s.item].id == id && (s.start - start).abs() < TOUCH).map(|s| s.piece)
    }

    /// Tire un bord jusqu'à l'instant `t` de la vidéo. Le voisin rencontré lui laisse la place.
    pub fn trim_caption(&mut self, id: u64, piece: usize, edge: Edge, t: f64) -> bool {
        let Some(piece) = self.detach(id, piece) else { return false };
        let Some((passages, spots, i)) = self.spot(id, piece) else { return false };
        let s = &spots[i];
        let near = if edge == Edge::Start { i.checked_sub(1) } else { Some(i + 1).filter(|i| *i < spots.len()) };
        let near = near.map(|k| &spots[k]);
        let t = match edge {
            Edge::Start => {
                let lo = near.map_or(0.0, |n| n.start + LEAST).max(passages[s.first].start);
                t.within(lo.min(s.start), (s.end - LEAST).max(s.start))
            }
            Edge::End => {
                let hi = near.map_or(f64::MAX, |n| n.end - LEAST).min(passages[s.last].tail);
                t.within((s.start + LEAST).min(s.end), hi.max(s.end))
            }
        };
        let pushed = near.filter(|n| if edge == Edge::Start { n.end > t } else { n.start < t });
        if let Some((other, rank)) = pushed.map(|n| (self.captions.as_ref().unwrap().items[n.item].id, n.piece))
            && other != id
            && let Some(rank) = self.detach(other, rank)
            && let Some((passages, spots, k)) = self.spot(other, rank)
        {
            let c = &mut self.captions.as_mut().unwrap().items[spots[k].item];
            match edge {
                Edge::Start => c.to = passages[spots[k].last].source(t),
                Edge::End => c.from = passages[spots[k].first].source(t),
            }
        }
        let u = passages[if edge == Edge::Start { s.first } else { s.last }].source(t);
        let track = self.captions.as_mut().unwrap();
        let c = track.get_mut(id).unwrap();
        match edge {
            Edge::Start => c.from = u,
            Edge::End => c.to = u,
        }
        track.arranged = true;
        true
    }

    /// Déplace un sous-titre pour qu'il commence à l'instant `t`, ou là où il tient le plus près.
    pub fn move_caption(&mut self, id: u64, piece: usize, t: f64) -> bool {
        let Some(piece) = self.detach(id, piece) else { return false };
        let Some((passages, spots, i)) = self.spot(id, piece) else { return false };
        let s = &spots[i];
        let (head, tail) = (&passages[s.first], &passages[s.last]);
        let len = s.end - s.start;
        let mut free = head.start;
        let mut best: Option<f64> = None;
        let others = spots.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| (o.start, o.end));
        for (a, b) in others.chain([(tail.tail, tail.tail)]) {
            let hi = a.min(tail.tail) - len;
            if hi >= free - 1e-6 {
                let at = t.within(free, hi.max(free));
                if best.is_none_or(|x| (at - t).abs() < (x - t).abs()) {
                    best = Some(at);
                }
            }
            free = free.max(b);
        }
        let Some(at) = best else { return false };
        let p = passages[s.first..=s.last].iter().filter(|p| p.of == head.of).find(|p| at < p.end).unwrap_or(tail);
        let (from, to) = (p.source(at), p.source(at + len));
        let track = self.captions.as_mut().unwrap();
        let c = &mut track.items[s.item];
        let d = from - head.source(s.start);
        c.said.iter_mut().flatten().for_each(|v| *v += d);
        (c.from, c.to) = (from, to);
        track.arranged = true;
        true
    }

    /// Coupe un sous-titre à l'instant `t` : chaque moitié garde les mots dits de son côté. Renvoie la seconde.
    pub fn split_caption(&mut self, id: u64, piece: usize, t: f64) -> Option<u64> {
        let (_, spots, i) = self.spot(id, piece)?;
        let inside = t > spots[i].start + LEAST - 1e-6 && t < spots[i].end - LEAST + 1e-6;
        if !inside || spots[i].words.len() < 2 {
            return None;
        }
        let piece = self.detach(id, piece)?;
        let (passages, spots, i) = self.spot(id, piece)?;
        let s = &spots[i];
        let p = passages[s.first..=s.last].iter().filter(|p| p.of == passages[s.first].of).find(|p| t < p.end);
        let u = p.unwrap_or(&passages[s.last]).source(t);
        let new = self.new_id();
        let track = self.captions.as_mut()?;
        let c = &mut track.items[s.item];
        let n = c.said.len();
        let k = c.said.partition_point(|w| (w[0] + w[1]) / 2.0 < u).within(1, n - 1);
        let mut b = Caption { id: new, text: part(&c.text, &(k..n)).to_string(), from: u, ..c.clone() };
        b.said = c.said.split_off(k);
        (c.text, c.to) = (part(&c.text, &(0..k)).to_string(), u);
        c.keep_strong();
        b.keep_strong();
        track.items.insert(s.item + 1, b);
        track.arranged = true;
        Some(new)
    }

    /// Réunit un sous-titre et celui qui passe après lui.
    pub fn join_caption(&mut self, id: u64, piece: usize) -> bool {
        let Some((_, spots, i)) = self.spot(id, piece) else { return false };
        let Some(next) = spots.get(i + 1).map(|n| (self.captions.as_ref().unwrap().items[n.item].id, n.piece)) else {
            return false;
        };
        if next.0 == id {
            return false;
        }
        let Some(rank) = self.detach(next.0, next.1) else { return false };
        let Some(piece) = self.detach(id, piece) else { return false };
        let (Some((passages, spots, i)), Some((_, _, k))) = (self.spot(id, piece), self.spot(next.0, rank)) else { return false };
        let (a, b) = (&spots[i], &spots[k]);
        let (one, two) = (self.show(&passages, &spots, i), self.show(&passages, &spots, k));
        let (home, away) = (&passages[a.last], &passages[b.first]);
        let same = home.of == away.of;
        let end = home.source(b.end);
        let track = self.captions.as_mut().unwrap();
        let mut other = track.items[b.item].clone();
        // D'une autre voix, ou d'un autre passage : ses instants sont traduits.
        if !same || a.last != b.first {
            other.said.iter_mut().flatten().for_each(|v| *v = home.source(away.time(*v)));
        }
        let c = &mut track.items[a.item];
        c.text = [c.text.trim_end(), other.text.trim_start()].join(" ").trim().to_string();
        c.said.extend(other.said);
        if let Some(more) = other.strong {
            c.strong.get_or_insert_default().extend(more);
        }
        c.to = end.max(c.from + LEAST);
        if c.said.len() != text::words(&c.text).len() {
            c.said = spread(&text::words(&c.text), c.from, c.to);
        }
        track.items.remove(b.item);
        track.arranged = true;
        // Une voix qui s'arrête entre les deux emporterait la suite : le tout tient alors au temps de la vidéo.
        let whole = self.subtitles().iter().any(|s| s.id == id && s.said.len() == one.said.len() + two.said.len() && (s.end - two.end).abs() < TOUCH);
        if !whole && let Some(c) = self.captions.as_mut().and_then(|t| t.get_mut(id)) {
            (c.of, c.from, c.to) = (None, one.start, two.end);
            c.said = [one.said, two.said].concat();
        }
        true
    }

    /// Corrige le texte. Les mots inchangés gardent leur instant.
    pub fn write_caption(&mut self, id: u64, piece: usize, new: &str) -> bool {
        if self.detach(id, piece).is_none() {
            return false;
        }
        let Some(c) = self.captions.as_mut().and_then(|t| t.get_mut(id)) else { return false };
        c.write(new);
        true
    }

    /// Ajoute un sous-titre vide à l'instant `t`, ou dans la première place libre qui suit.
    pub fn add_caption(&mut self, t: f64) -> Option<u64> {
        let total = self.duration();
        let passages = self.passages();
        let (mut at, mut end, mut free) = (t.within(0.0, total), total, 0.0);
        for s in self.spots(&passages) {
            if s.end <= at + 1e-6 {
                free = s.end;
                continue;
            }
            if s.start > at + 3.0 * LEAST {
                end = s.start;
                break;
            }
            (at, free) = (s.end, s.end);
        }
        // Tout au bout de la vidéo, il commence un peu plus tôt.
        at = at.min(end - NEW / 2.0).max(free);
        let to = end.min(at + NEW);
        if to - at < LEAST {
            return None;
        }
        // Près d'une voix sous-titrée, il la suit aussi.
        let track = self.captions.as_ref();
        let known = |of: Option<Source>| of.is_some() && track.is_some_and(|t| t.items.iter().any(|c| c.of == of));
        let home = passages.iter().find(|p| known(p.of) && p.start <= at && to <= p.tail);
        let (of, from, to) = home.map_or((None, at, to), |p| (p.of, p.source(at), p.source(to)));
        let id = self.new_id();
        let (w, h) = (self.width, self.height);
        let track = self.captions.get_or_insert_with(|| Track::new(w, h));
        track.shown = true;
        track.items.push(Caption { id, text: String::new(), from, to, of, said: Vec::new(), look: None, strong: None });
        Some(id)
    }

    pub fn drop_caption(&mut self, id: u64, piece: usize) -> bool {
        if self.detach(id, piece).is_none() {
            return false;
        }
        self.captions.as_mut().unwrap().items.retain(|c| c.id != id);
        true
    }

    /// Retire les sous-titres sans texte.
    pub fn tidy_captions(&mut self) {
        if let Some(t) = &mut self.captions {
            t.items.retain(|c| !c.text.trim().is_empty());
        }
    }

    /// Remplace des mots partout. Renvoie le nombre de remplacements.
    pub fn replace_words(&mut self, old: &str, new: &str) -> usize {
        let mut n = 0;
        for c in self.captions.iter_mut().flat_map(|t| &mut t.items) {
            let found = find(&c.text, old);
            if found.is_empty() {
                continue;
            }
            n += found.len();
            let mut text = c.text.clone();
            for r in found.into_iter().rev() {
                let upper = text[r.clone()].chars().next().is_some_and(char::is_uppercase);
                let given = old.trim().chars().next().is_some_and(char::is_uppercase);
                let mut put = new.trim().to_string();
                // En début de phrase, le nouveau mot prend la majuscule de l'ancien.
                if upper && !given && let Some(first) = put.chars().next() {
                    put = first.to_uppercase().chain(put[first.len_utf8()..].chars()).collect();
                }
                text.replace_range(r, &put);
            }
            c.write(&text);
        }
        n
    }
}

impl Caption {
    fn write(&mut self, new: &str) {
        let said = {
            let (old, now) = (text::words(&self.text), text::words(new));
            if old == now { None } else { Some(retime(&old, &self.said, &now, (self.from, self.to))) }
        };
        if let Some(said) = said {
            self.said = said;
        }
        self.text = new.to_string();
        self.keep_strong();
    }
}

/// Instants des mots d'un texte fait de mots dits, qu'une ponctuation peut réunir.
fn align(text: &str, words: &[Word]) -> Vec<[f64; 2]> {
    let mut at = 0;
    let places: Vec<Range<usize>> = words
        .iter()
        .map(|w| {
            at += w.text.len() + 1;
            at - 1 - w.text.len()..at - 1
        })
        .collect();
    text::words(text)
        .into_iter()
        .map(|w| {
            let s = slot(text, w);
            let mut own = words.iter().zip(&places).filter(|(_, p)| p.start < s.end && s.start < p.end).map(|(w, _)| w.at);
            let first = own.next().unwrap_or_default();
            [first[0], own.last().unwrap_or(first)[1]]
        })
        .collect()
}

/// Où se trouvent ces mots dans un texte, entiers, sans regarder les majuscules.
fn find(text: &str, wanted: &str) -> Vec<Range<usize>> {
    let same = |c: char| match c {
        '’' => '\'',
        c if c.is_whitespace() => ' ',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    let want: Vec<char> = wanted.trim().chars().map(same).collect();
    let all: Vec<(usize, char)> = text.char_indices().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while !want.is_empty() && i + want.len() <= all.len() {
        let end = i + want.len();
        let edge = |k: Option<&(usize, char)>| k.is_none_or(|c| !c.1.is_alphanumeric());
        let whole = edge(i.checked_sub(1).and_then(|k| all.get(k))) && edge(all.get(end));
        if whole && all[i..end].iter().zip(&want).all(|(a, b)| same(a.1) == *b) {
            out.push(all[i].0..all.get(end).map_or(text.len(), |c| c.0));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Les textes à l'écran, pour les essais d'à côté.
#[cfg(test)]
pub(crate) fn list_for_tests(p: &Project) -> Vec<String> {
    p.subtitles().into_iter().map(|s| s.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, Sound};
    use crate::model::*;
    use crate::video::Video;
    use std::sync::Arc;

    /// Un mot par demi-seconde, à partir de `from`.
    fn heard(s: &str, from: f64) -> Vec<Heard> {
        let one = |(i, w): (usize, &str)| Heard { text: w.into(), from: from + 0.5 * i as f64, to: from + 0.5 * i as f64 + 0.4 };
        s.split(' ').enumerate().map(one).collect()
    }

    fn layer(p: &mut Project, asset: u64, scene: usize, start: f64, end: f64, take: Take) -> u64 {
        let id = p.new_id();
        let kind = Kind::Image(ImageProps { video: Some(take), ..ImageProps::new(asset, vec2(1920.0, 1080.0)) });
        p.scenes[scene].layers.push(Layer::new(id, "Vidéo", kind, start, end));
        id
    }

    /// Dix secondes de vidéo où l'on parle à partir d'une seconde, dans une scène de douze.
    fn project() -> (Project, u64, u64) {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 12.0;
        let v = p.keep_video(Arc::new(Video::lost("/voix.mp4".into(), 1920, 1080, 10.0)));
        let l = layer(&mut p, v, 0, 0.0, 10.0, Take::default());
        let mut words = heard("Nous sommes venus étudier.", 1.0);
        words.extend(heard("La vie est simple ici.", 5.0));
        assert_eq!(p.caption_words(Source::Video(v), &words), 2);
        (p, v, l)
    }

    fn list(p: &Project) -> Vec<(f64, f64, String)> {
        let near = |v: f64| (v * 100.0).round() / 100.0;
        let all = p.subtitles();
        assert!(all.windows(2).all(|w| w[0].end <= w[1].start + 1e-9), "{all:?}");
        for s in &all {
            assert_eq!(s.said.len(), text::words(&s.text).len(), "{s:?}");
            assert!(s.said.iter().all(|w| w[0] >= s.start - 1e-6 && w[1] <= s.end + 1e-6 && w[0] <= w[1]), "{s:?}");
            assert!(s.said.windows(2).all(|w| w[0][0] <= w[1][0]), "{s:?}");
        }
        for c in &p.captions.as_ref().unwrap().items {
            assert_eq!(c.said.len(), text::words(&c.text).len(), "{c:?}");
        }
        all.into_iter().map(|s| (near(s.start), near(s.end), s.text)).collect()
    }

    fn texts(p: &Project) -> Vec<String> {
        list(p).into_iter().map(|s| s.2).collect()
    }

    fn take(p: &mut Project, id: u64) -> &mut Take {
        p.scenes.iter_mut().flat_map(|s| &mut s.layers).find(|l| l.id == id).unwrap().take_mut().unwrap()
    }

    fn at(p: &mut Project, id: u64) -> &mut Layer {
        p.scenes.iter_mut().flat_map(|s| &mut s.layers).find(|l| l.id == id).unwrap()
    }

    const A: &str = "Nous sommes venus étudier.";
    const B: &str = "La vie est simple ici.";

    #[test]
    fn a_shorter_voice_changes_the_picture() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 12.0;
        let a = Arc::new(Audio::decode("voix", crate::audio::wav(&vec![[0, 0]; 80_000], 8_000)).unwrap());
        let of = p.keep_audio(a.clone());
        let id = p.new_id();
        p.sounds.push(Sound::new(id, of, &a, 0.0));
        p.caption_words(Source::Sound(of), &heard("Nous sommes venus étudier la vie est simple ici.", 1.0));
        let end = p.subtitles().last().unwrap().end;
        // Le volume ne change rien à l'image ; la fin de la voix, si.
        let mut q = p.clone();
        q.sounds[0].volume = 0.5.into();
        assert!(q.same_picture(&p) && changes(&p, &q).is_empty());
        q.sounds[0].len = 3.0;
        assert!(!q.same_picture(&p));
        let all = changes(&p, &q);
        assert!(all.first().unwrap().start < 3.0 && (all.last().unwrap().end - end).abs() < 1e-6);
        q.captions = None;
        p.captions = None;
        assert!(q.same_picture(&p));
    }

    #[test]
    fn written_words_take_the_time_of_the_words_heard() {
        let h = heard("Ce n'est jamais une question de chance", 1.0);
        // Une faute, un mot en trop, une ponctuation : chacun trouve sa place.
        let t = follow("ce n'est\njamais vraiment une questions de chance !", &h).unwrap();
        assert_eq!(t.len(), 8);
        assert_eq!((t[0], t[1], t[2], t[4], t[5], t[7]), (1.0, 1.5, 2.0, 2.5, 3.0, 4.0));
        assert!(t[3] > t[2] && t[3] <= t[4]);
        assert!(follow("Bienvenue à tous les nouveaux étudiants", &h).is_none());
        assert!(follow("Bonjour", &[]).is_none());
    }

    #[test]
    fn the_common_look_changes_without_touching_the_special_ones() {
        let (mut p, ..) = project();
        let own = Look { color: Color::BLACK, ..Look::new(Style::Film, 1920, 1080) };
        let id = p.subtitles()[1].id;
        p.captions.as_mut().unwrap().get_mut(id).unwrap().look = Some(own.clone());
        // Une couleur ne change pas le découpage, un style si.
        let film = p.captions.as_ref().unwrap().look.clone();
        assert!(!p.set_look(Look { color: Color::BLACK, x: 0.2, ..film.clone() }));
        assert!(p.set_look(Look::new(Style::Single, 1920, 1080)));
        assert_eq!(p.look_of(id), Some(&own));
        p.captions.as_mut().unwrap().arranged = true;
        assert!(!p.set_look(film));
    }

    #[test]
    fn captions_follow_their_video() {
        let (mut p, _, l) = project();
        assert_eq!(list(&p), [(1.0, 3.2, A.into()), (5.0, 7.7, B.into())]);
        // Déplacée d'une seconde.
        (at(&mut p, l).start, at(&mut p, l).end) = (1.0, 11.0);
        assert_eq!(list(&p), [(2.0, 4.2, A.into()), (6.0, 8.7, B.into())]);
        // Deux fois plus lente.
        (at(&mut p, l).start, at(&mut p, l).end) = (0.0, 12.0);
        take(&mut p, l).speed = 0.5;
        assert_eq!(list(&p), [(2.0, 6.4, A.into()), (10.0, 12.0, "La vie".into())]);
        // Cachée : plus rien.
        at(&mut p, l).visible = false;
        assert!(list(&p).is_empty());
    }

    #[test]
    fn a_shorter_video_hides_words_and_a_longer_one_brings_them_back() {
        let (mut p, _, l) = project();
        let whole = list(&p);
        at(&mut p, l).end = 6.0;
        assert_eq!(list(&p), [(1.0, 3.2, A.into()), (5.0, 6.0, "La vie".into())]);
        at(&mut p, l).end = 4.0;
        assert_eq!(texts(&p), [A]);
        at(&mut p, l).end = 10.0;
        assert_eq!(list(&p), whole);
    }

    #[test]
    fn a_cut_without_loss_changes_nothing_and_a_removed_part_takes_its_words() {
        let (mut p, v, l) = project();
        let whole = list(&p);
        at(&mut p, l).end = 6.0;
        let second = layer(&mut p, v, 0, 6.0, 10.0, Take { from: 6.0, ..Take::default() });
        assert_eq!(list(&p), whole);
        // La seconde moitié part dans une autre scène : la phrase est dite en deux morceaux.
        at(&mut p, second).visible = false;
        let next = Scene::new(900, "Scène 2", 8.0, Fill::solid(Color::WHITE));
        p.scenes.push(next);
        layer(&mut p, v, 1, 1.0, 5.0, Take { from: 6.0, ..Take::default() });
        assert_eq!(texts(&p), [A, "La vie", "est simple ici."]);
        // Corriger un morceau ne touche pas l'autre.
        let part = p.subtitles().pop().unwrap();
        assert!(p.write_caption(part.id, part.piece, "est belle ici."));
        assert_eq!(texts(&p), [A, "La vie", "est belle ici."]);
    }

    #[test]
    fn a_video_shown_twice_is_captioned_twice_but_not_its_silent_copy() {
        let (mut p, v, _) = project();
        layer(&mut p, v, 0, 0.0, 10.0, Take { muted: true, ..Take::default() });
        assert_eq!(texts(&p), [A, B]);
        layer(&mut p, v, 0, 8.0, 12.0, Take { from: 0.5, ..Take::default() });
        assert_eq!(texts(&p), [A, B, A]);
    }

    #[test]
    fn a_loop_is_captioned_once() {
        let (mut p, _, l) = project();
        at(&mut p, l).end = 12.0;
        *take(&mut p, l) = Take { looped: true, from: 4.0, ..Take::default() };
        assert_eq!(list(&p), [(1.0, 3.7, B.into())]);
    }

    #[test]
    fn a_sound_is_followed_too_and_its_last_caption_may_stay_longer() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 12.0;
        let audio = Arc::new(Audio::made(vec![[0; 2]; 48_000 * 3]));
        let a = p.keep_audio(audio.clone());
        let id = p.new_id();
        p.sounds.push(Sound { start: 2.0, ..Sound::new(id, a, &audio, 0.0) });
        p.caption_words(Source::Sound(a), &heard("Nous sommes venus étudier ici.", 0.55));
        assert_eq!(list(&p), [(2.55, 5.25, "Nous sommes venus étudier ici.".into())]);
        let s = p.subtitles().remove(0);
        assert!(p.trim_caption(s.id, 0, Edge::End, 8.0));
        assert_eq!(list(&p)[0].1, 8.0);
        assert_eq!(p.voices(), [Source::Sound(a)]);
        // Coupé, le son ne laisse pas dépasser son texte.
        p.sounds[0].len = 1.0;
        assert_eq!(list(&p), [(2.55, 3.0, "Nous".into())]);
    }

    #[test]
    fn edges_are_pulled_and_push_their_neighbour() {
        let (mut p, _, _) = project();
        let [a, b] = [0, 1].map(|i| p.subtitles()[i].id);
        assert!(p.trim_caption(a, 0, Edge::Start, 0.4));
        assert!(p.trim_caption(a, 0, Edge::End, 5.5));
        assert_eq!(list(&p), [(0.4, 5.5, A.into()), (5.5, 7.7, B.into())]);
        // Le voisin garde toujours un peu de place, et la vidéo borne le reste.
        p.trim_caption(a, 0, Edge::End, 60.0);
        assert_eq!(list(&p)[1], (7.6, 7.7, B.into()));
        p.trim_caption(b, 0, Edge::End, 60.0);
        assert_eq!(list(&p)[1], (7.6, 10.0, B.into()));
        p.trim_caption(b, 0, Edge::Start, 60.0);
        assert_eq!(list(&p)[1], (9.9, 10.0, B.into()));
        assert!(p.captions.as_ref().unwrap().arranged);
        assert!(!p.trim_caption(12345, 0, Edge::End, 3.0));
    }

    #[test]
    fn a_caption_moves_to_the_nearest_free_place() {
        let (mut p, _, _) = project();
        let a = p.subtitles()[0].id;
        assert!(p.move_caption(a, 0, 2.0));
        assert_eq!(list(&p)[0], (2.0, 4.2, A.into()));
        assert_eq!(p.subtitles()[0].said[0][0], 2.0);
        p.move_caption(a, 0, 4.0);
        assert_eq!(list(&p)[0], (2.8, 5.0, A.into()));
        // De l'autre côté du voisin, s'il y a la place.
        p.move_caption(a, 0, 7.4);
        assert_eq!(texts(&p), [B, A]);
        assert_eq!(list(&p)[1].0, 7.7);
        p.move_caption(a, 0, -5.0);
        assert_eq!(list(&p)[0], (0.0, 2.2, A.into()));
    }

    #[test]
    fn cutting_and_joining_share_the_words() {
        let (mut p, _, _) = project();
        let a = p.subtitles()[0].id;
        assert_eq!(p.split_caption(a, 0, 1.02), None);
        let b = p.split_caption(a, 0, 2.0).unwrap();
        assert_eq!(list(&p)[..2], [(1.0, 2.0, "Nous sommes".into()), (2.0, 3.2, "venus étudier.".into())]);
        assert_eq!(p.subtitles()[1].id, b);
        assert!(p.join_caption(a, 0));
        assert_eq!(list(&p), [(1.0, 3.2, A.into()), (5.0, 7.7, B.into())]);
        assert!(p.join_caption(a, 0));
        assert_eq!(list(&p), [(1.0, 7.7, format!("{A} {B}"))]);
        assert!(!p.join_caption(a, 0));
        // Un seul mot ne se coupe pas.
        p.write_caption(a, 0, "Bonjour");
        assert_eq!(p.split_caption(a, 0, 4.0), None);
    }

    #[test]
    fn two_voices_join_without_losing_a_word() {
        let mut p = Project::blank(Aspect::Wide);
        p.scenes[0].duration = 12.0;
        let mut of = Vec::new();
        for (start, len) in [(0.0, 4.0), (6.0, 4.0)] {
            let a = Arc::new(Audio::decode("voix", crate::audio::wav(&vec![[0, 0]; (len * 8_000.0) as usize], 8_000)).unwrap());
            let id = p.keep_audio(a.clone());
            let sid = p.new_id();
            p.sounds.push(Sound::new(sid, id, &a, start));
            p.sounds.last_mut().unwrap().start = start;
            of.push(id);
        }
        p.caption_words(Source::Sound(of[0]), &heard("Bonjour à tous.", 1.0));
        p.caption_words(Source::Sound(of[1]), &heard("Merci beaucoup.", 1.0));
        let (a, end) = (p.subtitles()[0].id, p.subtitles()[1].end);
        assert_eq!(texts(&p), ["Bonjour à tous.", "Merci beaucoup."]);
        assert!(p.join_caption(a, 0));
        assert_eq!(list(&p), [(1.0, (end * 1000.0).round() / 1000.0, "Bonjour à tous. Merci beaucoup.".into())]);
        assert_eq!(p.subtitles()[0].said[3][0], 7.0);
    }

    #[test]
    fn correcting_keeps_the_time_of_the_other_words() {
        let (mut p, _, _) = project();
        let a = p.subtitles()[0].id;
        let before = p.subtitles()[0].said.clone();
        p.write_caption(a, 0, "Nous étions vraiment venus, étudier\u{a0}!");
        let s = p.subtitles().remove(0);
        assert_eq!(s.said.len(), 5);
        assert_eq!([s.said[0], s.said[3], s.said[4]], [before[0], before[2], before[3]]);
        assert!(s.said[1][0] == before[1][0] && s.said[2][1] == before[1][1]);
        // Un mot ajouté entre deux mots serrés prend un peu de place au premier.
        p.write_caption(a, 0, "Nous étions vraiment bien venus, étudier\u{a0}!");
        list(&p);
        // Effacer tout le texte ne casse rien ; le bloc vide part ensuite.
        p.write_caption(a, 0, "  ");
        assert_eq!(list(&p).len(), 2);
        p.write_caption(a, 0, "De retour");
        assert_eq!(list(&p)[0], (1.0, 3.2, "De retour".into()));
        p.write_caption(a, 0, "");
        p.tidy_captions();
        assert_eq!(texts(&p), [B]);
    }

    #[test]
    fn a_new_caption_takes_a_free_place() {
        let (mut p, _, _) = project();
        let id = p.add_caption(1.5).unwrap();
        p.write_caption(id, 0, "Un texte à moi");
        assert_eq!(list(&p)[1], (3.2, 5.0, "Un texte à moi".into()));
        let last = p.add_caption(11.9).unwrap();
        p.write_caption(last, 0, "Fin");
        assert_eq!(list(&p).last().unwrap().1, 12.0);
        assert!(p.drop_caption(id, 0) && p.drop_caption(last, 0));
        assert_eq!(texts(&p), [A, B]);
        // Sans aucune voix, la piste se crée toute seule.
        let mut q = Project::blank(Aspect::Tall);
        let id = q.add_caption(1.0).unwrap();
        q.write_caption(id, 0, "Bonjour");
        assert_eq!(list(&q), [(1.0, 3.0, "Bonjour".into())]);
        q.scenes[0].duration = 2.0;
        assert_eq!(list(&q), [(1.0, 2.0, "Bonjour".into())]);
    }

    #[test]
    fn words_are_replaced_everywhere() {
        let (mut p, _, l) = project();
        p.write_caption(p.subtitles()[0].id, 0, "Nous l’université. NOUS nous");
        assert_eq!(p.replace_words("nous", "ils"), 3);
        assert_eq!(p.replace_words("L'Université", "l'école"), 1);
        assert_eq!(texts(&p)[0], "Ils l'école. Ils ils");
        assert_eq!(p.replace_words("v", "w") + p.replace_words("  ", "w") + p.replace_words("absent", "w"), 0);
        at(&mut p, l).visible = true;
        list(&p);
    }

    #[test]
    fn a_new_style_cuts_again_unless_arranged_by_hand() {
        let (mut p, _, _) = project();
        p.write_caption(p.subtitles()[1].id, 0, "La vie est vraiment simple ici.");
        let ids: Vec<u64> = p.subtitles().iter().map(|s| s.id).collect();
        p.restyle(Look::new(Style::Color, 1080, 1920));
        assert_eq!(p.subtitles().iter().map(|s| s.text.clone()).collect::<Vec<_>>().join(" "), format!("{A} La vie est vraiment simple ici."));
        assert!(p.subtitles().len() > 2);
        assert!(ids.iter().all(|id| p.subtitles().iter().any(|s| s.id == *id)));
        p.restyle(Look::new(Style::Film, 1920, 1080));
        assert_eq!(texts(&p), [A, "La vie est vraiment simple ici."]);
        p.split_caption(ids[0], 0, 2.0).unwrap();
        p.restyle(Look::new(Style::Band, 1920, 1080));
        assert_eq!(texts(&p).len(), 3);
        p.recut();
        assert_eq!(texts(&p).len(), 2);
    }

    #[test]
    fn listening_again_replaces_only_that_voice() {
        let (mut p, v, _) = project();
        let mine = p.add_caption(9.0).unwrap();
        p.captions.as_mut().unwrap().get_mut(mine).unwrap().of = None;
        p.write_caption(mine, 0, "À moi");
        p.caption_words(Source::Video(v), &heard("Un seul texte.", 1.0));
        assert_eq!(texts(&p), ["Un seul texte.", "À moi"]);
        p.caption_words(Source::Video(v), &[]);
        assert_eq!(texts(&p), ["À moi"]);
    }

    #[test]
    fn captions_are_saved_and_old_projects_have_none() {
        let (mut p, v, _) = project();
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(q.captions, p.captions);
        assert!(q.next_id > q.captions.as_ref().unwrap().items.iter().map(|c| c.id).max().unwrap());
        let old = Project::blank(Aspect::Wide).to_json().unwrap().replace("\"version\":12", "\"version\":11");
        assert!(!old.contains("captions"));
        assert_eq!(Project::from_json(&old).unwrap().captions, None);
        // Un fichier abîmé ne casse rien.
        let c = &mut p.captions.as_mut().unwrap().items;
        c[0].said.pop();
        (c[1].from, c[1].to) = (3.0, 1.0);
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(texts(&q), [A]);
        // Une voix retirée du projet emporte ses sous-titres.
        p.scenes[0].layers.clear();
        p.drop_unused_assets();
        assert!(!p.videos.contains_key(&v) && p.captions.unwrap().items.is_empty());
    }

    #[test]
    fn another_project_brings_its_captions() {
        let (other, _, _) = project();
        let mut p = Project::fresh(Aspect::Wide);
        p.add_caption(1.0);
        p.lay(other, 5.0, false);
        assert_eq!(p.subtitles().iter().filter(|s| !s.text.is_empty()).map(|s| s.start).collect::<Vec<_>>(), [6.0, 10.0]);
        let ids: Vec<u64> = p.subtitles().iter().map(|s| s.id).collect();
        assert!((1..ids.len()).all(|i| !ids[..i].contains(&ids[i])));
    }

    #[test]
    fn a_new_format_keeps_captions_in_place() {
        let (mut p, _, _) = project();
        p.captions.as_mut().unwrap().look.x = 0.3;
        p.set_size(1080, 1920);
        let look = &p.captions.as_ref().unwrap().look;
        assert_eq!((look.x, look.y), (0.3, Look::new(Style::Film, 1080, 1920).y));
        list(&p);
    }

    #[test]
    fn a_varying_speed_keeps_words_with_the_voice() {
        use crate::ramp::{Ramp, RampKind};
        let (mut p, _, l) = project();
        take(&mut p, l).ramp = Some(Ramp::new(RampKind::Action, 0.0, 10.0, Some(5.0)));
        let t = take(&mut p, l).clone();
        let s = p.subtitles();
        for (s, first) in s.iter().zip([1.0, 5.0]) {
            assert!((t.source(s.start, 10.0) - first).abs() < 1e-6);
        }
        let id = s[1].id;
        p.trim_caption(id, 0, Edge::End, s[1].start + 1.0);
        assert!((p.subtitles()[1].end - s[1].start - 1.0).abs() < 1e-6);
    }
}
