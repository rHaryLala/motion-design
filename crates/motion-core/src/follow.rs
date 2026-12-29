//! Accrocher un calque à un objet d'une vidéo ou d'une photo : il garde sa place par rapport à lui,
//! quoi qu'on fasse à l'image qui le porte.

use crate::Within;
use crate::center;
use crate::geom::{Box2, Proj};
use crate::label::LabelProps;
use crate::model::*;
use crate::scene;
use crate::steady;
use crate::video::{Held, Mark, Quest, Shot};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Ce que suit un calque. Sa position est alors comptée depuis l'objet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    /// Calque, dans la même scène, qui montre l'objet.
    pub on: u64,
    /// Points posés sur l'objet, dans l'ordre où ils l'ont été. Une photo n'en a qu'un.
    pub marks: Vec<Mark>,
    /// Le calque change de taille avec l'objet.
    #[serde(default)]
    pub grow: bool,
}

/// Où est l'objet, en points du projet et hors mouvement de caméra.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub at: Vec2,
    pub scale: f32,
    /// 1 : bien visible. 0 : caché, ou hors du passage montré.
    pub seen: f32,
}

/// Un calque peut-il en porter d'autres ? Une image, et qui n'en suit pas une autre.
pub fn carries(l: &Layer) -> bool {
    matches!(l.kind, Kind::Image(_)) && l.follow.is_none()
}

/// Scène d'un calque.
pub fn scene_of(p: &Project, id: u64) -> Option<&Scene> {
    p.parts().map(|(_, s)| s).find(|s| s.layer(id).is_some())
}

/// Calque qui montre l'objet à l'instant `t` de la scène : celui choisi, ou un autre morceau de la même vidéo.
pub fn carrier<'a>(s: &'a Scene, f: &Follow, t: f64) -> Option<&'a Layer> {
    let on = s.layers.iter().find(|l| l.id == f.on && carries(l))?;
    let now = |l: &&Layer| t >= l.start - 1e-9 && t < l.end - 1e-9;
    let film = |l: &&Layer| on.take().is_some() && l.take().is_some() && carries(l) && asset(l) == asset(on);
    [on].into_iter().find(now).or_else(|| s.layers.iter().filter(film).find(now))
}

fn asset(l: &Layer) -> Option<u64> {
    match &l.kind {
        Kind::Image(i) => Some(i.asset),
        _ => None,
    }
}

/// Image montrée par un calque : sa place dans le plan du calque, la partie visible, et ce plan dans le projet.
fn picture(p: &Project, l: &Layer, t: f64) -> Option<(Box2, [f32; 4], Proj)> {
    let Kind::Image(i) = &l.kind else { return None };
    let size = match i.video {
        Some(_) => p.videos.get(&i.asset).map(|v| (v.width as f32, v.height as f32)),
        None => p.assets.get(&i.asset).map(|a| (a.image.width() as f32, a.image.height() as f32)),
    };
    Some(scene::picture_place(p, l, t, size.unwrap_or((1.0, 1.0))))
}

/// Place dans le projet d'un point de l'image que montre `l`, donné de 0 à 1.
pub fn spot_at(p: &Project, l: &Layer, t: f64, at: (f32, f32)) -> (f32, f32) {
    let Some((b, part, proj)) = picture(p, l, t) else { return (0.0, 0.0) };
    let on = |v: f32, lo: f32, hi: f32, a: f32, b: f32| a + (b - a) * (v - lo) / (hi - lo).max(1e-6);
    proj.map(on(at.0, part[0], part[2], b.x0, b.x1), on(at.1, part[1], part[3], b.y0, b.y1))
}

/// Quel point de l'image d'origine se voit sous un point du projet. Rien à côté d'elle.
pub fn source_at(p: &Project, l: &Layer, t: f64, at: (f32, f32)) -> Option<(f32, f32)> {
    let (b, part, proj) = picture(p, l, t)?;
    let (x, y) = Proj::unmap(&proj.inverse()?, at.0, at.1);
    let on = |v: f32, a: f32, b: f32, lo: f32, hi: f32| lo + (hi - lo) * (v - a) / (b - a).max(1e-6);
    let at = b.contains(x, y).then(|| (on(x, b.x0, b.x1, part[0], part[2]), on(y, b.y0, b.y1, part[1], part[3])))?;
    Some(original(p, l, t, at))
}

/// Hauteur d'une vidéo pour une largeur de 1.
fn tall(p: &Project, l: &Layer) -> f64 {
    asset(l).and_then(|id| p.videos.get(&id)).map_or(1.0, |v| v.height as f64 / v.width as f64)
}

/// Point de l'image d'origine d'un calque qui se montre à l'écran en `at`, les deux de 0 à 1 : une vidéo stabilisée se
/// déplace.
pub fn original(p: &Project, l: &Layer, t: f64, at: (f32, f32)) -> (f32, f32) {
    steady::hold(p, l, t).map_or(at, |h| steady::source(&h, at, tall(p, l)))
}

/// Instant du fichier que montre `l`, `t` secondes après son début. Zéro pour une photo.
pub fn moment(p: &Project, l: &Layer, t: f64) -> Shot {
    let film = l.take().and_then(|k| Some((k, p.videos.get(&asset(l)?)?)));
    film.map_or(Shot::from(0.0), |(k, v)| k.shot(t, v.duration))
}

/// Où est l'objet que suit `l`, `t` secondes après le début du calque.
pub fn anchor(p: &Project, l: &Layer, t: f64) -> Option<Anchor> {
    let f = l.follow.as_ref()?;
    let middle = Anchor { at: vec2(p.width as f32 / 2.0, p.height as f32 / 2.0), scale: 1.0, seen: 1.0 };
    let Some(s) = scene_of(p, l.id) else { return Some(middle) };
    // Compté dans la partie où on l'a trouvé : pour le dessin, un calque de tout le film est prêté aux scènes.
    let st = s.layer(l.id).map_or(l.start, |l| l.start) + t;
    let now = carrier(s, f, st);
    // Hors du passage montré, là où l'objet a été vu en dernier.
    let Some(v) = now.or_else(|| s.layers.iter().find(|l| l.id == f.on && carries(l))) else { return Some(middle) };
    let vt = (st - v.start).within(0.0, (v.len() - 1e-6).max(0.0));
    let shot = moment(p, v, vt);
    let film = v.take().and_then(|_| p.videos.get(&asset(v)?));
    let far = |m: &&Mark| (m.at - shot.t).abs();
    let near = f.marks.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
    // Vidéo introuvable, ou photo : le point posé fait foi.
    let plain = Held { x: near.x, y: near.y, scale: 1.0, seen: 1.0, sure: true };
    let calm = steady::plan(p, v);
    let h = film.and_then(|v| v.held(&f.marks, shot, calm.as_deref())).unwrap_or(plain);
    let (x, y) = spot_at(p, v, vt, (h.x, h.y));
    let seen = if now.is_some() { h.seen } else { 0.0 };
    Some(Anchor { at: vec2(x, y), scale: h.scale, seen })
}

/// Ce qu'on sait du suivi d'un calque sur toute sa durée, en secondes depuis son début.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    /// Passages où l'objet se cache.
    pub gaps: Vec<(f64, f64)>,
    /// Instants où un point a été posé.
    pub marks: Vec<f64>,
}

pub fn trace(p: &Project, l: &Layer) -> Trace {
    let mut out = Trace::default();
    let Some((f, s)) = l.follow.as_ref().zip(scene_of(p, l.id)) else { return out };
    // Une image sur soixante par seconde, ou un peu moins sur un très long calque.
    let n = (l.len() * 60.0).ceil().clamp(1.0, 4000.0) as usize;
    let step = l.len() / n as f64;
    let mut near = vec![(f64::MAX, 0.0); f.marks.len()];
    let mut open = false;
    for i in 0..n {
        let t = (i as f64 + 0.5) * step;
        let gone = anchor(p, l, t).is_some_and(|a| a.seen <= 0.0);
        match (gone, open) {
            (true, false) => out.gaps.push((t - step / 2.0, t + step / 2.0)),
            (true, true) => out.gaps.last_mut().unwrap().1 = t + step / 2.0,
            _ => {}
        }
        open = gone;
        if let Some(v) = carrier(s, f, l.start + t).filter(|v| v.take().is_some()) {
            let at = moment(p, v, l.start + t - v.start).t;
            for (m, best) in f.marks.iter().zip(&mut near) {
                *best = if (m.at - at).abs() < best.0 { ((m.at - at).abs(), t) } else { *best };
            }
        }
    }
    out.marks = near.into_iter().filter(|b| b.0 < 0.05).map(|b| b.1).collect();
    out
}

/// Le calque tel qu'il se montre `t` secondes après son début : rendu à l'objet qu'il suit, son sujet au milieu.
pub fn resolve<'a>(p: &Project, l: &'a Layer, t: f64) -> Cow<'a, Layer> {
    center::settle(p, tied(p, l, t), t)
}

fn tied<'a>(p: &Project, l: &'a Layer, t: f64) -> Cow<'a, Layer> {
    let Some(f) = &l.follow else { return Cow::Borrowed(l) };
    let Some(a) = anchor(p, l, t) else { return Cow::Borrowed(l) };
    let mut out = l.clone();
    out.follow = None;
    let d = l.pos.at(t);
    out.pos = vec2(a.at.x + d.x, a.at.y + d.y).into();
    if f.grow {
        let s = l.scale.at(t);
        out.scale = vec2(s.x * a.scale, s.y * a.scale).into();
    }
    if let Kind::Label(_) = out.kind {
        let since = appeared(p, l, t);
        // Un titre immobile l'est à l'écran, même si la caméra avance vers l'objet.
        let lens = scene_of(p, l.id).and_then(|s| p.lens(s, l, l.start + t));
        if let (Kind::Label(LabelProps { pin: Some(q), .. }), Some(z)) = (&mut out.kind, lens) {
            let (x, y) = z.under((q.x, q.y), p.center());
            *q = vec2(x, y);
        }
        let arm = pinned(&out, t);
        let Kind::Label(k) = &mut out.kind else { unreachable!() };
        (k.since, k.arm) = (since, arm.unwrap_or(k.arm));
    }
    out.opacity = (l.opacity.at(t).clamp(0.0, 1.0) * a.seen).into();
    Cow::Owned(out)
}

/// Bras d'une étiquette dont le titre est immobile, pour un point placé là où est le calque.
fn pinned(l: &Layer, t: f64) -> Option<Vec2> {
    let Kind::Label(LabelProps { pin: Some(q), .. }) = &l.kind else { return None };
    let (at, s, r) = (l.pos.at(t), l.scale.at(t), -l.rot.at(t).to_radians());
    let nonzero = |v: f32| if v.abs() < 1e-4 { 1e-4 } else { v };
    let (x, y) = (q.x - at.x, q.y - at.y);
    Some(vec2((x * r.cos() - y * r.sin()) / nonzero(s.x), (x * r.sin() + y * r.cos()) / nonzero(s.y)))
}

/// Temps écoulé depuis que l'objet suivi par une étiquette est visible. Rien s'il l'était déjà au début du dessin.
fn appeared(p: &Project, l: &Layer, t: f64) -> Option<f32> {
    let Kind::Label(k) = &l.kind else { return None };
    let hidden = |t: f64| anchor(p, l, t).is_some_and(|a| a.seen <= 0.0);
    let steps = (k.draw_in as f64 * 30.0).ceil().min(240.0) as usize;
    let back = (0..=steps).map(|i| t - i as f64 / 30.0).take_while(|x| *x >= 0.0).find(|x| hidden(*x))?;
    let (mut a, mut b) = (back, (back + 1.0 / 30.0).min(t));
    for _ in 0..6 {
        let m = (a + b) / 2.0;
        if hidden(m) { a = m } else { b = m }
    }
    Some((t - b) as f32)
}

impl Layer {
    /// Décroche le calque en le laissant là où il se trouve, `t` secondes après son début.
    pub fn unhook(&mut self, a: Anchor) {
        let Some(f) = self.follow.take() else { return };
        self.pos.map(|p| *p = vec2(p.x + a.at.x, p.y + a.at.y));
        if f.grow {
            self.scale.map(|s| *s = vec2(s.x * a.scale, s.y * a.scale));
        }
        if let Some(arm) = pinned(self, 0.0)
            && let Kind::Label(k) = &mut self.kind
        {
            (k.arm, k.pin) = (arm, None);
        }
    }
}

impl Project {
    /// Prépare le retrait de calques d'une scène : ce qui les suivait passe à un autre morceau de la même vidéo,
    /// ou reste là où il est à l'instant `t` de la scène.
    pub fn unhook_from(&mut self, scene: usize, gone: &[u64], t: f64) {
        let s = self.part(scene);
        let mut next: Vec<(usize, Result<u64, Anchor>)> = Vec::new();
        for (i, l) in s.layers.iter().enumerate().filter(|(_, l)| !gone.contains(&l.id)) {
            let Some(f) = l.follow.as_ref().filter(|f| gone.contains(&f.on)) else { continue };
            let old = s.layers.iter().find(|l| l.id == f.on);
            let other = |x: &&Layer| !gone.contains(&x.id) && carries(x) && x.take().is_some() && asset(x) == old.and_then(asset);
            let heir = s.layers.iter().filter(|_| old.is_some_and(|o| o.take().is_some())).find(other);
            let at = (t - l.start).within(0.0, l.len());
            next.push((i, match heir {
                Some(o) => Ok(o.id),
                None => Err(anchor(self, l, at).unwrap()),
            }));
        }
        for (i, n) in next {
            let l = &mut self.part_mut(scene).layers[i];
            match n {
                Ok(id) => l.follow.as_mut().unwrap().on = id,
                Err(a) => l.unhook(a),
            }
        }
    }

    /// Objets à suivre dans chaque vidéo pour montrer ces instants, chacun sur le passage où il sert.
    pub fn quests(&self, times: impl Iterator<Item = f64>) -> BTreeMap<u64, Vec<Quest>> {
        let mut out: BTreeMap<u64, Vec<Quest>> = self.videos.keys().map(|id| (*id, Vec::new())).collect();
        let times: Vec<f64> = times.collect();
        for (id, q) in self.chased(times.iter().copied()) {
            out.entry(id).or_default().push(q);
        }
        // Les formes d'un étalonnage qui suivent un objet : chacune sur les passages où on la voit.
        let mut shapes: BTreeMap<*const Vec<Mark>, (u64, f64, f64, &Vec<Mark>)> = BTreeMap::new();
        self.each_shot(times.iter().copied(), |_, i, v, shot| {
            for m in i.grade.iter().flat_map(|g| g.marks()) {
                let end = shot.t + 1.1 / v.rate();
                let u = shapes.entry(m).or_insert((i.asset, shot.t, end, m));
                (u.1, u.2) = (u.1.min(shot.t), u.2.max(end));
            }
        });
        for (id, from, to, marks) in shapes.into_values() {
            out.entry(id).or_default().push(Quest { marks: marks.clone(), from, to });
        }
        if self.layers().all(|l| l.follow.is_none()) {
            return out;
        }
        let mut used: BTreeMap<(u64, u64), (f64, f64, &Vec<Mark>)> = BTreeMap::new();
        for t in times {
            let Some((k, lt)) = self.locate(t) else { break };
            for (s, lt) in self.shown_at(k, lt) {
                for l in s.layers.iter().filter(|l| l.active_at(lt)) {
                    let Some(f) = &l.follow else { continue };
                    let Some(v) = carrier(s, f, lt) else { continue };
                    let Some((id, film)) = asset(v).filter(|_| v.take().is_some()).and_then(|id| Some((id, self.videos.get(&id)?))) else { continue };
                    let at = moment(self, v, lt - v.start).t;
                    // Un ralenti, ou le flou de mouvement, peut aussi montrer l'image d'après.
                    let end = at + 1.1 / film.rate();
                    let u = used.entry((id, l.id)).or_insert((at, end, &f.marks));
                    (u.0, u.1) = (u.0.min(at), u.1.max(end));
                }
            }
        }
        for ((id, _), (from, to, marks)) in used {
            let q = Quest { marks: marks.clone(), from, to };
            let list = out.entry(id).or_default();
            if !list.contains(&q) {
                list.push(q);
            }
        }
        out
    }
}

/// Remet d'aplomb les liens d'une scène venue d'un fichier. `size` : celle du projet.
pub(crate) fn sanitize(s: &mut Scene, size: (f32, f32)) {
    // L'objet et ce qui le suit peuvent être de part et d'autre d'un bloc.
    let mut all = Vec::new();
    s.layers.iter().for_each(|l| l.deep(&mut all));
    let on: Vec<u64> = all.into_iter().filter(|l| matches!(l.kind, Kind::Image(_))).map(|l| l.id).collect();
    s.layers.iter_mut().for_each(|l| l.each_deep(&mut |l| {
        let Some(f) = &mut l.follow else { return };
        f.marks.retain(|m| m.at.is_finite() && m.x.is_finite() && m.y.is_finite());
        for m in &mut f.marks {
            (m.at, m.x, m.y) = (m.at.max(0.0), m.x.clamp(0.0, 1.0), m.y.clamp(0.0, 1.0));
        }
        if f.marks.is_empty() || !on.contains(&f.on) || f.on == l.id {
            l.unhook(Anchor { at: vec2(size.0 / 2.0, size.1 / 2.0), scale: 1.0, seen: 1.0 });
        }
    }));
}

/// Ce calque désignait d'anciens calques : il désigne maintenant leurs copies.
pub fn remap(l: &mut Layer, pairs: &[(u64, u64)]) {
    let new = |id: &mut u64| *id = pairs.iter().find(|p| p.0 == *id).map_or(*id, |p| p.1);
    l.each_deep(&mut |l| {
        l.follow.iter_mut().for_each(|f| new(&mut f.on));
        if let Kind::Image(ImageProps { back_of: Some(b), .. }) = &mut l.kind {
            new(&mut b.layer);
        }
        if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind {
            c.focus.iter_mut().for_each(|f| new(&mut f.on));
        }
    });
}

/// Donne aux liens les nouveaux numéros des calques.
pub(crate) fn renumber(s: &mut Scene, pairs: &[(u64, u64)]) {
    s.layers.iter_mut().for_each(|l| remap(l, pairs));
    for f in s.camera.iter_mut().flat_map(|c| &mut c.focus) {
        if let Some(p) = pairs.iter().find(|p| p.0 == f.on) {
            f.on = p.1;
        }
    }
}
