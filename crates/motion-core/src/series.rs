//! Une suite d'écrans : « 3 choses à savoir », les rubriques d'un journal. Chaque point y a son écran entier, avec son
//! fond, sa photo, sa transition et ses bruitages.
//!
//! Ajouter un point copie un écran et repousse la suite ; en retirer un referme le vide. Les numéros, les barres
//! d'avancement et le total suivent, et chaque texte trouve sa taille et ses lignes dans la place prévue.

use crate::Within;
use crate::block::Block;
use crate::forms::Size;
use crate::list::{ListItem, ListStyle, Words};
use crate::model::*;
use crate::presets::{Motion, Preset};
use crate::{follow, templates};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Écrans au plus dans une suite.
pub const MOST: usize = 12;
const NEAR: f64 = 0.03;
/// En dessous, des textes côte à côte se lisent mieux l'un sous l'autre.
const NARROW: f32 = 0.6;
const LEAST: f32 = 0.3;
const TIGHTER: f32 = 0.78;
/// Plus petite taille confortable, dans une image de 1080 de côté.
const LEGIBLE: f32 = 26.0;

/// Un texte de l'écran, tel qu'on l'a écrit. Le calque, lui, porte les retours à la ligne calculés.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: u64,
    pub text: String,
    /// Taille voulue. Elle diminue quand il le faut.
    pub size: f32,
    /// Où il a été posé. Ailleurs, c'est qu'on l'a déplacé à la main : il y reste.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// Les calques du modèle dans cet écran. Son début et sa fin sont les leurs.
    pub ids: Vec<u64>,
    pub slots: Vec<Slot>,
    /// Le calque de son numéro, et le bloc de ses barres d'avancement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<u64>,
    /// Son habillage : deux écrans voisins n'ont pas le même.
    #[serde(default)]
    pub look: u32,
    /// Place des textes : gauche, haut, droite, bas.
    pub zone: [f32; 4],
    /// Hauteur où ils commencent, ou leur milieu avec `middle`.
    pub anchor: f32,
    #[serde(default)]
    pub middle: bool,
    pub gap: f32,
    /// Côte à côte sur une ligne, plutôt que l'un sous l'autre.
    #[serde(default)]
    pub beside: bool,
    /// Même au plus petit, le texte se lit mal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crowded: bool,
    /// Sa mise en page dans les autres formats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) forms: Vec<(Size, Page)>,
}

/// La mise en page d'un écran dans un format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Page {
    zone: [f32; 4],
    anchor: f32,
    middle: bool,
    gap: f32,
    beside: bool,
    /// Taille, place et mots de chaque texte.
    slots: Vec<(f32, Option<[f32; 2]>, String)>,
}

/// Comment une ligne collée se partage entre les textes d'un écran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Share {
    /// « Le titre : l'explication ».
    Phrase,
    /// Deux groupes de mots de longueurs voisines.
    Words,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub screens: Vec<Screen>,
    /// Le texte qui dit combien il y en a.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    pub share: Share,
    /// Barres d'avancement : gauche, milieu en hauteur, droite, épaisseur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<[f32; 4]>,
    /// Leur place dans les autres formats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) forms: Vec<(Size, [f32; 4])>,
}

/// Un écran voulu : celui qui portait ce numéro, ou un nouveau, et ses textes.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub from: Option<usize>,
    pub texts: Vec<String>,
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split_whitespace()
}

fn same(a: &str, b: &str) -> bool {
    words(a).eq(words(b))
}

const SMALL: [&str; 32] = [
    "et", "ou", "à", "de", "du", "des", "la", "le", "les", "un", "une", "en", "au", "aux", "par", "sur", "sous", "dans", "pour", "avec", "sans", "nos", "notre", "vos", "votre", "the", "of", "and", "to", "in", "for", "&",
];

/// Finit par un petit mot, « et », « de », qui va avec le suivant.
fn hangs(s: &str) -> bool {
    words(s).last().is_some_and(|w| SMALL.contains(&w.to_lowercase().as_str()))
}

impl Screen {
    /// Temps qu'il faut pour le lire.
    fn need(texts: &[String]) -> f64 {
        0.4 + texts.iter().map(|t| words(t).count()).sum::<usize>() as f64 * 0.22
    }

    /// Mêmes calques, sous leurs nouveaux numéros.
    fn moved(&self, pairs: &[(u64, u64)]) -> Screen {
        let to = |id: u64| pairs.iter().find(|p| p.0 == id).map(|p| p.1);
        let mut s = self.clone();
        s.ids = self.ids.iter().filter_map(|id| to(*id)).collect();
        s.slots.retain_mut(|s| to(s.id).map(|id| s.id = id).is_some());
        (s.number, s.steps, s.photo) = (self.number.and_then(to), self.steps.and_then(to), self.photo.and_then(to));
        s
    }
}

impl Series {
    pub fn rows(&self) -> Vec<Row> {
        self.screens.iter().enumerate().map(|(i, s)| Row { from: Some(i), texts: s.slots.iter().map(|s| s.text.clone()).collect() }).collect()
    }

    /// L'écran où se trouve ce calque.
    pub fn screen_of(&self, id: u64) -> Option<usize> {
        self.screens.iter().position(|s| s.ids.contains(&id))
    }

    /// Les textes qu'elle tient elle-même : ils ne s'écrivent pas ailleurs.
    pub fn holds(&self, id: u64) -> bool {
        self.total == Some(id) || self.screens.iter().any(|s| s.number == Some(id) || s.slots.iter().any(|s| s.id == id))
    }

    /// Les textes d'une ligne collée. Rien si elle est vide.
    pub fn read(&self, line: &str) -> Option<Vec<String>> {
        let line = ListItem::read(line, ListStyle::Dots)?.text;
        let n = self.screens.iter().map(|s| s.slots.len()).max().unwrap_or(1);
        let two = |a: &str, b: &str| Some(vec![a.trim().to_string(), b.trim().to_string()]);
        if n < 2 {
            return Some(vec![line]);
        }
        for cut in ["\t", " : ", " :", ": ", " – ", " — ", " - "] {
            if let Some((a, b)) = line.split_once(cut)
                && !a.trim().is_empty()
            {
                return two(a, b);
            }
        }
        if self.share == Share::Words {
            let long = |s: &str| s.trim().chars().count() as i32;
            let cut = line.match_indices(' ').map(|m| line.split_at(m.0)).min_by_key(|(a, b)| (long(a) - long(b)).abs() + if hangs(a) { 100 } else { 0 });
            if let Some((a, b)) = cut {
                return two(a, b);
            }
        }
        two(&line, "")
    }

    pub(crate) fn moved(&self, pairs: &[(u64, u64)]) -> Series {
        let total = self.total.and_then(|id| pairs.iter().find(|p| p.0 == id).map(|p| p.1));
        Series { screens: self.screens.iter().map(|s| s.moved(pairs)).collect(), total, ..self.clone() }
    }

    /// Le format de l'image a changé.
    pub(crate) fn refit(&mut self, k: f32, from: Vec2, to: Vec2) {
        let (x, y) = (|v: f32| (v - from.x) * k + to.x, |v: f32| (v - from.y) * k + to.y);
        for s in &mut self.screens {
            s.zone = [x(s.zone[0]), y(s.zone[1]), x(s.zone[2]), y(s.zone[3])];
            (s.anchor, s.gap) = (y(s.anchor), s.gap * k);
            s.slots.iter_mut().filter_map(|s| s.at.as_mut()).for_each(|a| *a = [x(a[0]), y(a[1])]);
        }
        if let Some(b) = &mut self.bars {
            *b = [x(b[0]), y(b[1]), x(b[2]), b[3] * k];
        }
    }
}

/// Barres d'avancement : `n` traits, remplis jusqu'à l'écran `now`, qui se remplit pendant `long` secondes.
pub(crate) fn bars(id: u64, [x0, y, x1, h]: [f32; 4], (n, now): (usize, usize), long: f64, (low, high): (Fill, Fill), next: &mut dyn FnMut() -> u64) -> Layer {
    let gap = (h * 24.0 / 14.0).min((x1 - x0) * 0.3 / n.max(1) as f32);
    let w = (x1 - x0 - gap * n.saturating_sub(1) as f32) / n.max(1) as f32;
    let mut layers = Vec::new();
    let mut put = |name: &str, i: usize, fill: &Fill| {
        let mut s = ShapeProps::new(ShapeKind::Rect, w, h);
        s.radius = h / 2.0;
        let mut l = Layer::new(next(), name, Kind::Shape(s), 0.0, long);
        (l.pos, l.fill) = (vec2(x0 + w * (i as f32 + 0.5) + gap * i as f32, y).into(), fill.clone());
        if name != TRACK && i == now {
            let mut m = Motion::new(Preset::Wipe, long as f32).dir(Dir::Right);
            m.glide = true;
            l.enter = Some(m);
        }
        layers.push(l);
    };
    for i in 0..n {
        put(TRACK, i, &low);
        if i <= now {
            put("Étape en cours", i, &high);
        }
    }
    let pivot = vec2((x0 + x1) / 2.0, y);
    let half = vec2((x1 - x0) / 2.0, h / 2.0);
    let b = Block { layers, from: 0.0, pivot, area: [-half.x, -half.y, half.x, half.y], list: None };
    let mut l = Layer::new(id, "Avancement", Kind::Block(b), 0.0, long);
    l.pos = pivot.into();
    l
}

const TRACK: &str = "Étape";

/// Un écran et ce qu'il devient.
struct Move {
    /// Début et fin d'avant.
    old: (f64, f64),
    by: f64,
    /// Secondes ajoutées à la fin.
    more: f64,
}

impl Move {
    fn apply(&self, l: &mut Layer) {
        if self.more > 0.0 && l.end >= self.old.1 - NEAR && l.take().is_none_or(|t| t.looped) {
            let len = l.len();
            l.stretch_to(l.end + self.more);
            l.late_keys(len, self.more);
            l.fit_block();
        }
        (l.start, l.end) = (l.start + self.by, l.end + self.by);
    }
}

fn is_pass(l: &Layer) -> bool {
    matches!(l.kind, Kind::Pass(_))
}

impl Screen {
    fn page(&self) -> Page {
        let slots = self.slots.iter().map(|s| (s.size, s.at, s.text.clone())).collect();
        Page { zone: self.zone, anchor: self.anchor, middle: self.middle, gap: self.gap, beside: self.beside, slots }
    }

    /// Prend cette mise en page. Vrai si ses textes ne sont plus ceux pour qui elle a été faite.
    fn take(&mut self, p: &Page) -> bool {
        (self.zone, self.anchor, self.middle, self.gap, self.beside) = (p.zone, p.anchor, p.middle, p.gap, p.beside);
        let mut new = self.slots.len() != p.slots.len();
        for (s, (size, at, text)) in self.slots.iter_mut().zip(&p.slots) {
            (s.size, s.at) = (*size, *at);
            new |= !same(&s.text, text);
        }
        new
    }
}

fn put<T>(list: &mut Vec<(Size, T)>, size: Size, v: T) {
    list.retain(|e| e.0 != size);
    list.push((size, v));
    list.sort_by_key(|e| e.0);
}

impl Series {
    /// Retient la mise en page de la même suite, dessinée pour un autre format.
    pub(crate) fn learn(&mut self, o: &Series, size: Size) {
        for (s, t) in self.screens.iter_mut().zip(&o.screens) {
            put(&mut s.forms, size, t.page());
        }
        if let Some(b) = o.bars {
            put(&mut self.forms, size, b);
        }
    }

    /// Vrai si elle ne connaît pas encore d'autre format.
    pub(crate) fn is_plain(&self) -> bool {
        self.screens.iter().all(|s| s.forms.is_empty())
    }

    /// Reprend ce que son modèle sait des autres formats, s'il a la même mise en page.
    pub(crate) fn recall(&mut self, model: &Series) {
        for (i, s) in self.screens.iter_mut().enumerate() {
            let like = model.screens.iter().find(|m| m.zone == s.zone && m.look == s.look).or(model.screens.get(i)).or(model.screens.last());
            if let Some(m) = like.filter(|m| m.zone == s.zone) {
                s.forms.clone_from(&m.forms);
            }
        }
        if self.bars == model.bars {
            self.forms.clone_from(&model.forms);
        }
    }
}

impl Project {
    /// Les suites prennent leur mise en page dans ce format.
    pub(crate) fn turn_series(&mut self, from: Size, to: Size) {
        let (w, h) = (to.0 as f32, to.1 as f32);
        for i in 0..self.series.len() {
            let mut s = self.series[i].clone();
            for c in &mut s.screens {
                let now = c.page();
                put(&mut c.forms, from, now);
                let known = c.forms.iter().find(|f| f.0 == to).map(|f| f.1.clone());
                let new = match &known {
                    Some(p) => c.take(p),
                    None => {
                        (c.zone, c.anchor, c.middle) = ([w * 0.08, h * 0.14, w * 0.92, h * 0.8], h * 0.47, true);
                        c.slots.iter_mut().for_each(|s| s.at = None);
                        true
                    }
                };
                if new {
                    if known.is_none() {
                        // Calculée pour ce format, la place des calques ne vient pas de la personne.
                        let ids: Vec<u64> = c.slots.iter().map(|s| s.id).collect();
                        for id in ids {
                            if let Some(l) = self.part_of(id).and_then(|p| self.part_mut(p).layer_mut(id)) {
                                l.scale = vec2(1.0, 1.0).into();
                            }
                        }
                    }
                    self.lay_screen(c);
                }
            }
            if let Some(b) = s.bars {
                put(&mut s.forms, from, b);
                let zone = s.forms.iter().find(|f| f.0 == to).map_or([w * 0.08, h * 0.06, w * 0.92, b[3]], |f| f.1);
                s.bars = Some(zone);
                self.turn_bars(&s, zone);
            }
            self.series[i] = s;
        }
    }

    fn turn_bars(&mut self, s: &Series, zone: [f32; 4]) {
        for (k, c) in s.screens.iter().enumerate() {
            let Some(l) = c.steps.and_then(|id| self.part_of(id).and_then(|p| self.part_mut(p).layer_mut(id))) else { continue };
            let long = l.len();
            let Some(b) = l.block_mut() else { continue };
            let some = Fill::solid(Color::WHITE);
            let new = bars(0, zone, (s.screens.len(), k), long, (some.clone(), some), &mut || 0);
            let new = new.block().unwrap();
            if new.layers.len() != b.layers.len() {
                continue;
            }
            (b.pivot, b.area) = (new.pivot, new.area);
            for (a, n) in b.layers.iter_mut().zip(&new.layers) {
                a.pos.clone_from(&n.pos);
                if let (Kind::Shape(a), Kind::Shape(n)) = (&mut a.kind, &n.kind) {
                    (a.size, a.radius) = (n.size.clone(), n.radius);
                }
            }
        }
    }

    /// Oublie les écrans dont les textes n'existent plus sur la timeline, et remet les autres dans l'ordre du temps.
    pub(crate) fn tidy_series(&mut self) {
        if self.series.is_empty() {
            return;
        }
        let at: BTreeMap<u64, f64> = self.layers().map(|l| (l.id, l.start)).collect();
        for s in &mut self.series {
            for c in &mut s.screens {
                c.ids.retain(|id| at.contains_key(id));
                c.slots.retain(|s| at.contains_key(&s.id));
            }
            s.screens.retain(|c| !c.slots.is_empty());
            let first = |c: &Screen| c.ids.iter().filter_map(|id| at.get(id)).fold(f64::MAX, |a, b| a.min(*b));
            s.screens.sort_by(|a, b| first(a).total_cmp(&first(b)));
        }
        self.series.retain(|s| !s.screens.is_empty());
    }

    /// Début et fin d'un écran, dans la vidéo.
    pub fn screen_span(&self, s: &Screen) -> Option<(f64, f64)> {
        let mut all = s.ids.iter().filter_map(|id| self.layer(*id));
        let first = all.next()?;
        Some(all.fold((first.start, first.end), |r, l| (r.0.min(l.start), r.1.max(l.end))))
    }

    /// Un texte de la suite a été changé ailleurs : dans l'image, ou dans ses propres réglages. Il se remet en page.
    pub fn settle_series(&mut self) {
        for i in 0..self.series.len() {
            let (mut rows, mut new) = (self.series[i].rows(), false);
            for (r, s) in rows.iter_mut().zip(&self.series[i].screens) {
                for (t, slot) in r.texts.iter_mut().zip(&s.slots) {
                    if let Some(now) = self.layer(slot.id).and_then(|l| l.text()).filter(|n| !same(&n.text, t)) {
                        // Les retours à la ligne calculés ne sont pas les siens.
                        let own = if t.contains('\n') { now.text.clone() } else { now.text.replace('\n', " ") };
                        (*t, new) = (own, true);
                    }
                }
            }
            if new {
                self.set_series(i, &rows);
            }
        }
    }

    /// Range, ajoute ou retire des écrans, et change leurs textes. Ce qui vient après se décale.
    pub fn set_series(&mut self, i: usize, rows: &[Row]) {
        let Some(old) = self.series.get(i).cloned() else { return };
        let n = old.screens.len();
        let rows = &rows[..rows.len().min(MOST)];
        let mut seen = vec![false; n];
        let valid = rows.iter().filter_map(|r| r.from).all(|f| f < n && !std::mem::replace(&mut seen[f], true));
        let Some(part) = old.screens.first().and_then(|s| self.part_of(*s.ids.first()?)) else { return };
        if rows.is_empty() || !valid || !old.screens.iter().all(|s| s.ids.iter().all(|id| self.part_of(*id) == Some(part))) {
            return;
        }
        let spans: Vec<(f64, f64)> = old.screens.iter().filter_map(|s| self.screen_span(s)).collect();
        if spans.len() != n {
            return;
        }
        let end = spans[n - 1].1;

        // À qui est chaque calque : à un écran, ou à la transition qui le quitte.
        let mut of: BTreeMap<u64, usize> = BTreeMap::new();
        let mut cuts: Vec<Vec<u64>> = vec![Vec::new(); n];
        let mut into = Vec::new();
        for l in &self.part(part).layers {
            let own = old.screens.iter().position(|s| s.ids.contains(&l.id));
            let touch = |t: f64| l.start <= t + NEAR && l.end >= t - NEAR;
            if is_pass(l) {
                if let Some(k) = spans.iter().position(|s| touch(s.1)) {
                    cuts[k].push(l.id);
                } else if touch(spans[0].0) {
                    into.push(l.id);
                }
            } else if let Some(k) = own.or_else(|| spans.iter().position(|s| l.start >= s.0 - NEAR && l.end <= s.1 + NEAR)) {
                of.insert(l.id, k);
            }
        }

        // Un nouvel écran prend l'habillage le moins vu, différent de celui de ses voisins.
        let mut looks: Vec<Option<u32>> = rows.iter().map(|r| r.from.map(|f| old.screens[f].look)).collect();
        for j in 0..rows.len() {
            if looks[j].is_none() {
                let beside = [j.checked_sub(1).and_then(|k| looks[k]), looks.get(j + 1).copied().flatten()];
                let used = |s: &Screen| looks.iter().filter(|l| **l == Some(s.look)).count();
                looks[j] = old.screens.iter().min_by_key(|s| (beside.contains(&Some(s.look)), used(s))).map(|s| s.look);
            }
        }

        let mut made: Vec<Layer> = Vec::new();
        let mut moves: BTreeMap<usize, Move> = BTreeMap::new();
        let mut passes: BTreeMap<u64, f64> = BTreeMap::new();
        let mut all_pairs: Vec<(u64, u64)> = Vec::new();
        let mut screens = Vec::new();
        let mut t = spans[0].0;
        let mut last = t;
        let layers = self.part(part).layers.clone();
        for (j, r) in rows.iter().enumerate() {
            let src = r.from.unwrap_or_else(|| old.screens.iter().position(|s| Some(s.look) == looks[j]).unwrap_or(0));
            let (a, b) = spans[src];
            let texts: Vec<String> = if r.texts.is_empty() { vec![String::new()] } else { r.texts.clone() };
            // On n'allonge que ce qu'on vient d'écrire.
            let fresh = r.from.is_none_or(|f| old.screens[f].slots.iter().zip(&texts).any(|(s, t)| s.text != *t));
            let more = if fresh { (Screen::need(&texts) - (b - a)).max(0.0) } else { 0.0 };
            let m = Move { old: (a, b), by: t - a, more: (more * 10.0).ceil() / 10.0 };
            let long = b - a + m.more;
            let mut s = old.screens[src].clone();
            if r.from.is_none() {
                let mut pairs = Vec::new();
                let from = made.len();
                for l in layers.iter().filter(|l| of.get(&l.id) == Some(&src)) {
                    // Ce qu'on a ajouté soi-même à l'autre écran lui reste.
                    if s.ids.contains(&l.id) || matches!(l.kind, Kind::Ground | Kind::Camera(_)) {
                        let mut l = l.clone();
                        pairs.extend(l.renumber(&mut || self.new_id()));
                        m.apply(&mut l);
                        made.push(l);
                    }
                }
                made[from..].iter_mut().for_each(|l| follow::remap(l, &pairs));
                s = s.moved(&pairs);
                all_pairs.extend(pairs);
            }
            for (k, s) in s.slots.iter_mut().enumerate() {
                s.text = texts.get(k).cloned().unwrap_or_default();
            }
            screens.push((s, fresh));
            if r.from.is_some() {
                moves.insert(src, m);
            }
            last = t + long;
            // La transition qui suit : celle de cette place, ou une copie d'une autre.
            if j + 1 == rows.len() {
                cuts[n - 1].iter().for_each(|id| _ = passes.insert(*id, last - end));
            } else if j + 1 < n {
                cuts[j].iter().for_each(|id| _ = passes.insert(*id, last - spans[j].1));
            } else {
                let like = (1..n).map(|k| (j + k) % n).filter(|k| k + 1 < n).find(|k| !cuts[*k].is_empty());
                let (ids, at) = like.map_or((&into, spans[0].0), |k| (&cuts[k], spans[k].1));
                for l in layers.iter().filter(|l| ids.contains(&l.id)) {
                    let mut l = l.clone();
                    let pairs = l.renumber(&mut || self.new_id());
                    follow::remap(&mut l, &pairs);
                    (l.start, l.end) = (l.start + last - at, l.end + last - at);
                    made.push(l);
                    all_pairs.extend(pairs);
                }
            }
            t = last + if j + 1 < n { spans[j + 1].0 - spans[j].1 } else { 0.0 };
        }

        // Ce qui s'en va : les écrans retirés, et les transitions en trop.
        let by = last - end;
        let gone: Vec<u64> = layers.iter().map(|l| l.id).filter(|id| of.get(id).is_some_and(|k| !moves.contains_key(k)) || cuts.iter().flatten().any(|c| c == id) && !passes.contains_key(id)).collect();
        if !gone.is_empty() {
            self.unhook_from(part, &gone, spans[0].0);
        }
        let s = self.part_mut(part);
        s.layers.retain(|l| !gone.contains(&l.id));
        for l in &mut s.layers {
            if let Some(m) = of.get(&l.id).and_then(|k| moves.get(k)) {
                m.apply(l);
            } else if let Some(d) = passes.get(&l.id) {
                (l.start, l.end) = (l.start + d, l.end + d);
            } else if l.start >= end - NEAR {
                (l.start, l.end) = (l.start + by, l.end + by);
            } else if l.end > end + NEAR {
                // Un logo posé sur toute la vidéo la couvre toujours ; une vidéo garde sa durée.
                if by.abs() > NEAR && l.take().is_none_or(|t| t.looped) {
                    let len = l.len();
                    l.stretch_to(l.end + by);
                    l.late_keys(len, l.len() - len);
                    l.fit_block();
                }
            } else if by < 0.0 && l.end > last + NEAR {
                let back = (l.end - last).min(l.start);
                (l.start, l.end) = (l.start - back, l.end - back);
            }
            if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind {
                c.focus.retain(|f| !gone.contains(&f.on));
            }
        }
        s.layers.extend(made);
        s.layers.sort_by_key(|l| l.track);
        for (a, b) in &all_pairs {
            self.links.iter_mut().filter(|g| g.contains(a)).for_each(|g| g.push(*b));
        }
        self.copy_cues(&all_pairs);
        if by.abs() > NEAR {
            let end = end + self.scene_start(part);
            self.sounds.iter_mut().filter(|s| s.cue.is_none_or(|c| c.on.is_none()) && s.start >= end - NEAR).for_each(|s| s.start += by);
            for c in self.captions.iter_mut().flat_map(|c| &mut c.items).filter(|c| c.of.is_none() && c.from >= end - NEAR) {
                c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]).for_each(|v| *v += by);
            }
        }

        let new: Vec<bool> = rows.iter().map(|r| r.from.is_none()).collect();
        for (k, (s, fresh)) in screens.iter_mut().enumerate() {
            if new[k] {
                self.other_photo(s);
            }
            if *fresh {
                self.lay_screen(s);
            }
        }
        self.series[i].screens = screens.into_iter().map(|s| s.0).collect();
        for k in 1..rows.len() {
            // Deux points qui se suivaient déjà gardent les couleurs qu'on leur a données.
            if rows[k - 1].from.is_none_or(|f| rows[k].from != Some(f + 1)) {
                self.vary(i, k);
            }
        }
        self.count_series(i);
        self.fit_length();
        self.place_cues();
        self.tidy_links();
    }

    /// Le fond d'un écran, et sa couleur.
    fn ground(&self, s: &Screen) -> Option<(u64, &Fill)> {
        let (a, b) = self.screen_span(s)?;
        self.layers().find(|l| matches!(l.kind, Kind::Ground) && l.start < b - NEAR && l.end > a + NEAR).map(|l| (l.id, &l.fill))
    }

    /// Un écran de la même couleur que le précédent prend celle d'un autre de la suite, différente de ses deux voisins.
    fn vary(&mut self, i: usize, k: usize) {
        let all = &self.series[i].screens;
        let fill = |k: usize| all.get(k).and_then(|s| self.ground(s)).map(|g| g.1);
        if all[k].photo.is_some() || fill(k) != fill(k - 1) {
            return;
        }
        let Some(from) = all.iter().enumerate().position(|(o, _)| fill(o).is_some() && fill(o) != fill(k) && fill(o) != fill(k + 1)) else { return };
        let (from, look) = (all[from].clone(), all[from].look);
        let pairs = [(self.ground(&from).map(|g| g.0), self.ground(&all[k]).map(|g| g.0)), (from.number, all[k].number)];
        for (a, b) in pairs {
            let Some((fill, b)) = a.and_then(|a| self.layer(a)).map(|l| l.fill.clone()).zip(b) else { continue };
            let Some(part) = self.part_of(b) else { continue };
            if let Some(l) = self.part_mut(part).layer_mut(b) {
                l.fill = fill;
            }
        }
        self.series[i].screens[k].look = look;
    }

    /// Une photo d'exemple qu'on ne voit pas encore, à la place de celle de l'écran copié.
    fn other_photo(&mut self, s: &Screen) {
        let Some(id) = s.photo else { return };
        let shown: Vec<_> = self.layers().filter(|l| l.id != id).filter_map(|l| if let Kind::Image(p) = &l.kind { self.assets.get(&p.asset).cloned() } else { None }).collect();
        let Some(a) = templates::examples().into_iter().find(|a| !shown.iter().any(|b| b.name == a.name)) else { return };
        let asset = self.keep_asset(a);
        let Some(part) = self.part_of(id) else { return };
        if let Some(Kind::Image(p)) = self.part_mut(part).layer_mut(id).map(|l| &mut l.kind)
            && p.video.is_none()
        {
            p.asset = asset;
        }
    }

    /// Numéros, barres d'avancement et total.
    fn count_series(&mut self, i: usize) {
        let s = self.series[i].clone();
        let n = s.screens.len();
        let write = |p: &mut Project, id: Option<u64>, k: usize| {
            let Some(l) = id.and_then(|id| Some(p.part_of(id)?).and_then(|part| p.part_mut(part).layer_mut(id))) else { return };
            let named = l.text().is_some_and(|t| t.text == l.name);
            let Kind::Text(t) = &mut l.kind else { return };
            // Un numéro réécrit à la main, « N° 1 » ou « A », reste comme on l'a voulu.
            if t.text.trim().parse::<usize>().is_ok() {
                t.text = k.to_string();
                if named {
                    l.name = k.to_string();
                }
            }
        };
        write(self, s.total, n);
        for (k, c) in s.screens.iter().enumerate() {
            write(self, c.number, k + 1);
            let (Some(id), Some(zone)) = (c.steps, s.bars) else { continue };
            let Some(l) = self.layer(id) else { continue };
            let Some(b) = l.block() else { continue };
            let shown = |now: bool| b.layers.iter().find(|l| (l.name == TRACK) != now).map(|l| l.fill.clone());
            let (Some(low), Some(high)) = (shown(false), shown(true)) else { continue };
            let low_now = b.layers.iter().filter(|l| l.name == TRACK).count();
            if (low_now, b.layers.len() - low_now) == (n, k + 1) && b.layers.iter().all(|m| (m.end - l.len()).abs() < 1e-6) {
                continue;
            }
            let known: Vec<u64> = b.layers.iter().map(|l| l.id).collect();
            let (long, mut next, mut known) = (l.len(), self.next_id, known.into_iter());
            let new = bars(id, zone, (n, k), long, (low, high), &mut || {
                known.next().unwrap_or_else(|| {
                    next += 1;
                    next - 1
                })
            });
            self.next_id = next;
            let part = self.part_of(id).unwrap();
            if let Some(b) = self.part_mut(part).layer_mut(id).and_then(|l| l.block_mut()) {
                // Le bloc garde sa place, même déplacé à la main.
                b.layers.clone_from(&new.block().unwrap().layers);
            }
        }
    }

    /// Lignes, tailles et places des textes d'un écran.
    fn lay_screen(&mut self, s: &mut Screen) {
        struct Line {
            words: Words,
            size: f32,
            lh: f32,
            /// Largeur qu'il peut prendre.
            wide: f32,
            /// Une explication, sous un titre bien plus grand.
            small: bool,
        }
        let unit = self.width.min(self.height) as f32 / 1080.0;
        let Some(part) = s.slots.first().and_then(|t| self.part_of(t.id)) else { return };
        let mut all: Vec<Line> = Vec::new();
        for t in &s.slots {
            let Some((l, p)) = self.part(part).layer(t.id).and_then(|l| Some((l, l.text()?))) else { return };
            all.push(Line { words: Words::like(p, &t.text), size: t.size * l.scale.v.y.abs().max(1e-3), lh: p.line_height, wide: 0.0, small: false });
        }
        let [x0, y0, x1, y1] = s.zone;
        let (wide, tall) = (x1 - x0, y1 - y0);
        let big = all.iter().map(|l| l.size).fold(0.0, f32::max);
        for l in &mut all {
            l.small = l.size < big * 0.7;
            l.wide = wide * if l.small { 0.82 } else { 1.0 };
        }
        let blank = |l: &Line| l.words.longest() <= 0.0;
        // Taille de chacun quand tout est `k` fois plus grand : un mot trop long rétrécit seul, et une ligne à peine
        // trop longue aussi, plutôt que de se couper.
        let size = |l: &Line, k: f32| {
            let whole = l.words.whole();
            let long = if !l.small && whole * l.size * k * TIGHTER <= l.wide { whole } else { l.words.longest() };
            (l.size * k).min(l.wide / long.max(1e-3))
        };

        let row = |k: f32| {
            let w: Vec<f32> = all.iter().map(|l| l.words.whole() * l.size * k).collect();
            let gaps = all.iter().filter(|l| !blank(l)).count().saturating_sub(1) as f32;
            (w.iter().sum::<f32>() + gaps * s.gap * k, w)
        };
        let one = all.iter().all(|l| l.words.count() < 2);
        let fit = (wide / row(1.0).0.max(1e-3)).min(1.0);
        let mut put: Vec<(String, f32, [f32; 2])> = Vec::new();
        let mut least = f32::MAX;
        if s.beside && one && fit >= NARROW {
            let (full, w) = row(fit);
            let mut x = (x0 + x1 - full) / 2.0;
            for (l, w) in all.iter().zip(w) {
                put.push((l.words.cut(f32::MAX).join("\n"), l.size * fit, [x + w / 2.0, s.anchor]));
                least = least.min(l.size * fit);
                x += w + if blank(l) { 0.0 } else { s.gap * fit };
            }
        } else {
            let gap = if s.beside { 0.0 } else { s.gap };
            let mut k = 1.0;
            let (rows, high) = loop {
                let rows: Vec<Vec<String>> = all.iter().map(|l| if blank(l) { Vec::new() } else { l.words.even(l.wide / size(l, k) * 1.001) }).collect();
                // Une ligne rétrécie garde sa hauteur : ses voisines ne bougent pas.
                let high: Vec<f32> = all.iter().zip(&rows).map(|(l, r)| if r.len() == 1 { l.lh * l.size * k } else { r.len() as f32 * l.lh * size(l, k) }).collect();
                let gaps = rows.iter().filter(|r| !r.is_empty()).count().saturating_sub(1) as f32;
                if high.iter().sum::<f32>() + gaps * gap * k <= tall || k <= LEAST {
                    break (rows, high);
                }
                k *= 0.96;
            };
            let gaps = rows.iter().filter(|r| !r.is_empty()).count().saturating_sub(1) as f32;
            let full = high.iter().sum::<f32>() + gaps * gap * k;
            let top = if s.middle || s.beside { s.anchor - full / 2.0 } else { s.anchor };
            let mut y = top.within(y0, y1 - full);
            for ((l, r), h) in all.iter().zip(rows).zip(high) {
                let empty = r.is_empty();
                put.push((r.join("\n"), size(l, k), [(x0 + x1) / 2.0, y + h / 2.0]));
                if !empty {
                    least = least.min(size(l, k));
                    y += h + gap * k;
                }
            }
        }
        s.crowded = least < LEGIBLE * unit;
        for (slot, (text, size, at)) in s.slots.iter_mut().zip(put) {
            let Some(l) = self.part_mut(part).layer_mut(slot.id) else { continue };
            let k = l.scale.v.y.abs().max(1e-3);
            let named = l.text().is_some_and(|t| t.text.replace('\n', " ") == l.name);
            // Déplacé ou animé à la main, il reste où on l'a mis.
            let own = !l.pos.keys.is_empty() || slot.at.is_some_and(|a| (a[0] - l.pos.v.x).hypot(a[1] - l.pos.v.y) > 0.5);
            if !own {
                l.pos.v = vec2(at[0], at[1]);
                slot.at = Some(at);
            }
            if named {
                l.name = text.replace('\n', " ");
            }
            if let Kind::Text(t) = &mut l.kind {
                (t.text, t.size) = (text, size / k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cue::Hook;
    use crate::templates::ALL;

    const NAMES: [&str; 2] = ["3 choses à savoir", "Intro journal"];

    fn laid(name: &str, a: Aspect) -> Project {
        let mut p = Project::fresh(a);
        p.lay((ALL.iter().find(|t| t.name == name).unwrap().build)(a), 0.0, false);
        p
    }

    fn row(from: Option<usize>, texts: &[&str]) -> Row {
        Row { from, texts: texts.iter().map(|s| s.to_string()).collect() }
    }

    fn text(p: &Project, id: u64) -> String {
        p.layer(id).unwrap().text().unwrap().text.clone()
    }

    /// Les écrans se suivent sans trou, chacun couvert par un fond, avec une transition entre deux.
    fn sound(p: &Project, what: &str) {
        let s = &p.series[0];
        let spans: Vec<_> = s.screens.iter().map(|c| p.screen_span(c).unwrap()).collect();
        for w in spans.windows(2) {
            assert!((w[0].1 - w[1].0).abs() < 1e-6, "{what} : {spans:?}");
            let cut = p.layers().filter(|l| is_pass(l) && (l.end - w[0].1).abs() < 0.01).count();
            assert_eq!(cut, 1, "{what} à {}", w[0].1);
        }
        for (a, b) in &spans {
            for kind in [|l: &Layer| matches!(l.kind, Kind::Ground), |l: &Layer| matches!(l.kind, Kind::Camera(_))] {
                let here = p.layers().filter(|l| kind(l) && l.start < b - 0.01 && l.end > a + 0.01).count();
                assert!(here <= 1, "{what}");
            }
            assert_eq!(p.layers().filter(|l| matches!(l.kind, Kind::Ground) && (l.start - a).abs() < 0.01 && (l.end - b).abs() < 0.01).count(), 1, "{what}");
        }
        for w in s.screens.windows(2) {
            assert_ne!(w[0].look, w[1].look, "{what}");
        }
        for (k, c) in s.screens.iter().enumerate() {
            if let Some(id) = c.number {
                assert_eq!(text(p, id), (k + 1).to_string(), "{what}");
                let bars = p.layer(c.steps.unwrap()).unwrap().block().unwrap();
                let (low, high): (Vec<_>, Vec<_>) = bars.layers.iter().partition(|l| l.name == TRACK);
                assert_eq!((low.len(), high.len()), (s.screens.len(), k + 1), "{what}");
            }
        }
        // Deux calques d'une même piste ne se chevauchent pas, et chaque numéro ne sert qu'une fois.
        let all: Vec<&Layer> = p.layers().collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(a.track != b.track || a.end <= b.start + 1e-6 || b.end <= a.start + 1e-6, "{what} « {} » sur « {} »", a.name, b.name);
            }
        }
        let mut ids: Vec<u64> = p.every().iter().map(|l| l.id).collect();
        ids.sort();
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "{what}");
        assert!((p.duration() - all.iter().map(|l| l.end).fold(0.0, f64::max)).abs() < 0.01, "{what}");
    }

    #[test]
    fn nothing_moves_until_something_is_changed() {
        for name in NAMES {
            for (a, _) in Aspect::ALL {
                let mut p = laid(name, a);
                sound(&p, name);
                let was = p.clone();
                p.settle_series();
                assert!(p == was);
                let rows = p.series[0].rows();
                p.set_series(0, &rows);
                assert!(p == was, "{name} {a:?}");
            }
        }
    }

    #[test]
    fn rewriting_a_text_puts_it_back_where_it_was() {
        for name in NAMES {
            for (a, _) in Aspect::ALL {
                let mut p = laid(name, a);
                let was = p.flat().into_owned();
                for r in 0..p.series[0].screens.len() {
                    let mut rows = p.series[0].rows();
                    let own = rows[r].texts.clone();
                    rows[r].texts[0] = "Un tout autre titre".into();
                    p.set_series(0, &rows);
                    rows[r].texts = own;
                    p.set_series(0, &rows);
                }
                for (x, y) in p.flat().layers().zip(was.layers()) {
                    let (x0, y0) = (crate::scene::content_area(x, 1.0), crate::scene::content_area(y, 1.0));
                    let far = (x.pos.v.x - y.pos.v.x).hypot(x.pos.v.y - y.pos.v.y);
                    assert!(far < 3.0 && (x0.w() - y0.w()).abs() < 10.0, "{name} {a:?} « {} » : {far} {} {}", x.name, x0.w(), y0.w());
                }
            }
        }
    }

    #[test]
    fn screens_are_added_removed_and_sorted() {
        for name in NAMES {
            for (a, _) in Aspect::ALL {
                let mut p = laid(name, a);
                let (long, n, sounds) = (p.duration(), p.series[0].screens.len(), p.sounds.len());
                let photos = |p: &Project| -> Vec<u64> { p.series[0].screens.iter().filter_map(|s| s.photo).filter_map(|id| if let Kind::Image(i) = &p.layer(id).unwrap().kind { Some(i.asset) } else { None }).collect() };
                for more in 1..4 {
                    let mut rows = p.series[0].rows();
                    rows.push(row(None, &["Encore un", "point de plus"]));
                    p.set_series(0, &rows);
                    sound(&p, name);
                    assert_eq!(p.series[0].screens.len(), n + more);
                    let mut seen = photos(&p);
                    seen.sort();
                    assert!(seen.windows(2).all(|w| w[0] != w[1]), "chaque photo ne se voit qu'une fois");
                }
                assert!(p.duration() > long + 4.0 && p.sounds.len() > sounds + 3);
                if let Some(t) = p.series[0].total {
                    assert_eq!(text(&p, t), "6");
                }
                // Le dernier passe en tête, un nouveau se glisse au milieu, un autre s'en va.
                let mut rows = p.series[0].rows();
                let r = rows.pop().unwrap();
                rows.insert(0, r);
                p.set_series(0, &rows);
                assert_eq!(p.series[0].screens[0].slots[0].text, "Encore un");
                let varied = |p: &Project| {
                    for w in p.series[0].screens.windows(2).filter(|w| w[0].photo.is_none()) {
                        assert_ne!(p.ground(&w[0]).unwrap().1, p.ground(&w[1]).unwrap().1, "deux couleurs différentes");
                    }
                };
                varied(&p);
                let mut rows = p.series[0].rows();
                rows.remove(3);
                p.set_series(0, &rows);
                varied(&p);
                while p.series[0].screens.len() > 1 {
                    let mut rows = p.series[0].rows();
                    rows.remove(rows.len() / 2);
                    p.set_series(0, &rows);
                }
                sound(&p, name);
                let rows = [row(Some(0), &["Seul", "ici"]), row(None, &["Deux", "ici"])];
                p.set_series(0, &rows);
                assert_eq!(p.series[0].screens.len(), 2);
                p.set_series(0, &[]);
                assert_eq!(p.series[0].screens.len(), 2, "il en reste toujours un");
            }
        }
    }

    #[test]
    fn what_surrounds_the_series_follows() {
        let mut p = laid("Intro journal", Aspect::Wide);
        let title = p.layers().find(|l| l.name == "UAZ").unwrap().id;
        let (from, end) = (p.layer(title).unwrap().start, p.duration());
        let logo = p.new_id();
        let mut l = Layer::new(logo, "Logo", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 50.0, 50.0)), 0.0, end);
        l.track = Some(40);
        let mine = p.new_id();
        let mut m = Layer { id: mine, name: "À moi".into(), start: 2.0, end: 3.0, ..l.clone() };
        m.track = Some(41);
        p.scenes[0].layers.extend([l, m]);
        let mut rows = p.series[0].rows();
        rows.push(row(None, &["FOI", "ET SERVICE"]));
        p.set_series(0, &rows);
        let by = p.duration() - end;
        assert!((by - 1.75).abs() < 0.01);
        assert!((p.layer(title).unwrap().start - from - by).abs() < 0.01);
        assert_eq!((p.layer(logo).unwrap().start, p.layer(logo).unwrap().end), (0.0, p.duration()));
        // Ce que j'ai posé sur un écran part avec lui, et ne se recopie pas ailleurs.
        assert_eq!(p.layers().filter(|l| l.name == "À moi").count(), 1);
        let mut rows = p.series[0].rows();
        rows.swap(0, 1);
        p.set_series(0, &rows);
        assert!((p.layer(mine).unwrap().start - 0.25).abs() < 0.01);
        assert!(p.sounds.iter().all(|s| s.cue.is_none_or(|c| matches!(c.on, Some(Hook::Enter(id)) if p.find(id).is_some()))));
    }

    #[test]
    fn long_texts_stay_in_their_place_and_last_longer() {
        let long = "Comment préparer ses examens sans stress quand on travaille aussi le soir";
        for name in NAMES {
            for (a, _) in Aspect::ALL {
                for texts in [[long, long], ["Anticonstitutionnellement", "vite"], ["", "seul"], ["Court", ""], ["", ""]] {
                    let mut p = laid(name, a);
                    let mut rows = p.series[0].rows();
                    rows.push(row(None, &texts));
                    p.set_series(0, &rows);
                    let s = p.series[0].screens.last().unwrap();
                    let mut low = s.zone[1] - 1.0;
                    for slot in s.slots.iter() {
                        let l = p.layer(slot.id).unwrap();
                        let t = l.text().unwrap();
                        if t.text.is_empty() {
                            continue;
                        }
                        let area = crate::scene::content_area(l, 1.0);
                        assert!(l.pos.v.x + area.x0 > s.zone[0] - 12.0 && l.pos.v.x + area.x1 < s.zone[2] + 12.0, "{name} {a:?} {texts:?}");
                        let half = t.text.split('\n').count() as f32 * t.line_height * t.size / 2.0;
                        assert!(half < 1.0 || l.pos.v.y + half < s.zone[3] + 1.0, "{name} {a:?} {texts:?}");
                        assert!(s.beside && texts != [long, long] || l.pos.v.y - half > low - 1.0, "{name} {a:?} {texts:?}");
                        low = l.pos.v.y + half;
                    }
                    assert!(!s.crowded, "{name} {a:?} {texts:?}");
                    let (from, to) = p.screen_span(s).unwrap();
                    assert!(to - from >= Screen::need(&texts.map(String::from)) - 0.01);
                    sound(&p, name);
                }
            }
        }
    }

    #[test]
    fn a_text_changed_elsewhere_is_laid_out_too() {
        let mut p = laid("3 choses à savoir", Aspect::Tall);
        let id = p.series[0].screens[1].slots[0].id;
        if let Some(Kind::Text(t)) = p.scenes[0].layer_mut(id).map(|l| &mut l.kind) {
            t.text = "Bien dormir la veille de chaque examen".into();
        }
        p.settle_series();
        assert!(text(&p, id).contains('\n') && !p.series[0].screens[1].slots[0].text.contains('\n'));
        let was = p.clone();
        p.settle_series();
        assert!(p == was);
        // Déplacé à la main, un texte garde sa place.
        p.scenes[0].layer_mut(id).unwrap().pos.v.y = 900.0;
        let mut rows = p.series[0].rows();
        rows[1].texts[0] = "Bien dormir".into();
        p.set_series(0, &rows);
        assert_eq!(p.layer(id).unwrap().pos.v.y, 900.0);
    }

    #[test]
    fn a_pasted_line_is_shared_between_the_texts() {
        let p = laid("3 choses à savoir", Aspect::Wide);
        assert_eq!(p.series[0].read("2. Dormir : huit heures par nuit").unwrap(), ["Dormir", "huit heures par nuit"]);
        assert_eq!(p.series[0].read("- Bien manger le matin").unwrap(), ["Bien manger le matin", ""]);
        assert_eq!(p.series[0].read("  "), None);
        let p = laid("Intro journal", Aspect::Wide);
        assert_eq!(p.series[0].read("La vie étudiante").unwrap(), ["La vie", "étudiante"]);
        assert_eq!(p.series[0].read("Sport").unwrap(), ["Sport", ""]);
    }

    #[test]
    fn it_survives_a_file_a_format_and_missing_layers() {
        for name in NAMES {
            let mut p = laid(name, Aspect::Wide);
            assert!(Project::from_json(&p.to_json().unwrap()).unwrap().series == p.series);
            p.set_size(1080, 1920);
            let mut rows = p.series[0].rows();
            rows.push(row(None, &["Encore", "un"]));
            p.set_series(0, &rows);
            sound(&p, name);
            let s = p.series[0].screens.last().unwrap();
            assert!(s.zone[0] >= 0.0 && s.zone[2] <= 1080.0);
            let gone = s.ids.clone();
            p.scenes[0].layers.retain(|l| !gone.contains(&l.id));
            p.tidy_links();
            assert_eq!(p.series[0].screens.len(), rows.len() - 1);
            // Posé deux fois, chacun a sa suite.
            let mut p = laid(name, Aspect::Tall);
            let t = p.duration();
            p.lay((ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Tall), t, false);
            assert_eq!(p.series.len(), 2);
            let mut rows = p.series[0].rows();
            rows.push(row(None, &["Encore", "un"]));
            let second = p.screen_span(&p.series[1].screens[0]).unwrap().0;
            p.set_series(0, &rows);
            assert!(p.screen_span(&p.series[1].screens[0]).unwrap().0 > second + 1.0);
        }
        assert!(!laid("Programme", Aspect::Wide).to_json().unwrap().contains("series"));
    }
}
