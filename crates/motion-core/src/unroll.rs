//! Un film sans scènes : tout est calque, sur une seule suite de pistes.
//!
//! Les projets d'avant, et les modèles, sont écrits scène par scène. Ici, ce que portait chaque scène devient des
//! calques, comptés depuis le début du film : son fond, sa caméra, et la transition vers la suivante.
//! L'image reste la même.

use crate::cue::Hook;
use crate::model::*;

/// Deux calques qui se croisent moins que cela se suivent.
const TOUCH: f64 = 1e-3;

impl Project {
    /// Vrai si le film n'a plus que des calques.
    pub fn is_unrolled(&self) -> bool {
        let bare = |s: &Scene| s.background == Scene::black() && s.camera.is_none() && s.drift == 0.0 && s.travel == 0.0;
        self.scenes.len() == 1 && self.whole.is_none() && bare(&self.scenes[0])
    }

    /// Le même film, sans scènes.
    pub fn unrolled(mut self) -> Project {
        self.unroll();
        self
    }

    /// Change les scènes en calques. L'image et les sons restent les mêmes.
    pub fn unroll(&mut self) {
        if self.scenes.is_empty() || self.is_unrolled() {
            return;
        }
        let (total, n, end) = (self.duration(), self.scenes.len(), self.scenes.last().map_or(0, |s| s.id));
        for s in self.parts_mut() {
            // Une transition déjà posée garde la couleur qu'elle tirait de sa scène.
            let c = crate::render::accent(&[s]);
            for l in &mut s.layers {
                if let Kind::Pass(t) = &mut l.kind {
                    t.color = t.color.or(t.kind.has_color().then_some(c));
                }
            }
        }
        // Ce qui passe sous les scènes sans être coupé, à sa place dans chacune.
        let slots: Vec<_> = (0..n).map(|i| self.slots(i)).collect();
        let passes: Vec<_> = (0..n).map(|i| self.passing(i)).collect();
        let over = self.whole.take().map_or(Vec::new(), |w| w.layers);
        let lows: Vec<bool> = over.iter().map(|l| l.low).collect();
        let m = over.len();
        let mut all: Vec<Layer> = over.into_iter().map(|l| Layer { still: l.still || l.low, low: false, ..l }).collect();
        // Paires de rangs dans `all` : le premier se dessine sous le second.
        let mut under: Vec<(usize, usize)> = Vec::new();
        let meet = |a: &Layer, b: &Layer| a.start < b.end - TOUCH && b.start < a.end - TOUCH;
        let (mut zero, mut last) = (0.0, None);
        for (i, s) in std::mem::take(&mut self.scenes).into_iter().enumerate() {
            let long = s.duration;
            let mut pile: Vec<usize> = Vec::new();
            let lay = |all: &mut Vec<Layer>, pile: &mut Vec<usize>, mut l: Layer| {
                (l.start, l.end) = (l.start + zero, l.end + zero);
                pile.push(all.len());
                all.push(l);
            };
            let clear = s.background.mode == FillMode::Solid && s.background.c1.v.a == 0 && s.background.c1.keys.is_empty();
            if s.background.mode != FillMode::None && !clear {
                let l = Layer::new(self.new_id(), "Fond", Kind::Ground, 0.0, long);
                lay(&mut all, &mut pile, Layer { fill: s.background.clone(), still: true, ..l });
            }
            // Les calques qui traversent s'intercalent entre ceux de la scène.
            let mut slots = slots[i].iter().peekable();
            for (k, l) in s.layers.into_iter().enumerate() {
                while let Some(s) = slots.next_if(|s| s.1 <= k) {
                    pile.push(s.0);
                }
                if let Some(l) = fitted(l, long) {
                    lay(&mut all, &mut pile, l);
                }
            }
            pile.extend(slots.map(|s| s.0));
            if s.camera.is_some() || s.drift != 0.0 || s.travel != 0.0 {
                let rig = Rig { camera: s.camera, drift: s.drift, travel: s.travel };
                let l = Layer::new(self.new_id(), "Caméra", Kind::Camera(rig), 0.0, long);
                lay(&mut all, &mut pile, Layer { still: true, ..l });
            }
            if let Some(k) = last.take() {
                // La transition passe aussi au-dessus de ce qui arrive.
                under.extend(pile.iter().filter(|j| all[**j].start <= zero + TOUCH && all[**j].end > zero).map(|j| (*j, k)));
            }
            if let Some(t) = &passes[i] {
                // Son bruitage la désignait par la scène : elle en garde le numéro.
                let l = Layer::new(s.id, t.kind.label(), Kind::Pass(t.clone()), long - t.dur as f64, long);
                lay(&mut all, &mut pile, Layer { still: true, ..l });
                last = pile.last().copied();
            }
            for (k, b) in pile.iter().enumerate() {
                under.extend(pile[..k].iter().filter(|a| meet(&all[**a], &all[*b])).map(|a| (*a, *b)));
            }
            zero += long;
        }
        for b in (0..m).filter(|b| !lows[*b]) {
            let below = |a: &usize| (*a >= m || lows[*a] || *a < b) && meet(&all[*a], &all[b]);
            under.extend((0..all.len()).filter(below).map(|a| (a, b)));
        }
        rank(&mut all, &under);
        let mut s = Scene::new(self.new_id(), "", total, Scene::black());
        s.transition.kind = TransitionKind::Cut;
        s.layers = all;
        for x in &mut self.sounds {
            if let Some(c) = &mut x.cue
                && let Some(Hook::Scene(id)) = c.on
            {
                c.on = s.layer(id).map(|_| Hook::Enter(id));
                // Après la dernière scène, il n'accompagnait rien : on ne l'entendait pas.
                x.muted |= id == end;
            }
        }
        self.scenes.push(s);
        self.place_cues();
        self.tidy_links();
    }

    /// La transition qui suit la scène `i`, prête à se poser en calque.
    fn passing(&self, i: usize) -> Option<Transition> {
        let (s, next) = (&self.scenes[i], self.scenes.get(i + 1)?);
        let t = &s.transition;
        let color = t.color.or_else(|| t.kind.has_color().then(|| crate::render::accent(&[s, next])));
        let dur = t.dur.min(s.duration as f32).max(1e-3);
        (t.kind != TransitionKind::Cut).then(|| Transition { dur, late: true, color, ..t.clone() })
    }
}

impl Scene {
    /// Ce qu'on voit là où il n'y a rien.
    pub fn black() -> Fill {
        Fill::solid(Color::BLACK)
    }
}

/// Un calque ramené dans une scène qui dure `long`. Rien : on ne l'y voyait jamais.
fn fitted(mut l: Layer, long: f64) -> Option<Layer> {
    if matches!(l.kind, Kind::Pass(_)) {
        return (l.seam() < long).then_some(l);
    }
    if l.start >= long - TOUCH || l.end <= TOUCH {
        return None;
    }
    if l.start < 0.0 {
        l.trim_start(0.0);
        l.start = l.start.max(0.0);
        l.enter = None;
    }
    if l.end > long {
        // Son départ, prévu pour plus tard, ne se voyait pas.
        l.exit = l.exit.filter(|m| l.end - (m.dur as f64) < long);
        l.end = long;
    }
    Some(l)
}

/// Donne à chaque calque la piste la plus basse qui le laisse au-dessus de ce qu'il recouvre, et les range.
/// `under` : des paires (dessous, dessus).
fn rank(all: &mut Vec<Layer>, under: &[(usize, usize)]) {
    let mut at = vec![0usize; all.len()];
    for _ in 0..=all.len() {
        let mut moved = false;
        for (a, b) in under {
            if at[*b] <= at[*a] {
                at[*b] = at[*a] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    for (l, t) in all.iter_mut().zip(&at) {
        l.track = Some((*t).min(u8::MAX as usize) as u8);
    }
    all.sort_by_key(|l| l.track);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Options, Quality, render};
    use crate::templates;

    /// Le plus grand écart entre deux images, et la part des pixels où il se voit.
    fn gap(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap) -> (u8, f32) {
        let far = |(x, y): (&[u8], &[u8])| x.iter().zip(y).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
        let all: Vec<u8> = a.data().chunks(4).zip(b.data().chunks(4)).map(far).collect();
        (*all.iter().max().unwrap(), all.iter().filter(|v| **v > 24).count() as f32 / all.len() as f32)
    }

    #[test]
    fn templates_look_the_same_without_scenes() {
        let work: Vec<(usize, Aspect)> = (0..templates::ALL.len()).flat_map(|i| [Aspect::Wide, Aspect::Tall].map(|a| (i, a))).collect();
        let bad = std::sync::Mutex::new(Vec::new());
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..4 {
                sc.spawn(|| {
                    while let Some((i, a)) = work.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let p = (templates::ALL[*i].build)(*a);
                        let q = p.clone().unrolled();
                        assert!(q.is_unrolled() && (q.duration() - p.duration()).abs() < 1e-6);
                        assert_eq!(q.sounds.len(), p.sounds.len());
                        for (x, y) in p.sounds.iter().zip(&q.sounds) {
                            if (x.start - y.start).abs() > 1e-6 || p.unheard(x) != (q.unheard(y) || y.muted) {
                                bad.lock().unwrap().push(format!("{} {a:?} : bruitage {:?} {} {}, {:?} {} {}", templates::ALL[*i].name, x.cue, x.start, p.unheard(x), y.cue, y.start, q.unheard(y)));
                            }
                        }
                        let mut times: Vec<f64> = (0..4).map(|k| p.duration() * (k as f64 + 0.37) / 4.0).collect();
                        for k in 0..p.scenes.len() - 1 {
                            let (end, d) = (p.scene_start(k + 1), p.scenes[k].transition.dur as f64);
                            times.extend([0.15, 0.5, 0.85].map(|u| end - d * u));
                        }
                        let clear = p.scenes[0].background.mode == FillMode::None;
                        let o = Options { quality: Quality::Full, transparent: clear, ..Options::fit(&p, 240) };
                        for t in times {
                            let g = gap(&render(&p, t, &o), &render(&q, t, &o));
                            if g.1 > 0.002 {
                                bad.lock().unwrap().push(format!("{} {a:?} à {t:.2} s : {g:?}", templates::ALL[*i].name));
                            }
                        }
                    }
                });
            }
        });
        let bad = bad.into_inner().unwrap();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Ce que l'on peut faire avec des scènes, et que les modèles ne font pas.
    #[test]
    fn odd_projects_look_the_same_without_scenes() {
        let mut p = Project::blank(Aspect::Wide);
        let box_ = |p: &mut Project, x: f32, c: u32, a: f64, b: f64| {
            let mut l = Layer::new(p.new_id(), "", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 500.0, 500.0)), a, b);
            (l.pos, l.fill) = (vec2(x, 540.0).into(), Fill::solid(Color::hex(c)));
            l
        };
        let mut second = p.clone_scene(0);
        second.background = Fill::linear(Color::hex(0x103060), Color::hex(0x60A0C0), 30.0);
        p.scenes.push(second);
        (p.scenes[0].duration, p.scenes[1].duration) = (3.0, 4.0);
        // Un calque plus long que sa scène, un autre posé après sa fin, un déjà là au début.
        let more = [box_(&mut p, 400.0, 0xE02020, -1.0, 9.0), box_(&mut p, 900.0, 0x20E020, 3.5, 5.0)];
        p.scenes[0].layers.extend(more);
        p.scenes[0].drift = 0.2;
        let mut deep = box_(&mut p, 1300.0, 0x2020E0, 0.5, 4.0);
        deep.away = 1.0;
        p.scenes[1].layers.push(deep);
        p.scenes[1].camera = Some(crate::Camera::from(crate::Move::Orbit));
        // Une longue image sous les titres, et une autre par-dessus tout.
        let mut low = box_(&mut p, 1500.0, 0xF0C000, 1.0, 6.0);
        (low.low, low.track) = (true, Some(0));
        let top = box_(&mut p, 700.0, 0xFFFFFF, 2.0, 5.0);
        p.whole_mut().layers.extend([low, top]);
        p.scenes[0].layers.iter_mut().for_each(|l| l.track = Some(1));
        p.scenes[1].layers.iter_mut().for_each(|l| l.track = Some(1));
        for kind in TransitionKind::ALL.map(|k| k.0) {
            if matches!(kind, TransitionKind::Popup | TransitionKind::Photo | TransitionKind::Sketch) {
                continue;
            }
            p.scenes[0].transition = Transition { dur: 0.6, ..Transition::of(kind) };
            let q = p.clone().unrolled();
            assert!(q.is_unrolled() && q.layers().all(|l| !l.low));
            let o = Options::fit(&p, 320);
            for t in [0.5, 1.7, 2.35, 3.2, 4.4, 5.5, 6.9] {
                let g = gap(&render(&p, t, &o), &render(&q, t, &o));
                assert!(g.1 < 0.004, "{kind:?} à {t} : {g:?}");
            }
        }
        let q = p.clone().unrolled();
        assert_eq!(q.clone().unrolled(), q);
    }
}
