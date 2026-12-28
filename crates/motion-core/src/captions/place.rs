//! Où passent les sous-titres dans la vidéo. Celui d'une voix est rangé au temps de cette voix : il suit la vidéo
//! ou le son quand on les déplace, les coupe ou change leur vitesse.

use crate::Within;
use super::{Caption, Source};
use crate::model::*;
use crate::ramp::{Course, Pace};
use std::ops::Range;

/// Un morceau de la voix, là où il passe dans la vidéo.
pub struct Passage {
    /// Rien : la vidéo entière, pour ce qui est écrit à la main.
    pub of: Option<Source>,
    pub start: f64,
    pub end: f64,
    /// Un sous-titre peut rester jusque-là : la voix peut finir avant l'image.
    pub tail: f64,
    /// Instant de la voix au début du morceau.
    from: f64,
    course: Course,
}

impl Passage {
    /// Instant de la vidéo où passe l'instant `u` de la voix.
    pub fn time(&self, u: f64) -> f64 {
        self.start + self.course.screen(u) - self.course.screen(self.from)
    }

    /// Instant de la voix qui passe à l'instant `t` de la vidéo.
    pub fn source(&self, t: f64) -> f64 {
        self.course.file(self.course.screen(self.from) + t - self.start)
    }

    /// Partie de la voix qu'on entend.
    pub fn span(&self) -> (f64, f64) {
        (self.source(self.start), self.source(self.end))
    }
}

/// Un sous-titre à l'écran : un seul en donne plusieurs quand la voix est coupée ou montrée deux fois.
#[derive(Clone, Debug)]
pub(super) struct Spot {
    /// Rang dans la piste, puis parmi les morceaux du même sous-titre.
    pub item: usize,
    pub piece: usize,
    pub start: f64,
    pub end: f64,
    /// Mots dits dans ce morceau.
    pub words: Range<usize>,
    /// Premier et dernier passages où il se trouve.
    pub first: usize,
    pub last: usize,
}

/// Écart où deux instants se touchent.
pub(super) const TOUCH: f64 = 0.02;

impl Project {
    /// Où passe la voix d'un clip de la partie `i`.
    pub(crate) fn passage(&self, i: usize, l: &Layer) -> Option<Passage> {
        let (at, s) = (self.scene_start(i), self.part(i));
        let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &l.kind else { return None };
        let v = self.videos.get(asset)?;
        let (a, mut b) = (l.start.max(0.0), l.end.min(s.duration));
        let from = t.source(a - l.start, v.duration);
        if t.looped {
            // Une boucle n'est sous-titrée qu'à son premier passage.
            b = b.min(a + t.between(from, v.duration));
        }
        let p = Passage { of: Some(Source::Video(*asset)), start: at + a, end: at + b, tail: at + b, from, course: t.pace().course() };
        (b > a).then_some(p)
    }

    /// Tous les passages des voix, dans l'ordre, et la vidéo entière.
    pub(super) fn passages(&self) -> Vec<Passage> {
        let total = self.duration();
        let even = |speed: f64| Pace::from(speed).course();
        let mut out = vec![Passage { of: None, start: 0.0, end: total, tail: total, from: 0.0, course: even(1.0) }];
        let mut quiet = Vec::new();
        for (i, s) in self.parts() {
            for l in s.spread().iter().filter(|l| l.visible) {
                let l = &*l.within();
                if let (Some(t), Some(p)) = (l.take(), self.passage(i, l)) {
                    if t.muted { quiet.push(p) } else { out.push(p) }
                }
            }
        }
        for s in &self.sounds {
            let Some(a) = self.audios.get(&s.audio) else { continue };
            let from = s.source(0.0, a.duration());
            let left = (a.duration() - from).max(0.0);
            let end = (s.start + s.len.min(left)).min(total);
            if end > s.start {
                let tail = if !s.looped && s.len > left - 0.05 { total } else { end };
                let p = Passage { of: Some(Source::Sound(s.audio)), start: s.start, end, tail, from, course: even(1.0) };
                if s.muted { quiet.push(p) } else { out.push(p) }
            }
        }
        // Une copie muette, un fond flou par exemple, ne double pas les sous-titres. Seule, elle les garde.
        quiet.retain(|q| !out.iter().any(|p| p.of == q.of));
        out.extend(quiet);
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        out
    }

    /// Les sous-titres à l'écran, dans l'ordre, sans jamais deux en même temps.
    pub(super) fn spots(&self, passages: &[Passage]) -> Vec<Spot> {
        let items = self.captions.as_ref().map_or(&[][..], |t| &t.items);
        let mut out: Vec<Spot> = Vec::new();
        for (item, c) in items.iter().enumerate() {
            let own = out.len();
            for (k, p) in passages.iter().enumerate().filter(|(_, p)| p.of == c.of) {
                let (a, b) = (p.time(c.from), p.time(c.to));
                let (start, end) = (a.max(p.start), b.min(p.tail));
                if end - start < 1e-3 {
                    continue;
                }
                let Some(words) = heard(c, p, (start, end), start > a + 1e-6, end < b - 1e-6) else { continue };
                // Une vidéo coupée sans rien enlever ne coupe pas ses sous-titres.
                if let Some(s) = out[own..].last_mut()
                    && (start - s.end).abs() < TOUCH
                    && (words.start == s.words.end || words.is_empty())
                    && (p.source(start) - passages[s.last].source(s.end)).abs() < 4.0 * TOUCH
                {
                    (s.end, s.last, s.words.end) = (end, k, words.end);
                    continue;
                }
                out.push(Spot { item, piece: 0, start, end, words, first: k, last: k });
            }
        }
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        for i in 1..out.len() {
            out[i - 1].end = out[i - 1].end.min(out[i].start);
        }
        out.retain(|s| s.end - s.start > TOUCH);
        let mut count = vec![0; items.len()];
        for s in &mut out {
            s.piece = count[s.item];
            count[s.item] += 1;
        }
        out
    }
}

/// Les mots dits dans un morceau. Rien si le morceau n'en contient aucun.
fn heard(c: &Caption, p: &Passage, (start, end): (f64, f64), cut_start: bool, cut_end: bool) -> Option<Range<usize>> {
    let n = c.said.len();
    if n == 0 || !(cut_start || cut_end) {
        return Some(0..n);
    }
    let (from, to) = (p.source(start), p.source(end));
    let middle = |w: &[f64; 2]| ((w[0] + w[1]) / 2.0).within(c.from, c.to);
    let a = if cut_start { c.said.partition_point(|w| middle(w) < from) } else { 0 };
    let b = if cut_end { c.said.partition_point(|w| middle(w) <= to) } else { n };
    (a < b).then_some(a..b)
}
