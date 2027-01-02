//! Ce qu'a fait la caméra, d'une image du fichier à la suivante : de quoi redresser une vidéo qui tremble.
//! Chaque image est superposée à une image de référence proche ; la même sert longtemps, et les erreurs ne
//! s'ajoutent pas.

use crate::Within;
use super::align::{Anchor, Homo, SPREAD, Sim};
use super::book::{self, Book, For, Handle, Task};
use super::decode::Reader;
use super::index::{Bytes, Index};
use super::light::key;
use super::path::gray;
use super::spot::Gray;
use super::{SLACK, threads};
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;

const MAGIC: &[u8; 8] = b"MDCALME1";
/// Plus grand côté de l'image étudiée.
const SIDE: usize = 640;
/// Images étudiées d'une traite, toujours les mêmes ensemble : le résultat ne dépend pas de l'ordre des demandes.
const BLOCK: usize = 120;
/// Part des points bien superposés, et de ceux qui se voient encore, en dessous desquelles on change de référence.
const SURE: f32 = 0.7;
const WIDE: f32 = 0.7;
/// Part des points bien superposés en dessous de laquelle on ne sait pas ce qu'a fait la caméra.
const LEAST: f32 = 0.35;
/// Voix qu'il faut pour y croire, et ce qu'il en faut au moins quand presque tous sont d'accord.
const MANY: f32 = 10.0;
const FEW: f32 = 5.0;
const MOST_OF: f32 = 0.6;
/// Ressemblance de deux images vues de loin en dessous de laquelle ce sont deux plans.
const ALIKE: f64 = 0.6;
/// Écart de clarté habituel, sur 255, que même un changement de plan ne prouve pas.
const PALE: f64 = 10.0;
/// Ce que vaut la perspective quand la caméra bouge trop peu pour la mesurer, et le poids de cet avis.
const USUAL: f64 = 1.4;
const TRUST: f64 = 5e-4;
const MOST: f64 = 2.5;

/// Ce qu'a fait la caméra depuis l'image d'avant.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    /// De l'image d'avant vers celle-ci.
    to: Sim,
    /// Ce que dit cette image de la perspective : deux sommes, dont le rapport est `bow`.
    bend: (f64, f64),
    kind: Way,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Assez de morceaux de l'image sont d'accord.
    Sure = 0,
    /// Autre plan : rien à voir avec l'image d'avant.
    Cut = 1,
    /// De l'eau, un flou, un mur uni : mieux vaut croire les images voisines.
    Vague = 2,
}

const NONE: Step = Step { to: Sim::SAME, bend: (0.0, 0.0), kind: Way::Sure };

/// Mouvement de la caméra sur un passage, dans l'image redressée, en proportion de sa largeur depuis son milieu.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// Une par image : de la précédente vers celle-ci. Rien au début d'un plan.
    pub steps: Vec<Option<Sim>>,
    /// Voir `Sim::bent`.
    pub bow: f64,
}

pub struct Sway {
    path: PathBuf,
    index: Arc<Index>,
    book: Book,
    /// Taille du fichier, avant de le redresser.
    size: (f64, f64),
}

impl Task for Sway {
    const FAULT: &str = "Stabilisation impossible";

    fn book(&self) -> &Book {
        &self.book
    }

    fn pass(&self) -> Result<(), String> {
        let mut out = self.book.output();
        let none = HashSet::new();
        while !self.book.stopped() {
            let Some(n) = self.book.missing(self.book.start(), &none).or_else(|| self.book.missing(0, &none)) else { break };
            self.block((n as usize).saturating_sub(self.index.first) / BLOCK, &mut out)?;
        }
        Ok(())
    }
}

/// Compare les images d'un bloc l'une après l'autre.
struct Walk {
    anchor: Anchor,
    /// De la référence vers l'image d'avant.
    to: Homo,
    last: Gray,
    /// Morceaux de l'image d'accord la dernière fois.
    faith: Vec<f32>,
}

/// Une image retrouvée dans une autre.
struct Found {
    /// Part des morceaux d'accord entre eux, et leur nombre.
    good: f32,
    votes: f32,
    /// Part de l'image encore visible.
    seen: f32,
    to: Homo,
    who: Vec<f32>,
}

impl Walk {
    fn new(g: Gray) -> Walk {
        Walk { anchor: Anchor::new(&g, |_, _| 1.0), to: Homo::SAME, last: g, faith: Vec::new() }
    }

    fn next(&mut self, g: Gray) -> Step {
        let (w, h) = g.size();
        let tall = (h / w) as f64;
        let mut found = Walk::find(&self.anchor, &self.to, &g, &self.faith);
        if found.good < SURE || found.seen < WIDE {
            // La référence a vieilli : l'image d'avant la remplace.
            let fresh = Anchor::new(&self.last, |_, _| 1.0);
            let near = Walk::find(&fresh, &Homo::SAME, &g, &self.faith);
            if near.good >= found.good * 0.9 || found.seen < WIDE {
                (self.anchor, self.to, found) = (fresh, Homo::SAME, near);
            }
        }
        if !(found.votes >= MANY && found.good >= LEAST || found.votes >= FEW && found.good >= MOST_OF) {
            let cut = alike(&self.last, &g) < ALIKE;
            *self = Walk::new(g);
            return Step { kind: if cut { Way::Cut } else { Way::Vague }, ..NONE };
        }
        let m = &found.to.0;
        let bend = (-(m[6] * m[2] + m[7] * m[5]), m[2] * m[2] + m[5] * m[5]);
        let to = found.to.after(&self.to.back()).sim(tall);
        (self.to, self.last, self.faith) = (found.to, g, found.who);
        Step { to, bend, kind: Way::Sure }
    }

    fn find(a: &Anchor, guess: &Homo, g: &Gray, faith: &[f32]) -> Found {
        let near = a.vote(g, guess, faith);
        let far = a.fit(g, *guess, |_, _| 1.0);
        let wide = a.vote(g, &far.to, faith);
        // À voix presque égales, celui qui bouge le moins.
        let best = if wide.weight > near.weight * 1.1 { wide } else { near };
        if best.heard < 4 {
            return Found { good: 0.0, votes: 0.0, seen: far.seen, to: *guess, who: Vec::new() };
        }
        let to = a.refine(g, &best).to;
        Found { good: best.score / best.heard as f32, votes: best.score, seen: far.seen, to, who: best.votes }
    }
}

/// Ressemblance de deux images vues de loin, sans les superposer : 1 pour la même, ou pour deux murs unis.
fn alike(a: &Gray, b: &Gray) -> f64 {
    let far = |g: &Gray| g.levels.iter().rposition(|l| l.w.max(l.h) >= 32).unwrap_or(0);
    let (a, b) = (&a.levels[far(a)].v, &b.levels[far(b)].v);
    let mean = |v: &[u8]| v.iter().map(|v| *v as f64).sum::<f64>() / v.len().max(1) as f64;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb, mut far) = (0.0, 1e-3, 1e-3, 0.0);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (*a as f64 - ma, *b as f64 - mb);
        (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
        far += (a - b).powi(2);
    }
    if (far / a.len().max(1) as f64).sqrt() < PALE { 1.0 } else { ab / (aa * bb).sqrt() }
}

/// Là où l'on ne sait pas ce qu'a fait la caméra, elle continue comme juste avant et juste après.
fn trust(all: &mut [Step]) {
    let mut from = 0;
    while let Some(a) = (from..all.len()).find(|i| all[*i].kind == Way::Vague) {
        let b = (a..all.len()).find(|i| all[*i].kind != Way::Vague).unwrap_or(all.len());
        let near = |i: Option<usize>| i.and_then(|i| all.get(i)).filter(|s| s.kind == Way::Sure).map(|s| s.to);
        let (old, new) = (near(a.checked_sub(1)), near(Some(b)));
        let (old, new) = (old.or(new).unwrap_or(Sim::SAME), new.or(old).unwrap_or(Sim::SAME));
        for (k, i) in (a..b).enumerate() {
            let k = (k + 1) as f64 / (b - a + 1) as f64;
            let m = |f: fn(&Sim) -> f64| f(&old) + (f(&new) - f(&old)) * k;
            all[i].to = Sim { a: m(|s| s.a), b: m(|s| s.b), x: m(|s| s.x), y: m(|s| s.y) };
        }
        from = b;
    }
}

impl Step {
    fn fold(&self) -> Vec<u8> {
        let v = [self.to.a, self.to.b, self.to.x, self.to.y, self.bend.0, self.bend.1];
        v.iter().flat_map(|v| (*v as f32).to_be_bytes()).chain([self.kind as u8]).collect()
    }

    fn unfold(b: &[u8]) -> Option<Step> {
        let mut r = Bytes(b);
        let mut v = [0.0; 6];
        for v in &mut v {
            *v = f32::from_bits(r.u32()?) as f64;
        }
        let ok = v.iter().all(|v| v.is_finite());
        ok.then_some(Step { to: Sim { a: v[0], b: v[1], x: v[2], y: v[3] }, bend: (v[4], v[5]), kind: match r.take(1)?[0] { 0 => Way::Sure, 1 => Way::Cut, _ => Way::Vague } })
    }
}

impl Sway {
    /// `size` : taille de l'image redressée.
    pub fn new(path: &Path, index: Arc<Index>, size: (u32, u32), dir: Option<&Path>) -> Handle<Sway> {
        let book = Book::new(MAGIC, index.len(), dir.map(|d| d.join(format!("{:016x}.calme", key(path, &index)))));
        let (w, h) = (size.0 as f64, size.1 as f64);
        let size = if index.track.turn % 2 == 1 { (h, w) } else { (w, h) };
        Handle(Arc::new(Sway { path: path.into(), index, book, size }))
    }

    /// Demande le mouvement de la caméra de telle à telle image, pour chacun de ces passages.
    pub fn need(self: &Arc<Self>, who: For, spans: &[(u32, u32)], start: Option<u32>) {
        let ranks: BTreeSet<u32> = spans.iter().flat_map(|(a, b)| *a..=*b).collect();
        book::need(self, who, ranks, start);
    }

    pub fn error(&self) -> Option<&str> {
        self.book.error()
    }

    pub fn progress(&self, who: For) -> Option<f32> {
        self.book.progress(who)
    }

    /// Vrai s'il n'y a plus rien à attendre de ce passage.
    pub fn settled(&self, (a, b): (u32, u32)) -> bool {
        self.error().is_some() || self.book.known().range(a..=b).count() == (b.max(a) - a + 1) as usize
    }

    /// Étudie un bloc d'images. Celles qui sont déjà connues sont refaites, sans être rangées une seconde fois.
    fn block(&self, k: usize, out: &mut Option<File>) -> Result<(), String> {
        let from = self.index.first + k * BLOCK;
        let to = (from + BLOCK).min(self.index.len());
        let root = from.max(self.index.first + 1) - 1;
        std::thread::scope(|sc| {
            let (give, take) = sync_channel::<(usize, Gray)>(4);
            let judge = sc.spawn(move || {
                let mut walk: Option<Walk> = None;
                let mut next = from;
                let mut store = |n: usize, s: Step| {
                    if !self.book.known().contains_key(&(n as u32)) {
                        self.book.store(out, n as u32, s.fold());
                    }
                };
                for (n, g) in take {
                    let s = match &mut walk {
                        None => {
                            walk = Some(Walk::new(g));
                            NONE
                        }
                        Some(w) => w.next(g),
                    };
                    // Une image abîmée manque : la suivante dit ce qui s'est passé depuis.
                    (next..n).for_each(|n| store(n, NONE));
                    if n >= from {
                        store(n, s);
                        next = n + 1;
                    }
                }
                (next, store)
            });
            let read = self.read(root, to, &give);
            drop(give);
            let (next, mut store) = judge.join().map_err(|_| "calcul interrompu".to_string())?;
            if read? {
                (next..to).for_each(|n| store(n, NONE));
            }
            Ok(())
        })
    }

    /// Lit les images de `root` à `to`, sans elle. Faux si plus personne ne les attend.
    fn read(&self, root: usize, to: usize, give: &std::sync::mpsc::SyncSender<(usize, Gray)>) -> Result<bool, String> {
        let mut r = Reader::new(&self.path, self.index.clone(), threads())?;
        r.seek(root, SLACK)?;
        while let Some((n, p)) = r.next()? {
            if n >= to {
                break;
            }
            if n >= root && give.send((n, gray(&p, SIDE))).is_err() {
                break;
            }
            if n % 16 == 0 && (self.book.stopped() || !(root..to).any(|n| self.book.wants(n as u32))) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Le mouvement de la caméra de telle à telle image, si tout est connu.
    pub fn sweep(&self, (a, b): (u32, u32)) -> Option<Sweep> {
        let known = self.book.known();
        let mut all: Vec<Step> = (a..=b).map(|n| Step::unfold(known.get(&n)?)).collect::<Option<_>>()?;
        drop(known);
        trust(&mut all);
        let sum = all.iter().fold((USUAL * TRUST, TRUST), |t, s| (t.0 + s.bend.0, t.1 + s.bend.1));
        let bow = (sum.0 / sum.1).within(0.0, MOST);
        let (w, h) = self.size;
        let turn = self.index.track.turn;
        let wide = if turn % 2 == 1 { h } else { w };
        let stand = |s: Sim| {
            // La perspective pousse les bords plus que le milieu : c'est le milieu qui compte.
            let tall = h / w;
            let (x, y) = (s.x / (1.0 + bow * SPREAD) * w, s.y / (1.0 + bow * SPREAD * tall * tall) * w);
            let (x, y) = match turn {
                1 => (-y, x),
                2 => (-x, -y),
                3 => (y, -x),
                _ => (x, y),
            };
            Sim { x: x / wide, y: y / wide, ..s }
        };
        let steps = all.iter().map(|s| (s.kind != Way::Cut).then(|| stand(s.to))).collect();
        Some(Sweep { steps, bow: bow * (wide / w).powi(2) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un décor sans répétition, filmé par une caméra tournée de `turn` (gauche-droite, haut-bas, penchée).
    fn seen(turn: (f64, f64, f64), focal: f64) -> Gray {
        let (w, h) = (640usize, 360usize);
        let to = Sim { a: turn.2.cos(), b: turn.2.sin(), x: focal * turn.0, y: focal * turn.1 }.bent(1.0 / (focal * focal));
        let one = |i: usize| {
            let (x, y) = (((i % w) as f64 + 0.5) / w as f64 - 0.5, ((i / w) as f64 + 0.5 - h as f64 / 2.0) / w as f64);
            let (u, v) = to.map(x, y);
            let s = (u * 41.0 + (v * 17.0).sin() * 3.0).sin() + (v * 53.0 + (u * 23.0).cos() * 2.0).sin() + (u * 97.0 + v * 71.0).sin() * 0.6;
            (120.0 + 38.0 * s) as u8
        };
        Gray::new(w, h, (0..w * h).map(one).collect())
    }

    #[test]
    fn small_turns_add_up_without_drifting() {
        let turn = |i: usize| ((i as f64 * 0.9).sin() * 0.02 + i as f64 * 0.002, (i as f64 * 0.7).cos() * 0.015, (i as f64 * 0.5).sin() * 0.01);
        let f = 0.85;
        let mut walk = Walk::new(seen(turn(0), f));
        let steps: Vec<Step> = (1..40).map(|i| walk.next(seen(turn(i), f))).collect();
        assert!(steps.iter().all(|s| s.kind == Way::Sure));
        let sum = steps.iter().fold((0.0, 0.0), |t, s| (t.0 + s.bend.0, t.1 + s.bend.1));
        let bow = sum.0 / sum.1;
        assert!((bow * f * f - 1.0).abs() < 0.15, "{bow}");
        // Le décor va à l'opposé de la caméra.
        let x: f64 = steps.iter().map(|s| s.to.x / (1.0 + bow * SPREAD)).sum();
        let want = -f * (turn(39).0 - turn(0).0);
        assert!((x - want).abs() < 0.002, "{x} {want}");
        let s = steps[10];
        assert_eq!(Step::unfold(&s.fold()).map(|t| (t.to.x - s.to.x).abs() < 1e-7 && t.kind == s.kind), Some(true));
    }

    #[test]
    fn another_shot_is_a_cut() {
        let mut walk = Walk::new(seen((0.0, 0.0, 0.0), 0.8));
        assert_eq!(walk.next(seen((0.01, 0.0, 0.0), 0.8)).kind, Way::Sure);
        assert_eq!(walk.next(seen((1.7, 0.9, 0.4), 0.8)).kind, Way::Cut);
        assert_eq!(walk.next(seen((1.71, 0.9, 0.4), 0.8)).kind, Way::Sure);
    }

    /// Du grain sur un mur uni, différent à chaque image.
    fn grain(k: usize) -> Gray {
        let mut r = 7919 * (k as u64 + 1);
        let one = |_| {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (127 + (r >> 33) % 5) as u8
        };
        Gray::new(640, 360, (0..640 * 360).map(one).collect())
    }

    #[test]
    fn a_blank_wall_says_nothing() {
        let mut walk = Walk::new(grain(0));
        for k in 1..6 {
            let s = walk.next(grain(k));
            assert!(s.kind != Way::Cut && s.to.x.hypot(s.to.y) < 2e-4, "{s:?}");
        }
    }

    #[test]
    fn someone_moving_in_front_is_not_the_camera() {
        // Un grand rectangle très contrasté, qui couvre un tiers de l'image, traverse un décor pâle.
        let at = |k: usize| {
            let g = seen((0.003 * k as f64, 0.0, 0.0), 0.85);
            let v = g.levels[0].v.iter().enumerate().map(|(i, v)| {
                let (x, y) = (i % 640, i / 640);
                let from = 120 + k * 6;
                let own = (from..from + 240).contains(&x) && (60..360).contains(&y);
                if own { if ((x - from) / 17 + y / 13) % 2 == 0 { 235 } else { 20 } } else { 90 + v / 4 }
            });
            Gray::new(640, 360, v.collect())
        };
        let mut walk = Walk::new(at(0));
        for k in 1..12 {
            let s = walk.next(at(k));
            assert!((s.to.x + 0.003 * 0.85).abs() < 5e-4 && s.to.y.abs() < 5e-4, "{k} {s:?}");
        }
    }

    #[test]
    fn a_doubt_takes_after_its_neighbours() {
        let of = |x: f64| Step { to: Sim { x, ..Sim::SAME }, ..NONE };
        let lost = Step { kind: Way::Vague, ..NONE };
        let cut = Step { kind: Way::Cut, ..NONE };
        let mut all = vec![lost, of(1.0), lost, lost, of(4.0), cut, lost, of(2.0), lost];
        trust(&mut all);
        assert_eq!(all.iter().map(|s| s.to.x.round()).collect::<Vec<_>>(), [1.0, 1.0, 2.0, 3.0, 4.0, 0.0, 2.0, 2.0, 2.0]);
    }
}
