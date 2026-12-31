//! Retirer un passage d'une voix, et tout ce qui suit se rapproche. Le remettre, et tout s'écarte.
//!
//! Ce qui doit rester calé sur la voix est coupé avec elle : sa vidéo, ses copies, les clips qui lui sont liés. Le
//! reste n'est jamais coupé en deux : une musique, un titre ou un plan de coupe raccourcit, sans saut.

use crate::Within;
use crate::captions::{Passage, Source};
use crate::cue::Hook;
use crate::links;
use crate::model::*;

/// Un morceau plus court ne vaut pas la peine de rester.
const LEAST: f64 = 0.1;
/// Un titre dont il resterait moins que cela s'en va avec le passage.
const SCRAP: f64 = 0.3;
const EPS: f64 = 1e-6;

/// Ce qu'une coupe a emporté.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lost {
    /// Durée en moins.
    pub gone: f64,
    /// Début du premier passage retiré, là où tout s'est refermé.
    pub at: f64,
    /// Titres, images et bruitages qui n'étaient posés que sur ces passages.
    pub names: Vec<String>,
}

impl Project {
    /// Clips qui restent calés sur cette voix : on les coupe avec elle.
    fn synced(&self, of: Source) -> Vec<u64> {
        let shows = |l: &Layer| matches!((&l.kind, of), (Kind::Image(i), Source::Video(v)) if i.video.is_some() && i.asset == v);
        let ls = || self.scenes[0].layers.iter();
        let mut out: Vec<u64> = ls().filter(|l| shows(l)).map(|l| l.id).collect();
        out.extend(self.sounds.iter().filter(|s| of == Source::Sound(s.audio)).map(|s| s.id));
        let own = out.clone();
        let tied = |id: u64| self.linked(id).iter().any(|o| own.contains(o));
        for l in ls().filter(|l| l.take().is_some() && !own.contains(&l.id)) {
            // Une voix enregistrée à part : la caméra, qui a aussi son micro, montre les lèvres.
            let lips = || matches!((of, &l.kind), (Source::Sound(_), Kind::Image(i)) if self.videos.get(&i.asset).is_some_and(|v| v.has_sound()));
            if tied(l.id) || lips() {
                out.push(l.id);
            }
        }
        // Une musique ne se coupe pas ; une autre voix, ou le son d'un lieu, si.
        let plain = |s: &crate::Sound| s.cue.is_none() && self.beat_of(s).is_none() && s.under.is_none();
        out.extend(self.sounds.iter().filter(|s| !own.contains(&s.id) && (tied(s.id) && s.cue.is_none() || plain(s))).map(|s| s.id));
        out
    }

    /// Là où passent, dans la vidéo, ces parties d'une voix données au temps de son fichier.
    pub fn where_said(&self, of: Source, parts: &[[f64; 2]]) -> Vec<[f64; 2]> {
        holes(&self.voice_passages(of), parts)
    }

    /// Vrai si un titre, une image ou un bruitage n'est posé que sur cette partie de la voix : la retirer l'emporterait.
    pub fn holds(&self, of: Source, part: [f64; 2]) -> bool {
        let sync = self.synced(of);
        self.where_said(of, &[part]).into_iter().any(|[a, b]| {
            let left = |x: f64, y: f64| x < b && y > a && (y - x) - (y.min(b) - x.max(a)) < SCRAP;
            let seen = |l: &&Layer| l.visible && !l.is_tool() && l.kind != Kind::Ground && !sync.contains(&l.id);
            self.scenes[0].layers.iter().filter(seen).any(|l| left(l.start, l.end))
                || self.sounds.iter().any(|s| s.cue.is_some_and(|c| c.on.is_none()) && s.struck().is_some_and(|t| t > a + 0.05 && t < b - 0.05))
        })
    }

    /// Retire de la vidéo ces parties d'une voix, données au temps de son fichier, et rapproche tout ce qui suit.
    pub fn cut_voice(&mut self, of: Source, parts: &[[f64; 2]]) -> Result<Lost, &'static str> {
        self.unroll();
        let passages = self.voice_passages(of);
        let all = holes(&passages, parts);
        let Some(at) = all.first().map(|h| h[0]) else { return Err("Ce passage n'est déjà plus dans la vidéo") };
        let long: f64 = passages.iter().map(|p| p.end - p.start).sum();
        let gone: f64 = all.iter().map(|h| h[1] - h[0]).sum();
        if long - gone < LEAST {
            return Err("Il ne resterait plus rien de cette voix. Garde au moins un mot, ou supprime le clip.");
        }
        let sync = self.synced(of);
        if self.scenes[0].layers.iter().any(|l| l.locked && sync.contains(&l.id) && all.iter().any(|h| l.start < h[1] && l.end > h[0])) {
            return Err("Cette vidéo est verrouillée. Déverrouille sa piste, puis recommence.");
        }
        let mut names = Vec::new();
        for h in all.iter().rev() {
            self.close(h[0], h[1], &sync, &mut names);
        }
        names.reverse();
        self.after_ripple();
        Ok(Lost { gone, at, names })
    }

    fn after_ripple(&mut self) {
        self.fit_blocks();
        self.fit_length();
        self.place_cues();
        self.tidy_links();
        self.join_cameras();
    }

    /// Retire tout ce qui passe entre deux instants, et rapproche la suite.
    fn close(&mut self, a: f64, b: f64, sync: &[u64], names: &mut Vec<String>) {
        let d = b - a;
        let map = |t: f64| if t <= a { t } else if t < b { a } else { t - d };
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        let mut dead: Vec<u64> = Vec::new();
        for id in sync {
            let new = self.next_id;
            if let Some(i) = self.scenes[0].index_of(*id) {
                let l = &mut self.scenes[0].layers[i];
                if l.end <= a + EPS || l.start >= b - EPS {
                    continue;
                }
                let (head, tail) = (a - l.start, l.end - b);
                if head < LEAST && tail < LEAST {
                    dead.push(*id);
                } else if head < LEAST {
                    l.trim_start(b);
                } else {
                    let rest = (tail >= LEAST).then(|| l.split(b, new)).flatten();
                    l.end = a;
                    if let Some(r) = rest {
                        self.next_id += 1;
                        pairs.push((*id, new));
                        self.scenes[0].layers.insert(i + 1, r);
                        for c in self.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
                            if c.on == Some(Hook::Exit(*id)) {
                                c.on = Some(Hook::Exit(new));
                            }
                        }
                    }
                }
            } else if let Some(i) = self.sounds.iter().position(|s| s.id == *id) {
                let total = self.audios.get(&self.sounds[i].audio).map_or(0.0, |a| a.duration());
                let s = &mut self.sounds[i];
                if s.end() <= a + EPS || s.start >= b - EPS {
                    continue;
                }
                let (head, tail) = (a - s.start, s.end() - b);
                if head < LEAST && tail < LEAST {
                    dead.push(*id);
                } else if head < LEAST {
                    s.trim_start(b, total);
                } else {
                    // Un poil de marge : une fin à un dixième près se coupe quand même.
                    let rest = (tail >= LEAST + EPS).then(|| s.split(b, new, total)).flatten();
                    s.len = a - s.start;
                    if let Some(r) = rest {
                        self.next_id += 1;
                        pairs.push((*id, new));
                        self.sounds.insert(i + 1, r);
                    }
                }
            }
        }
        self.link_halves(&pairs, a, b);
        let synced = |id: u64| sync.contains(&id) || pairs.iter().any(|p| p.1 == id);

        for l in &mut self.scenes[0].layers {
            if l.start >= b - EPS || matches!(l.kind, Kind::Pass(_)) {
                // Une transition reste sur sa coupe.
                let c = if matches!(l.kind, Kind::Pass(_)) { l.seam() } else { l.start };
                let by = map(c) - c;
                (l.start, l.end) = (l.start + by, l.end + by);
            } else if l.end <= a + EPS || synced(l.id) {
            } else {
                let left = l.len() - (l.end.min(b) - l.start.max(a));
                if left < SCRAP {
                    dead.push(l.id);
                    // Un réglage ou une caméra n'est pas quelque chose qu'on a posé là pour être vu.
                    if !l.is_tool() && l.kind != Kind::Ground {
                        names.push(l.name.lines().next().unwrap_or("").trim().into());
                    }
                } else if l.start < a {
                    let from = l.start;
                    l.time_keys(&|t| map(from + t) - from);
                    l.end = map(l.end);
                } else {
                    l.trim_start(b);
                    (l.start, l.end) = (l.start - d, l.end - d);
                }
            }
        }
        let totals: Vec<f64> = self.sounds.iter().map(|s| self.audios.get(&s.audio).map_or(0.0, |a| a.duration())).collect();
        for (s, total) in self.sounds.iter_mut().zip(totals) {
            if s.cue.is_some_and(|c| c.on.is_some()) {
                // Il suit ce à quoi il est attaché.
            } else if let Some(hit) = s.struck() {
                if hit > a + 0.05 && hit < b - 0.05 {
                    dead.push(s.id);
                    names.push(s.name.clone());
                } else {
                    s.start = (s.start + map(hit) - hit).max(0.0);
                }
            } else if s.start >= b - EPS {
                s.start -= d;
            } else if s.end() <= a + EPS || synced(s.id) {
            } else if s.start >= a && s.end() - b < SCRAP {
                dead.push(s.id);
                names.push(s.name.clone());
            } else if s.start < a {
                let from = s.start;
                s.volume.time_keys(&|t| map(from + t) - from);
                s.len = (map(s.end()) - from).max(crate::audio::MIN_SOUND);
            } else {
                s.trim_start(b, total);
                s.start -= d;
            }
        }
        if let Some(t) = &mut self.captions {
            t.items.retain_mut(|c| {
                if c.of.is_some() {
                    return true;
                }
                let left = (c.to - c.from) - (c.to.min(b) - c.from.max(a)).max(0.0);
                for v in c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]) {
                    *v = map(*v);
                }
                left >= SCRAP
            });
        }
        if !dead.is_empty() {
            self.unhook_from(0, &dead, a);
            self.scenes[0].layers.retain(|l| !dead.contains(&l.id));
            for l in &mut self.scenes[0].layers {
                if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind {
                    c.focus.retain(|f| !dead.contains(&f.on));
                }
            }
            self.sounds.retain(|s| !dead.contains(&s.id));
        }
    }

    /// Des clips liés coupés ensemble donnent deux groupes : ce qui est avant, et ce qui est après.
    fn link_halves(&mut self, pairs: &[(u64, u64)], a: f64, b: f64) {
        if pairs.is_empty() {
            return;
        }
        let span = |p: &Project, id: u64| {
            let l = p.scenes[0].layer(id).map(|l| (l.start, l.end));
            l.or_else(|| p.sounds.iter().find(|s| s.id == id).map(|s| (s.start, s.end())))
        };
        let mut more: Vec<Vec<u64>> = Vec::new();
        for g in self.links.clone() {
            let halves: Vec<u64> = g.iter().filter_map(|id| pairs.iter().find(|p| p.0 == *id)).map(|p| p.1).collect();
            if halves.is_empty() {
                continue;
            }
            if g.iter().filter_map(|id| span(self, *id)).any(|(x, y)| x < a - EPS && y > b + EPS) {
                more.push(halves.into_iter().chain(g.first().copied()).collect());
                continue;
            }
            let late: Vec<u64> = g.iter().filter(|id| span(self, **id).is_some_and(|s| s.0 > b - EPS)).copied().collect();
            self.unlink(&late);
            more.push(halves.into_iter().chain(late).collect());
        }
        more.iter().for_each(|g| self.link(g));
    }

    /// Remet une partie retirée d'une voix, donnée au temps de son fichier, et écarte tout ce qui suit. Rend
    /// l'instant de la vidéo où elle passe.
    pub fn bring_back(&mut self, of: Source, part: [f64; 2]) -> Result<f64, &'static str> {
        const NONE: &str = "Cette voix n'est plus dans la vidéo";
        self.unroll();
        let mid = (part[0] + part[1]) / 2.0;
        let all = self.voice_passages(of);
        // Le morceau qui la précède dans le fichier, et celui qui la suit.
        let near = 0.05;
        let prev = all.iter().filter(|p| p.span().1 <= mid).max_by(|a, b| a.span().1.total_cmp(&b.span().1));
        let next = all.iter().filter(|p| p.span().0 >= mid).min_by(|a, b| a.span().0.total_cmp(&b.span().0));
        let from = prev.map_or(part[0], |p| p.span().1.max(part[0]));
        let to = next.map_or(part[1], |n| n.span().0.min(part[1]));
        let from = if prev.is_some_and(|p| from - p.span().1 < near) { prev.unwrap().span().1 } else { from };
        let to = if next.is_some_and(|n| n.span().0 - to < near) { next.unwrap().span().0 } else { to };
        if to - from < 0.01 {
            return Err("Ce passage est déjà dans la vidéo");
        }
        let after = next.is_some_and(|n| n.span().0 - to < near) && prev.is_none_or(|p| from - p.span().1 >= near);
        // Où s'ouvre la vidéo, de combien, et l'écart entre ce morceau et son voisin.
        let (at, d, skip) = match (prev, next) {
            (Some(p), _) if !after => (p.end, p.time(to) - p.time(from), p.time(from) - p.end),
            (_, Some(n)) => (n.start, n.time(to) - n.time(from), n.start - n.time(to)),
            _ => return Err(NONE),
        };
        let back = after || prev.is_none();
        let (d, skip) = (d, if skip.abs() < 0.02 { 0.0 } else { skip });
        let sync = self.synced(of);
        let touch = |x: f64, y: f64| if back { (x - at).abs() < 0.02 } else { (y - at).abs() < 0.02 };
        let spans: Vec<(u64, f64, f64)> = self.scenes[0].layers.iter().map(|l| (l.id, l.start, l.end)).chain(self.sounds.iter().map(|s| (s.id, s.start, s.end()))).collect();
        let grow: Vec<u64> = spans.into_iter().filter(|s| sync.contains(&s.0) && touch(s.1, s.2)).map(|s| s.0).collect();
        self.open(at, d, &grow, back);

        let mut pairs = Vec::new();
        for id in &grow {
            let new = self.next_id;
            let total = |p: &Project, a: u64| p.audios.get(&a).map_or(0.0, |a| a.duration());
            if let Some(i) = self.scenes[0].index_of(*id) {
                let l = &mut self.scenes[0].layers[i];
                if skip == 0.0 {
                    if back { l.trim_start(at) } else { l.end = at + d }
                    continue;
                }
                let mut c = l.clone();
                c.id = new;
                if back {
                    // Il finit `skip` avant le début du suivant, dans le fichier.
                    c.trim_start(c.start - skip - d);
                    c.end = c.start + d;
                    c.exit = None;
                } else {
                    c.end += skip + d;
                    c.trim_start(at + skip);
                    c.enter = None;
                }
                (c.start, c.end) = (at, at + d);
                pairs.push((*id, new));
                self.scenes[0].layers.insert(i + 1, c);
                self.next_id += 1;
            } else if let Some(i) = self.sounds.iter().position(|s| s.id == *id) {
                let total = total(self, self.sounds[i].audio);
                let s = &mut self.sounds[i];
                if skip == 0.0 {
                    if back { s.trim_start(at, total) } else { s.len = (at + d - s.start).min(s.max_len(total)) }
                    continue;
                }
                let mut c = s.clone();
                (c.id, c.fade_in, c.fade_out) = (new, 0.0, 0.0);
                if back {
                    c.trim_start(c.start - skip - d, total);
                } else {
                    c.len += skip + d;
                    c.trim_start(at + skip, total);
                }
                (c.start, c.len) = (at, d.min(c.max_len(total)));
                pairs.push((*id, new));
                self.sounds.insert(i + 1, c);
                self.next_id += 1;
            }
        }
        self.copy_links(&pairs);
        if skip == 0.0 {
            self.rejoin(&sync, if back { at } else { at + d });
        }
        self.after_ripple();
        Ok(at)
    }

    /// Écarte tout ce qui suit l'instant `at` de `d` secondes. Ce qui passe par là dure d'autant plus.
    /// `back` : ce qui va s'allonger commence là, au lieu d'y finir.
    fn open(&mut self, at: f64, d: f64, grow: &[u64], back: bool) {
        let end = self.duration();
        let map = |t: f64| if t < at - EPS { t } else { t + d };
        for l in &mut self.scenes[0].layers {
            if grow.contains(&l.id) {
                if back {
                    (l.start, l.end) = (l.start + d, l.end + d);
                }
            } else if matches!(l.kind, Kind::Pass(_)) {
                let c = l.seam();
                // Sur la coupe même, elle reste avec ce qui suit.
                let by = map(c) - c;
                (l.start, l.end) = (l.start + by, l.end + by);
            } else if l.start >= at - 0.02 {
                (l.start, l.end) = (l.start + d, l.end + d);
            } else if l.end > at + 0.02 || (l.end - end).abs() < 0.02 && (end - at).abs() < 0.02 && (l.is_tool() || l.kind == Kind::Ground) {
                let from = l.start;
                l.time_keys(&|t| map(from + t) - from);
                l.end += d;
            }
        }
        let totals: Vec<f64> = self.sounds.iter().map(|s| self.audios.get(&s.audio).map_or(0.0, |a| a.duration())).collect();
        for (s, total) in self.sounds.iter_mut().zip(totals) {
            if grow.contains(&s.id) {
                s.start += if back { d } else { 0.0 };
            } else if s.cue.is_some_and(|c| c.on.is_some()) {
            } else if let Some(hit) = s.struck() {
                s.start += map(hit) - hit;
            } else if s.start >= at - 0.02 {
                s.start += d;
            } else if s.end() > at + 0.02 || (s.end() - end).abs() < 0.02 && (end - at).abs() < 0.02 {
                let from = s.start;
                s.volume.time_keys(&|t| map(from + t) - from);
                s.len = (s.len + d).min(s.max_len(total));
            }
        }
        for c in self.captions.iter_mut().flat_map(|t| &mut t.items).filter(|c| c.of.is_none()) {
            for v in c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]) {
                *v = map(*v);
            }
        }
    }

    /// Deux morceaux qui se suivent de nouveau dans leur fichier n'en font plus qu'un.
    fn rejoin(&mut self, sync: &[u64], at: f64) {
        let mut gone: Vec<(u64, u64)> = Vec::new();
        for id in sync {
            let ls = &self.scenes[0].layers;
            let Some(a) = ls.iter().find(|l| l.id == *id && (l.end - at).abs() < 0.02) else { continue };
            let Some(b) = ls.iter().find(|b| b.id != *id && (b.start - at).abs() < 0.02 && sync.contains(&b.id) && one(a, b)) else { continue };
            gone.push((a.id, b.id));
        }
        for (a, b) in &gone {
            let i = self.scenes[0].index_of(*b).unwrap();
            let b = self.scenes[0].layers.remove(i);
            let a = self.scenes[0].layer_mut(*a).unwrap();
            (a.end, a.exit) = (b.end, b.exit);
        }
        for id in sync {
            let Some(a) = self.sounds.iter().find(|s| s.id == *id && (s.end() - at).abs() < 0.02) else { continue };
            let like = |b: &&crate::Sound| {
                b.id != *id && b.audio == a.audio && (b.start - at).abs() < 0.02 && (b.offset - a.offset - a.len).abs() < 0.02
                    && !a.volume.animated() && !b.volume.animated() && a.volume.v == b.volume.v && (a.muted, a.looped, a.fade_out, b.fade_in) == (b.muted, b.looped, 0.0, 0.0)
            };
            let Some(b) = self.sounds.iter().find(like).cloned() else { continue };
            self.sounds.retain(|s| s.id != b.id);
            let a = self.sounds.iter_mut().find(|s| s.id == *id).unwrap();
            (a.len, a.fade_out) = (b.end() - a.start, b.fade_out);
            gone.push((*id, b.id));
        }
        // Ce qui était lié à la seconde moitié l'est à la première.
        for (a, b) in &gone {
            self.links.iter_mut().flatten().filter(|id| **id == *b).for_each(|id| *id = *a);
            for c in self.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
                c.on = c.on.map(|h| match h {
                    Hook::Exit(x) if x == *b => Hook::Exit(*a),
                    h => h,
                });
            }
            for l in &mut self.scenes[0].layers {
                l.follow.iter_mut().filter(|f| f.on == *b).for_each(|f| f.on = *a);
            }
        }
        if !gone.is_empty() {
            links::merge_shared(&mut self.links);
        }
    }
}

/// Ces parties du fichier, au temps de la vidéo, dans l'ordre et sans chevauchement. Un reste trop court entre un trou
/// et le bord du clip part avec lui.
fn holes(passages: &[Passage], parts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for p in passages {
        let (a, b) = p.span();
        for x in parts {
            let (x, y) = (x[0].max(a), x[1].min(b));
            if y - x > 0.01 {
                out.push([p.time(x).within(p.start, p.end), p.time(y).within(p.start, p.end)]);
            }
        }
    }
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut all: Vec<[f64; 2]> = Vec::new();
    for h in out {
        match all.last_mut() {
            Some(l) if h[0] - l[1] < 0.02 => l[1] = l[1].max(h[1]),
            _ => all.push(h),
        }
    }
    for h in &mut all {
        for p in passages {
            if h[0] > p.start && h[0] - p.start < LEAST {
                h[0] = p.start;
            }
            if h[1] < p.end && p.end - h[1] < LEAST {
                h[1] = p.end;
            }
        }
    }
    all
}

/// Vrai si `b` montre exactement la suite de `a`, avec les mêmes réglages.
fn one(a: &Layer, b: &Layer) -> bool {
    let (Some(x), Some(y)) = (a.take(), b.take()) else { return false };
    if a.exit.is_some() || b.enter.is_some() || x.looped {
        return false;
    }
    let mut n = a.clone();
    n.trim_start(b.start);
    let Some(z) = n.take() else { return false };
    if (z.from - y.from).abs() > 0.02 {
        return false;
    }
    (n.id, n.start, n.end, n.enter, n.exit) = (b.id, b.start, b.end, None, b.exit.clone());
    if let Some(t) = n.take_mut() {
        t.from = y.from;
    }
    n == *b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, Sound};
    use crate::captions::list_for_tests as lines;
    use crate::listen::Heard;
    use crate::{Anim, Aspect, Key, Video};
    use std::sync::Arc;

    fn put(p: &mut Project, name: &str, kind: Kind, a: f64, b: f64) -> u64 {
        let id = p.new_id();
        p.scenes[0].layers.push(Layer::new(id, name, kind, a, b));
        id
    }

    fn film(p: &mut Project, v: u64, a: f64, b: f64) -> u64 {
        put(p, "Vidéo", Kind::Image(ImageProps { video: Some(Take::default()), ..ImageProps::new(v, vec2(1920.0, 1080.0)) }), a, b)
    }

    fn shape() -> Kind {
        Kind::Shape(ShapeProps::new(ShapeKind::Rect, 10.0, 10.0))
    }

    fn long(s: f64) -> Arc<Audio> {
        Arc::new(Audio::decode("son", crate::audio::wav(&vec![[0, 0]; (s * 8000.0) as usize], 8_000)).unwrap())
    }

    /// Vingt secondes de vidéo parlée : un mot par seconde.
    fn project() -> (Project, Source, u64) {
        let mut p = Project::blank(Aspect::Wide).unrolled();
        p.scenes[0].layers.clear();
        let v = p.keep_video(Arc::new(Video::lost("/voix.mp4".into(), 1920, 1080, 20.0)));
        let l = film(&mut p, v, 0.0, 20.0);
        p.fit_length();
        let words: Vec<Heard> = (0..20).map(|i| Heard { text: format!("mot{i}"), from: i as f64 + 0.1, to: i as f64 + 0.8 }).collect();
        p.caption_words(Source::Video(v), &words);
        (p, Source::Video(v), l)
    }

    /// Ce qu'on voit du fichier, dans l'ordre de la vidéo.
    fn shots(p: &Project, of: Source) -> Vec<(f64, f64, f64)> {
        let r = |v: f64| (v * 100.0).round() / 100.0;
        p.voice_passages(of).iter().map(|x| (r(x.start), r(x.end), r(x.span().0))).collect()
    }

    fn at(p: &Project, id: u64) -> (f64, f64) {
        let l = p.layer(id).unwrap();
        ((l.start * 100.0).round() / 100.0, (l.end * 100.0).round() / 100.0)
    }

    #[test]
    fn a_passage_goes_and_the_rest_closes_up_with_its_captions() {
        let (mut p, of, _) = project();
        let whole = p.clone();
        let lost = p.cut_voice(of, &[[3.0, 6.0], [10.0, 11.0]]).unwrap();
        assert_eq!((lost.gone, lost.at, lost.names.len()), (4.0, 3.0, 0));
        assert_eq!(shots(&p, of), [(0.0, 3.0, 0.0), (3.0, 7.0, 6.0), (7.0, 16.0, 11.0)]);
        assert!((p.duration() - 16.0).abs() < 1e-9);
        let text = lines(&p).join(" ");
        assert!(!text.contains("mot4") && !text.contains("mot10") && text.contains("mot2") && text.contains("mot6 "), "{text}");
        // Remis dans l'autre ordre, tout redevient un seul clip.
        assert_eq!(p.bring_back(of, [10.0, 11.0]), Ok(7.0));
        assert_eq!(shots(&p, of), [(0.0, 3.0, 0.0), (3.0, 17.0, 6.0)]);
        assert_eq!(p.bring_back(of, [3.0, 6.0]), Ok(3.0));
        assert_eq!(shots(&p, of), [(0.0, 20.0, 0.0)]);
        assert!(p.scenes == whole.scenes);
        assert!(p.bring_back(of, [3.0, 6.0]).is_err());
    }

    #[test]
    fn the_ends_and_a_part_of_a_hole_come_back_too() {
        let (mut p, of, _) = project();
        p.cut_voice(of, &[[0.0, 2.0], [5.0, 9.0], [18.0, 20.0]]).unwrap();
        assert_eq!(shots(&p, of), [(0.0, 3.0, 2.0), (3.0, 12.0, 9.0)]);
        // Au milieu du trou : un morceau de plus, sans le reste.
        assert_eq!(p.bring_back(of, [6.0, 7.0]), Ok(3.0));
        assert_eq!(shots(&p, of), [(0.0, 3.0, 2.0), (3.0, 4.0, 6.0), (4.0, 13.0, 9.0)]);
        // Juste avant celui qui suit, puis le début et la fin.
        assert_eq!(p.bring_back(of, [8.0, 9.0]), Ok(4.0));
        assert_eq!(shots(&p, of), [(0.0, 3.0, 2.0), (3.0, 4.0, 6.0), (4.0, 14.0, 8.0)]);
        assert_eq!(p.bring_back(of, [0.0, 1.0]), Ok(0.0));
        assert_eq!(shots(&p, of)[..2], [(0.0, 1.0, 0.0), (1.0, 4.0, 2.0)]);
        assert_eq!(p.bring_back(of, [18.0, 20.0]), Ok(15.0));
        assert!((p.duration() - 17.0).abs() < 1e-9);
        assert_eq!(p.bring_back(of, [1.0, 2.0]), Ok(1.0));
        assert_eq!(shots(&p, of)[0], (0.0, 5.0, 0.0));
    }

    #[test]
    fn a_slowed_voice_is_cut_and_mended_at_its_own_speed() {
        let (mut p, of, l) = project();
        p.scenes[0].layer_mut(l).unwrap().take_mut().unwrap().speed = 0.5;
        p.scenes[0].layer_mut(l).unwrap().end = 40.0;
        p.fit_length();
        assert_eq!(p.cut_voice(of, &[[3.0, 6.0]]).unwrap().gone, 6.0);
        assert_eq!(shots(&p, of), [(0.0, 6.0, 0.0), (6.0, 34.0, 6.0)]);
        p.bring_back(of, [4.0, 5.0]).unwrap();
        assert_eq!(shots(&p, of), [(0.0, 6.0, 0.0), (6.0, 8.0, 4.0), (8.0, 36.0, 6.0)]);
        p.bring_back(of, [3.0, 4.0]).unwrap();
        p.bring_back(of, [5.0, 6.0]).unwrap();
        assert_eq!(shots(&p, of), [(0.0, 40.0, 0.0)]);
    }

    #[test]
    fn what_lies_around_is_shortened_never_split() {
        let (mut p, of, _) = project();
        let over = put(&mut p, "Bandeau", shape(), 1.0, 9.0);
        let inside = put(&mut p, "Titre oublié", shape(), 4.2, 5.8);
        let late = put(&mut p, "Fin", shape(), 15.0, 18.0);
        let starts = put(&mut p, "Commence", shape(), 5.0, 12.0);
        let pass = put(&mut p, "Fondu", Kind::Pass(Transition::of(TransitionKind::Fade)), 14.5, 15.5);
        let o = p.scenes[0].layer_mut(over).unwrap();
        o.opacity = Anim { v: 1.0, keys: [(0.0, 0.0), (6.0, 1.0), (8.0, 0.0)].map(|(t, v)| Key { t, v, ease: crate::Ease::Linear }).to_vec() };
        let a = p.keep_audio(long(60.0));
        let m = p.new_id();
        let mut music = Sound::new(m, a, &p.audios[&a].clone(), 0.0);
        (music.under, music.volume) = (Some(0.3), Anim { v: 1.0, keys: vec![Key { t: 10.0, v: 0.2, ease: crate::Ease::Linear }] });
        p.sounds.push(music);
        let lost = p.cut_voice(of, &[[4.0, 6.0]]).unwrap();
        assert_eq!(lost.names, ["Titre oublié"]);
        assert!(p.layer(inside).is_none());
        assert_eq!((at(&p, over), at(&p, late), at(&p, starts), at(&p, pass)), ((1.0, 7.0), (13.0, 16.0), (4.0, 10.0), (12.5, 13.5)));
        // Une image clé posée après le passage reste sur le même mot.
        assert_eq!(p.layer(over).unwrap().opacity.keys.iter().map(|k| k.t).collect::<Vec<_>>(), [0.0, 4.0, 6.0]);
        assert_eq!((p.sounds.len(), p.sounds[0].len, p.sounds[0].volume.keys[0].t), (1, 58.0, 8.0));
        p.bring_back(of, [4.0, 6.0]).unwrap();
        assert_eq!((at(&p, over), at(&p, late), at(&p, pass)), ((1.0, 9.0), (15.0, 18.0), (14.5, 15.5)));
        assert_eq!((p.sounds[0].len, p.sounds[0].volume.keys[0].t), (60.0, 10.0));
    }

    #[test]
    fn copies_and_linked_clips_are_cut_with_the_voice() {
        let (mut p, of, l) = project();
        let v = of.file();
        // Un fond flou de la même vidéo, muet, et un son enregistré à part, lié.
        let back = film(&mut p, v, 0.0, 20.0);
        p.scenes[0].layer_mut(back).unwrap().take_mut().unwrap().muted = true;
        let a = p.keep_audio(long(20.0));
        let s = p.new_id();
        let sound = Sound { under: Some(0.5), ..Sound::new(s, a, &p.audios[&a].clone(), 0.0) };
        p.sounds.push(sound);
        p.link(&[l, s]);
        p.cut_voice(of, &[[3.0, 6.0], [10.0, 12.0]]).unwrap();
        let mut films: Vec<_> = p.scenes[0].layers.iter().map(|l| (l.start, l.end, l.take().unwrap().from)).collect();
        films.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(films.len(), 6);
        assert!(films.chunks(2).all(|w| w[0] == w[1]), "{films:?}");
        let sounds: Vec<_> = p.sounds.iter().map(|s| (s.start, s.len, s.offset)).collect();
        assert_eq!(sounds, [(0.0, 3.0, 0.0), (3.0, 4.0, 6.0), (7.0, 8.0, 12.0)]);
        // Chaque morceau garde son propre son.
        assert_eq!((p.links.len(), p.links.iter().all(|g| g.len() == 2)), (3, true), "{:?}", p.links);
        p.bring_back(of, [3.0, 6.0]).unwrap();
        p.bring_back(of, [10.0, 12.0]).unwrap();
        assert_eq!((p.scenes[0].layers.len(), p.sounds.len(), p.links.len()), (2, 1, 1));
        assert_eq!((p.sounds[0].start, p.sounds[0].len), (0.0, 20.0));
    }

    #[test]
    fn a_voice_recorded_apart_cuts_like_a_video() {
        let mut p = Project::blank(Aspect::Wide).unrolled();
        p.scenes[0].layers.clear();
        put(&mut p, "Photo", shape(), 0.0, 12.0);
        let a = p.keep_audio(long(12.0));
        let s = p.new_id();
        let sound = Sound::new(s, a, &p.audios[&a].clone(), 0.0);
        p.sounds.push(Sound { voice: true, ..sound });
        p.fit_length();
        let of = Source::Sound(a);
        p.cut_voice(of, &[[2.0, 4.0]]).unwrap();
        assert_eq!((p.sounds.len(), p.scenes[0].layers.len(), p.duration()), (2, 1, 10.0));
        p.bring_back(of, [2.0, 4.0]).unwrap();
        assert_eq!((p.sounds.len(), p.sounds[0].len, p.duration()), (1, 12.0, 12.0));
    }

    #[test]
    fn nothing_is_cut_when_all_would_go_or_the_clip_is_locked() {
        let (mut p, of, l) = project();
        let old = p.clone();
        assert!(p.cut_voice(of, &[[0.0, 20.0]]).is_err());
        assert!(p.cut_voice(of, &[[30.0, 40.0]]).is_err());
        assert!(p.scenes == old.scenes);
        p.scenes[0].layer_mut(l).unwrap().locked = true;
        assert!(p.cut_voice(of, &[[1.0, 2.0]]).is_err());
        // Un reste d'un vingtième de seconde part avec le passage.
        p.scenes[0].layer_mut(l).unwrap().locked = false;
        p.cut_voice(of, &[[0.05, 2.0]]).unwrap();
        assert_eq!(shots(&p, of), [(0.0, 18.0, 2.0)]);
    }

    #[test]
    fn hundreds_of_cuts_and_repairs_leave_no_drift() {
        let (mut p, of, _) = project();
        let parts: Vec<[f64; 2]> = (0..19).map(|i| [i as f64 + 0.5, i as f64 + 0.9]).collect();
        p.cut_voice(of, &parts).unwrap();
        assert_eq!(shots(&p, of).len(), 20);
        assert!((p.duration() - 12.4).abs() < 1e-6);
        for i in [3, 11, 0, 18, 7, 1, 2, 5, 4, 6, 10, 9, 8, 12, 17, 13, 16, 15, 14] {
            p.bring_back(of, parts[i]).unwrap();
        }
        assert_eq!(shots(&p, of), [(0.0, 20.0, 0.0)]);
    }
}
