//! Des sous-titres qui ne cachent pas les visages : ils descendent sous le menton, et rapetissent si la place manque.

use super::{Look, Shown, draw};
use crate::model::*;
use crate::scene::{content_area, framed};
use crate::video::{self, Video};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// On regarde les visages à cet intervalle, et un peu avant et après : le texte ne saute pas d'une phrase à l'autre.
const STEP: f64 = 0.5;
const AROUND: f64 = 3.0;
/// Hauteurs où le texte peut se poser, pour qu'il ne suive pas chaque hochement de tête.
const SHELVES: f32 = 32.0;
/// Le texte garde au moins cette part de sa taille.
const LEAST: f32 = 0.6;

/// Un visage à l'écran, en points du projet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face {
    pub x: f32,
    pub top: f32,
    pub chin: f32,
    pub w: f32,
}

/// Les instants à regarder pour un sous-titre.
fn looks(s: &Shown, long: f64) -> Vec<f64> {
    let (a, b) = (((s.start - AROUND) / STEP).ceil() as i64, ((s.end + AROUND) / STEP).floor() as i64);
    let mut all: Vec<f64> = (a..=b).map(|k| k as f64 * STEP).filter(|t| *t >= 0.0 && *t < long).collect();
    all.push((s.start + s.end) / 2.0);
    all
}

/// L'image d'une vidéo à étudier pour savoir où sont les visages à cet instant du fichier.
fn rank(v: &Video, t: f64) -> Option<u32> {
    v.glances(t, t).first().copied()
}

/// Un calque qui tient une bonne part de l'écran : les visages d'une vignette ne comptent pas.
fn wide(p: &Project, l: &Layer, t: f64) -> bool {
    let (a, k) = (content_area(l, t), l.scale.at(t));
    (a.w() * k.x * a.h() * k.y).abs() > 0.25 * (p.width * p.height) as f32
}

/// Vrai si `t` montre la vidéo dans le même cadre qu'à `now`.
fn steady(l: &Layer, t: f64, now: f64) -> bool {
    let (a, b) = (content_area(l, t), content_area(l, now));
    (a.w() - b.w()).abs() < 2.0 && (a.h() - b.h()).abs() < 2.0
}

impl Project {
    /// Les visages à l'écran autour d'un sous-titre, tels qu'on les connaît à cette heure.
    pub(crate) fn faces(&self, s: &Shown) -> Vec<Face> {
        let mut out = Vec::new();
        let now = (s.start + s.end) / 2.0;
        self.each_film(looks(s, self.duration()).into_iter(), |_, _, lt, l, i, v, shot| {
            if !l.visible || !wide(self, l, lt) || l.rot.at(lt) != 0.0 || !steady(l, lt, now) {
                return;
            }
            // Le cadrage se cherche encore : les mots se placeront une fois qu'il sera trouvé, sans sautiller d'ici là.
            if i.center.is_some() && self.center_progress(l).is_some() {
                return;
            }
            let Some(n) = rank(v, shot.t) else { return };
            let seen = match v.figures(n) {
                video::Look::Seen(f) => f,
                video::Look::Later => return v.await_figure(n),
                video::Look::Never => return,
            };
            if seen.iter().all(|f| f.head[3] == 0.0) {
                return;
            }
            let shown = crate::center::settle(self, Cow::Borrowed(l), lt);
            let Kind::Image(k) = &shown.kind else { return };
            let (b, part) = framed(k, content_area(&shown, lt), v.width as f32, v.height as f32);
            let (at, k) = (shown.pos.at(lt), shown.scale.at(lt));
            let across = |u: f32| at.x + k.x * (b.x0 + (u - part[0]) / (part[2] - part[0]).max(1e-4) * b.w());
            let down = |u: f32| at.y + k.y * (b.y0 + (u - part[1]) / (part[3] - part[1]).max(1e-4) * b.h());
            for f in seen.iter().filter(|f| f.head[3] > 0.0) {
                let [x, top, chin, w] = f.head;
                let face = Face { x: across(x), top: down(top), chin: down(chin), w: across(x + w) - across(x) };
                let (pw, ph) = (self.width as f32, self.height as f32);
                // Coupé par le bord ou tout au fond, il ne compte pas.
                if face.x > 0.0 && face.x < pw && face.w > pw * 0.07 && face.chin > 0.0 && face.top < ph {
                    out.push(face);
                }
            }
        });
        out
    }

    /// Ajoute les images à étudier pour que les sous-titres de ces instants évitent les visages.
    pub(crate) fn faces_sought(&self, times: &[f64], out: &mut BTreeMap<u64, BTreeSet<u32>>) {
        let Some(c) = self.captions.as_ref().filter(|c| c.shown && !self.videos.is_empty()) else { return };
        if !c.look.dodge && !c.items.iter().any(|i| i.look.as_ref().is_some_and(|l| l.dodge)) {
            return;
        }
        let mut when: BTreeSet<u64> = BTreeSet::new();
        for s in self.subtitles() {
            let asked = times.iter().any(|t| *t >= s.start - 1e-6 && *t < s.end);
            if asked && self.look_of(s.id).is_some_and(|l| l.dodge) {
                when.extend(looks(&s, self.duration()).into_iter().map(f64::to_bits));
            }
        }
        let mut when: Vec<f64> = when.into_iter().map(f64::from_bits).collect();
        when.sort_by(f64::total_cmp);
        self.each_film(when.into_iter(), |_, _, lt, l, i, v: &Arc<Video>, shot| {
            if l.visible && wide(self, l, lt) {
                out.entry(i.asset).or_default().extend(rank(v, shot.t));
            }
        });
    }
}

/// L'apparence d'un sous-titre une fois les visages évités.
pub(super) fn placed<'a>(p: &Project, look: &'a Look, s: &Shown, t: f64) -> Cow<'a, Look> {
    if !look.dodge || p.videos.is_empty() {
        return Cow::Borrowed(look);
    }
    let high = p.height as f32;
    let Some(b) = draw::block(p, look, s, t) else { return Cow::Borrowed(look) };
    let mut chin: Vec<f32> = p.faces(s).iter().map(|f| f.chin).collect();
    chin.sort_by(f32::total_cmp);
    // Un regard sur dix peut se tromper.
    let Some(chin) = chin.get((chin.len().saturating_sub(1)) * 9 / 10) else { return Cow::Borrowed(look) };
    let top = ((chin / high + 0.012) * SHELVES).ceil() / SHELVES * high;
    if top <= b.y0 {
        return Cow::Borrowed(look);
    }
    // Plus bas, les boutons des réseaux le cacheraient.
    let floor = (high * if p.height > p.width { 0.88 } else { 0.965 }).max(b.y1);
    let (mut look, mut tall) = (look.clone(), b.h());
    for _ in 0..3 {
        let k = ((floor - top) / tall).max(LEAST);
        if k >= 1.0 {
            break;
        }
        let small = Look { size: look.size * k, ..look.clone() };
        let Some(b) = draw::block(p, &small, s, t) else { break };
        (look, tall) = (small, b.h());
        if k <= LEAST {
            break;
        }
    }
    Cow::Owned(look.from_top(p, top.min(floor - tall), tall))
}
