//! Suivre, d'image en image, ce qu'un coup de pinceau couvrait. Le mouvement entre images voisines est calculé
//! une fois pour toutes, en tâche de fond ; suivre un trait, c'est enchaîner ces mouvements depuis l'image peinte.

use super::book::{self, Book, For, Handle, Task};
use super::color;
use super::decode::Reader;
use super::flow::{SIDE, Small, cells, flow};
use super::index::{Bytes, Index, Tint};
use super::light::key;
use super::{SLACK, lock, threads};
use crate::cut::{Grid, Touch, stroke};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};

const MAGIC: &[u8; 8] = b"MDSUIVI1";
/// Un déplacement est rangé en huit-millièmes de l'image : moins d'un demi-pixel en 4K.
const FINE: f32 = 8192.0;
/// Positions gardées : une sur `MARK`, les autres se refont vite.
const MARK: usize = 16;
const NOTES: usize = 64;
const ROADS: usize = 32;
const PRINTS: usize = 128;
/// Images examinées d'un coup avant de rendre la main.
const STRIDE: usize = 48;
/// Au-delà, ce que le trait couvre ne ressemble plus à ce qui était peint. Un suivi juste reste sous 0,4.
const LOST: f32 = 0.6;
/// Images de suite avant de conclure : quelqu'un peut passer très vite devant.
const PATIENCE: usize = 3;
/// Au-delà, toute l'image a changé d'un coup.
const LEAP: f32 = 0.6;
/// Contraste en dessous duquel une surface est unie, sur 255.
const FLAT: f32 = 12.0;
/// Écart de temps qui ne sépare pas deux images.
const EPS: f64 = 1e-4;

pub struct Trail {
    path: PathBuf,
    index: Arc<Index>,
    tint: Tint,
    /// Images analysées, en rang d'affichage. Partout ailleurs, `k` est une place dans cette liste.
    steps: Vec<u32>,
    /// Taille des cartes.
    cells: (usize, usize),
    book: Book,
    memo: Mutex<Memo>,
}

/// Où est ce qui était peint, sur une autre image.
#[derive(Clone, Debug)]
pub enum Place {
    /// Pour chaque point de cette image, de combien se déplacer pour retrouver l'image peinte, et s'il y
    /// était déjà : 1, ou 0 pour ce qui s'est découvert depuis.
    Here(Arc<Grid<3>>),
    /// Le trait n'agit pas sur cette image.
    Gone,
    /// Le mouvement n'est pas encore calculé jusque-là.
    Unknown,
}

/// Première et dernière image où un trait agit, en secondes dans le fichier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub from: f64,
    pub to: f64,
    /// Faux tant que le calcul peut encore l'allonger.
    pub sure: bool,
}

/// Ce qu'on garde d'une image : son aperçu, et le mouvement depuis la précédente et vers elle.
struct Note {
    thumb: Grid<1>,
    back: Grid<2>,
    fore: Grid<2>,
    /// Part de l'image que le mouvement n'explique pas : proche de 1 à un changement de plan.
    leap: f32,
}

#[derive(Default)]
struct Memo {
    notes: VecDeque<(usize, Arc<Note>)>,
    roads: VecDeque<Road>,
    prints: VecDeque<Print>,
}

/// Déplacements entre une image peinte et une autre : de l'autre vers elle, puis d'elle vers l'autre.
struct Link {
    back: Grid<2>,
    fore: Grid<2>,
}

struct Road {
    from: usize,
    marks: BTreeMap<usize, Arc<Link>>,
    /// Places hors des repères, les plus récentes à la fin.
    loose: VecDeque<usize>,
}

/// Ce qu'un trait couvrait, pour le reconnaître plus loin.
struct Print {
    touch: Touch,
    cover: Grid<1>,
    /// Vers le début, puis vers la fin.
    walks: [Walk; 2],
}

#[derive(Clone, Copy)]
struct Walk {
    /// Dernière image où ce qui était peint se reconnaît.
    good: usize,
    seen: usize,
    bad: usize,
    end: bool,
}

impl Task for Trail {
    const FAULT: &str = "Suivi du pinceau impossible";

    fn book(&self) -> &Book {
        &self.book
    }

    fn pass(&self) -> Result<(), String> {
        let mut out = self.book.output();
        std::thread::scope(|sc| {
            let (give, take) = sync_channel::<(usize, Small, bool)>(3);
            let judge = sc.spawn(move || {
                let mut last: Option<(usize, Small)> = None;
                for (k, small, fresh) in take {
                    if fresh {
                        let old = last.as_ref().filter(|l| l.0 + 1 == k).map(|l| &l.1);
                        self.book.store(&mut out, self.steps[k], Note::new(old, &small).fold());
                    }
                    last = Some((k, small));
                }
            });
            let mut reader = Reader::new(&self.path, self.index.clone(), threads())?;
            let mut sent: HashSet<u32> = HashSet::new();
            let mut from = self.book.start();
            let (mut asked, mut last) = (from, None);
            while !self.book.stopped() {
                // On regarde ailleurs : la suite se fait là.
                let start = self.book.start();
                if start != asked {
                    (from, asked) = (start, start);
                }
                let Some(n) = self.book.missing(from, &sent) else {
                    if from == 0 {
                        break;
                    }
                    from = 0;
                    continue;
                };
                sent.insert(n);
                from = n + 1;
                let k = self.spot(n as usize);
                // Le mouvement se mesure depuis l'image d'avant : il la faut aussi.
                if k > 0 && last != Some(k - 1) && give.send((k - 1, self.small(&mut reader, k - 1)?, false)).is_err() {
                    break;
                }
                if give.send((k, self.small(&mut reader, k)?, true)).is_err() {
                    break;
                }
                last = Some(k);
            }
            drop(give);
            judge.join().map_err(|_| "calcul interrompu".to_string())
        })
    }
}

impl Trail {
    pub fn new(path: &Path, index: Arc<Index>, tint: Tint, size: (u32, u32), dir: Option<&Path>) -> Handle<Trail> {
        let file = dir.map(|d| d.join(format!("{:016x}.suivi", key(path, &index))));
        let book = Book::new(MAGIC, index.len(), file);
        let (steps, cells) = (index.spaced(), cells(size.0 as usize, size.1 as usize));
        Handle(Arc::new(Trail { path: path.into(), index, tint, steps, cells, book, memo: Mutex::default() }))
    }

    /// Demande le mouvement sur ces passages du fichier, en secondes, en commençant près de `start`.
    pub fn need(self: &Arc<Self>, who: For, spans: &[(f64, f64)], start: Option<f64>) {
        let mut ranks = BTreeSet::new();
        for (a, b) in spans {
            let first = self.spot(self.index.at(*a));
            let last = self.steps.partition_point(|n| (*n as usize) < self.index.at(*b)).min(self.steps.len() - 1);
            ranks.extend(self.steps[first..=last.max(first)].iter().copied());
        }
        book::need(self, who, ranks, start.map(|t| self.before(t)));
    }

    /// Passage à faire en premier : celui qu'on regarde.
    pub fn first(&self, t: f64) {
        self.book.first(self.before(t));
    }

    /// Un peu avant cet instant : on revient plus volontiers en arrière qu'on ne saute en avant.
    fn before(&self, t: f64) -> u32 {
        self.steps[self.spot(self.index.at(t)).saturating_sub(4)]
    }

    pub fn error(&self) -> Option<&str> {
        self.book.error()
    }

    pub fn progress(&self, who: For) -> Option<f32> {
        self.book.progress(who)
    }

    /// Dernière image analysée jusqu'à celle de rang `n`.
    fn spot(&self, n: usize) -> usize {
        self.steps.partition_point(|s| *s as usize <= n).max(1) - 1
    }

    fn time(&self, k: usize) -> f64 {
        self.index.pts(self.steps[k] as usize)
    }

    /// Image analysée où un trait a été peint.
    fn root(&self, at: f64) -> usize {
        let k = self.spot(self.index.at(at));
        let next = (k + 1).min(self.steps.len() - 1);
        if (self.time(next) - at).abs() < (self.time(k) - at).abs() { next } else { k }
    }

    /// Où est, sur l'image de rang `n`, ce que ce trait couvrait.
    pub fn place(&self, t: &Touch, n: usize) -> Place {
        let Some(w) = t.when else { return Place::Gone };
        let (root, now) = (self.root(w.at), self.index.pts(n));
        if w.from.is_some_and(|f| now < f - EPS) || w.to.is_some_and(|f| now > f + EPS) {
            return Place::Gone;
        }
        let a = self.spot(n);
        let b = if self.steps[a] as usize >= n { a } else { (a + 1).min(self.steps.len() - 1) };
        for k in [a, b] {
            // Tant que la personne n'a rien réglé, le trait s'arrête quand on ne reconnaît plus rien.
            let free = if k < root { w.from } else { w.to }.is_none();
            if k != root && free {
                match self.holds(t, root, k) {
                    Some(true) => {}
                    Some(false) => return Place::Gone,
                    None => return Place::Unknown,
                }
            }
        }
        let mut memo = lock(&self.memo);
        let mut at = |k: usize| self.field(&mut memo, root, k);
        match (at(a), at(b)) {
            (Some(f), _) if a == b => Place::Here(f),
            (Some(f), Some(g)) => {
                let k = ((now - self.time(a)) / (self.time(b) - self.time(a)).max(EPS)).clamp(0.0, 1.0) as f32;
                let v = f.v.iter().zip(&g.v).map(|(f, g)| std::array::from_fn(|n| f[n] + (g[n] - f[n]) * k));
                Place::Here(Arc::new(Grid { w: f.w, h: f.h, v: v.collect() }))
            }
            _ => Place::Unknown,
        }
    }

    /// Vrai si l'aperçu n'a plus rien à attendre pour ce trait sur cette image.
    pub fn settled(&self, t: &Touch, n: usize) -> bool {
        self.error().is_some() || !matches!(self.place(t, n), Place::Unknown)
    }

    /// Quand ce trait agit, d'après ce qui est calculé.
    pub fn reach(&self, t: &Touch) -> Option<Reach> {
        let w = t.when?;
        let root = self.root(w.at);
        let mut memo = lock(&self.memo);
        let side = |memo: &mut Memo, side: usize, set: Option<f64>| match set {
            Some(t) => (t, true),
            None => {
                let far = if side == 0 { 0 } else { self.steps.len() - 1 };
                let walk = self.walk(memo, t, root, side, far);
                (self.time(walk.good), walk.end)
            }
        };
        let (from, to) = (side(&mut memo, 0, w.from), side(&mut memo, 1, w.to));
        Some(Reach { from: from.0, to: to.0, sure: from.1 && to.1 || self.error().is_some() })
    }

    /// Vrai si ce qui était peint à la place `root` se reconnaît encore à la place `k`.
    fn holds(&self, t: &Touch, root: usize, k: usize) -> Option<bool> {
        let side = (k > root) as usize;
        let mut seen = usize::MAX;
        loop {
            let w = self.walk(&mut lock(&self.memo), t, root, side, k);
            let within = if side == 0 { w.good <= k } else { w.good >= k };
            if within || w.end {
                return Some(within);
            }
            // Le mouvement n'est pas calculé plus loin.
            if w.seen == seen {
                return None;
            }
            seen = w.seen;
        }
    }

    /// Avance de quelques images vers `goal` tant que le trait se reconnaît.
    fn walk(&self, memo: &mut Memo, t: &Touch, root: usize, side: usize, goal: usize) -> Walk {
        let same = |p: &Print| {
            let (a, b) = (&p.touch, t);
            a.points == b.points && a.size == b.size && a.when.map(|w| w.at) == b.when.map(|w| w.at)
        };
        // Le plus récent à la fin.
        let mut print = match memo.prints.iter().position(same) {
            Some(i) => memo.prints.remove(i).unwrap(),
            None => Print::new(t, root, self.cells),
        };
        let last = self.steps.len() - 1;
        for _ in 0..STRIDE {
            let w = print.walks[side];
            if w.seen == if side == 0 { 0 } else { last } {
                print.walks[side].end = true;
            }
            let past = if side == 0 { w.good <= goal } else { w.good >= goal };
            if print.walks[side].end || past {
                break;
            }
            let k = if side == 0 { w.seen - 1 } else { w.seen + 1 };
            let known = (self.note(memo, root), self.note(memo, k), self.note(memo, k.max(w.seen)));
            let ((Some(old), Some(new), Some(between)), Some(f)) = (known, self.field(memo, root, k)) else { break };
            let sight = print.compare(&old.thumb, &new.thumb, &f);
            let w = &mut print.walks[side];
            w.seen = k;
            if between.leap > LEAP || sight.area < 0.03 {
                w.end = true;
            } else if sight.gap > LOST || sight.area > 6.0 {
                w.bad += 1;
                w.end = w.bad == PATIENCE;
            } else {
                (w.good, w.bad) = (k, 0);
            }
        }
        let w = print.walks[side];
        memo.prints.push_back(print);
        if memo.prints.len() > PRINTS {
            memo.prints.pop_front();
        }
        w
    }

    /// Déplacement de chaque point de l'image `k` vers sa place dans l'image `root`, et s'il y était.
    fn field(&self, memo: &mut Memo, root: usize, k: usize) -> Option<Arc<Grid<3>>> {
        let link = self.link(memo, root, k)?;
        if k == root {
            return Some(Arc::new(link.back.map(|m| [m[0], m[1], 1.0])));
        }
        let (old, new) = (self.note(memo, root)?, self.note(memo, k)?);
        Some(Arc::new(link.trust(&old.thumb, &new.thumb)))
    }

    fn link(&self, memo: &mut Memo, root: usize, k: usize) -> Option<Arc<Link>> {
        let mut road = match memo.roads.iter().position(|r| r.from == root) {
            Some(i) => memo.roads.remove(i).unwrap(),
            None => {
                let (w, h) = self.cells;
                let still = Grid { w, h, v: vec![[0.0; 2]; w * h] };
                let start = Arc::new(Link { back: still.clone(), fore: still });
                Road { from: root, marks: BTreeMap::from([(root, start)]), loose: VecDeque::new() }
            }
        };
        let near = if k >= root { road.marks.range(root..=k).next_back() } else { road.marks.range(k..=root).next() };
        let mut now = near.map(|(k, l)| (*k, l.clone()));
        while let Some((i, l)) = now.take_if(|n| n.0 != k) {
            let next = if k > i { i + 1 } else { i - 1 };
            let Some(note) = self.note(memo, next.max(i)) else { break };
            let l = Arc::new(if k > i { l.longer(&note.back, &note.fore) } else { l.longer(&note.fore, &note.back) });
            road.keep(next, l.clone(), next == k);
            now = Some((next, l));
        }
        memo.roads.push_back(road);
        if memo.roads.len() > ROADS {
            memo.roads.pop_front();
        }
        now.map(|n| n.1)
    }

    fn note(&self, memo: &mut Memo, k: usize) -> Option<Arc<Note>> {
        if let Some(n) = memo.notes.iter().find(|n| n.0 == k) {
            return Some(n.1.clone());
        }
        let b = self.book.known().get(&self.steps[k])?.clone();
        let (w, h) = self.cells;
        let note = Arc::new(Note::unfold(&b, w, h)?);
        memo.notes.push_back((k, note.clone()));
        if memo.notes.len() > NOTES {
            memo.notes.pop_front();
        }
        Some(note)
    }

    /// Image analysée `k`, réduite. Une image abîmée est remplacée par la suivante.
    fn small(&self, reader: &mut Reader, k: usize) -> Result<Small, String> {
        let n = self.steps[k] as usize;
        reader.seek(n, SLACK)?;
        let mut found = None;
        while let Some((m, p)) = reader.next()? {
            found = Some(p);
            if m >= n {
                break;
            }
        }
        let p = found.ok_or("une image est illisible")?;
        let shrink = (p.w.max(p.h) as f32 / SIDE as f32).log2().floor().max(0.0) as u32;
        let img = color::to_rgba(&p, self.tint, self.index.track.turn, shrink).ok_or("image vide")?;
        Ok(Small::new(&img, self.cells))
    }
}

/// Milieu d'une case, en proportion de l'image.
fn middle<const N: usize>(g: &Grid<N>, i: usize) -> (f32, f32) {
    (((i % g.w) as f32 + 0.5) / g.w as f32, ((i / g.w) as f32 + 0.5) / g.h as f32)
}

impl Link {
    /// Une image de plus. `back` : déplacement depuis elle vers la précédente ; `fore` : l'inverse.
    fn longer(&self, back: &Grid<2>, fore: &Grid<2>) -> Link {
        // D'où vient chaque point, puis d'où il venait déjà.
        let one = |(i, m): (usize, &[f32; 2])| {
            let (x, y) = middle(back, i);
            let far = self.back.look(x + m[0], y + m[1]);
            [m[0] + far[0], m[1] + far[1]]
        };
        // Où en était chaque point peint, puis où il va.
        let two = |(i, m): (usize, &[f32; 2])| {
            let (x, y) = middle(fore, i);
            let far = fore.look(x + m[0], y + m[1]);
            [m[0] + far[0], m[1] + far[1]]
        };
        let (w, h) = (back.w, back.h);
        Link {
            back: Grid { w, h, v: back.v.iter().enumerate().map(one).collect() },
            fore: Grid { w, h, v: self.fore.v.iter().enumerate().map(two).collect() },
        }
    }

    /// Écarte ce qui s'est découvert depuis l'image peinte : derrière un objet qui avance, le décor
    /// semble venir de lui. L'aller-retour n'y ramène pas au départ, et l'image n'y ressemble pas.
    fn trust(&self, old: &Grid<1>, new: &Grid<1>) -> Grid<3> {
        let g = &self.back;
        let (w, h) = (g.w, g.h);
        let n = old.v.len() as f32;
        let mean = old.v.iter().map(|v| v[0]).sum::<f32>() / n;
        let contrast = (old.v.iter().map(|v| (v[0] - mean).abs()).sum::<f32>() / n).max(FLAT);
        let gaps = g.v.iter().enumerate().map(|(i, m)| {
            let (x, y) = middle(g, i);
            [(old.look(x + m[0], y + m[1])[0] - new.v[i][0]).abs() / contrast]
        });
        let gaps = Grid { w, h, v: gaps.collect() }.blur(1);
        let ramp = |v: f32, a: f32, b: f32| ((v - a) / (b - a)).clamp(0.0, 1.0);
        let one = |(i, m): (usize, &[f32; 2])| {
            let (x, y) = middle(g, i);
            let r = self.fore.look(x + m[0], y + m[1]);
            let off = ((m[0] + r[0]) * w as f32).hypot((m[1] + r[1]) * h as f32);
            [m[0], m[1], 1.0 - ramp(off, 1.0, 2.0) * ramp(gaps.v[i][0], 0.3, 0.6)]
        };
        Grid { w, h, v: g.v.iter().enumerate().map(one).collect() }
    }
}

impl Road {
    fn keep(&mut self, k: usize, g: Arc<Link>, goal: bool) {
        let mark = k % MARK == 0;
        if mark || goal {
            self.marks.insert(k, g);
        }
        if goal && !mark && !self.loose.contains(&k) {
            self.loose.push_back(k);
            if self.loose.len() > 4 {
                let old = self.loose.pop_front().unwrap();
                if old != self.from {
                    self.marks.remove(&old);
                }
            }
        }
    }
}

/// Ressemblance entre ce qui était peint et ce que le trait couvre plus loin.
struct Sight {
    /// Différence rapportée au contraste : 0 identique, vers 1 sans rapport.
    gap: f32,
    /// Surface couverte, par rapport à celle de départ.
    area: f32,
}

impl Print {
    fn new(t: &Touch, root: usize, (w, h): (usize, usize)) -> Print {
        // Un trait fin se juge avec ce qui l'entoure.
        let wide = Touch { size: t.size.max(3.0 / w.max(h) as f32), ..t.clone() };
        let mut cover = Grid { w, h, v: vec![[0.0]; w * h] };
        stroke(&wide, w, h, |i, c| cover.v[i] = [c]);
        let walk = Walk { good: root, seen: root, bad: 0, end: false };
        Print { touch: t.clone(), cover, walks: [walk; 2] }
    }

    fn compare(&self, old: &Grid<1>, new: &Grid<1>, field: &Grid<3>) -> Sight {
        let mut seen: Vec<(f32, f32, f32)> = Vec::new();
        for (i, m) in field.v.iter().enumerate() {
            let (x, y) = middle(field, i);
            let (x, y) = (x + m[0], y + m[1]);
            if (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y) {
                let c = self.cover.look(x, y)[0] * m[2];
                if c > 0.05 {
                    seen.push((c, old.look(x, y)[0], new.v[i][0]));
                }
            }
        }
        let sum = |f: &dyn Fn(&(f32, f32, f32)) -> f32| seen.iter().map(|s| s.0 * f(s)).sum::<f32>();
        let area = sum(&|_| 1.0);
        let full = self.cover.v.iter().map(|c| c[0]).sum::<f32>().max(1e-3);
        if area < 1e-3 {
            return Sight { gap: 0.0, area: 0.0 };
        }
        // Une lumière qui change déplace tout d'autant : ce n'est pas une perte.
        let (mean, shift) = (sum(&|s| s.1) / area, sum(&|s| s.2 - s.1) / area);
        let contrast = sum(&|s| (s.1 - mean).abs()) / area;
        let gap = sum(&|s| (s.2 - s.1 - shift).abs()) / area + (shift.abs() - 40.0).max(0.0);
        Sight { gap: gap / contrast.max(FLAT), area: area / full }
    }
}

impl Note {
    fn new(old: Option<&Small>, new: &Small) -> Note {
        let thumb = new.thumb();
        let Some(old) = old else {
            let still = Grid { w: thumb.w, h: thumb.h, v: vec![[0.0; 2]; thumb.v.len()] };
            return Note { thumb, back: still.clone(), fore: still, leap: 0.0 };
        };
        let (back, fore) = std::thread::scope(|s| {
            let fore = s.spawn(|| flow(old, new));
            (flow(new, old), fore.join())
        });
        let fore = fore.unwrap_or_else(|_| back.map(|v| [-v[0], -v[1]]));
        // Ce que l'image d'avant, déplacée, ne parvient pas à expliquer.
        let was = old.thumb();
        let n = thumb.v.len() as f32;
        let mean = thumb.v.iter().map(|v| v[0]).sum::<f32>() / n;
        let contrast = thumb.v.iter().map(|v| (v[0] - mean).abs()).sum::<f32>() / n;
        let rest = back.v.iter().enumerate().map(|(i, m)| {
            let (x, y) = middle(&back, i);
            (was.look(x + m[0], y + m[1])[0] - thumb.v[i][0]).abs()
        });
        let leap = rest.sum::<f32>() / n / contrast.max(FLAT);
        Note { thumb, back, fore, leap }
    }

    fn fold(&self) -> Vec<u8> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::fast());
        let mut b = vec![(self.leap * 100.0).min(255.0) as u8];
        b.extend(self.thumb.v.iter().map(|v| v[0].round() as u8));
        // Octets de même poids ensemble : ils se ressemblent et se compressent mieux.
        for (g, c) in [(&self.back, 0), (&self.back, 1), (&self.fore, 0), (&self.fore, 1)] {
            let v: Vec<[u8; 2]> = g.v.iter().map(|v| ((v[c] * FINE).round() as i16).to_be_bytes()).collect();
            b.extend(v.iter().map(|v| v[0]));
            b.extend(v.iter().map(|v| v[1]));
        }
        // Écrire en mémoire ne peut pas échouer.
        _ = e.write_all(&b);
        e.finish().unwrap_or_default()
    }

    fn unfold(b: &[u8], w: usize, h: usize) -> Option<Note> {
        let mut v = Vec::new();
        ZlibDecoder::new(b).read_to_end(&mut v).ok()?;
        let n = w * h;
        let mut r = Bytes(&v);
        let leap = r.u8()? as f32 / 100.0;
        let thumb = Grid { w, h, v: r.take(n)?.iter().map(|v| [*v as f32]).collect() };
        let mut plane = || {
            let (a, b) = (r.take(n)?, r.take(n)?);
            Some(a.iter().zip(b).map(|(a, b)| i16::from_be_bytes([*a, *b]) as f32 / FINE).collect::<Vec<f32>>())
        };
        let mut pair = || {
            let (x, y) = (plane()?, plane()?);
            Some(Grid { w, h, v: x.into_iter().zip(y).map(|(x, y)| [x, y]).collect() })
        };
        Some(Note { thumb, back: pair()?, fore: pair()?, leap })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::When;
    use crate::model::vec2;
    use std::time::{Duration, Instant};

    fn open(name: &str, dir: Option<&Path>) -> Handle<Trail> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name);
        let index = super::super::index::read(&mut std::fs::File::open(&path).unwrap(), super::super::index::Part::All).unwrap();
        Trail::new(&path, Arc::new(index), Tint::default(), (240, 136), dir)
    }

    fn follow(t: &Handle<Trail>, from: f64, to: f64) {
        t.need(For::Preview, &[(from, to)], Some(from));
        let since = Instant::now();
        while t.progress(For::Preview).is_some() {
            assert!(since.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(t.error(), None);
    }

    /// Milieu du carré à l'image `n`, en proportion : voir `walk` dans `tools/videos.py`.
    fn square(n: usize) -> (f32, f32) {
        let y = 68.0 + (20.0 * (n as f32 / 10.0).sin()).round();
        ((50.0 + 2.0 * n as f32) / 240.0, y / 136.0)
    }

    /// Un coup de pinceau au milieu du carré, peint à l'image `n`.
    fn dab(n: usize) -> Touch {
        let (x, y) = square(n);
        Touch { keep: false, size: 30.0 / 240.0, points: vec![vec2(x, y)], when: Some(When::new(n as f64 / 60.0)) }
    }

    fn gap(t: &Trail, touch: &Touch, painted: usize, n: usize) -> f32 {
        let Place::Here(g) = t.place(touch, n) else { panic!("image {n} : {:?}", t.place(touch, n)) };
        let (x, y) = square(n);
        let (px, py) = square(painted);
        let m = g.look(x, y);
        (x + m[0] - px).hypot((y + m[1] - py) * 136.0 / 240.0)
    }

    #[test]
    fn a_stroke_follows_what_it_covers() {
        for name in ["suivi.mp4", "suivi-telephone.mp4"] {
            let t = open(name, None);
            let touch = dab(30);
            // L'image peinte est connue d'avance, les autres non.
            assert!(gap(&t, &touch, 30, 30) < 1e-6);
            assert!(matches!(t.place(&touch, 40), Place::Unknown));
            follow(&t, 0.0, 2.0);
            // Les images impaires tombent entre deux images analysées.
            for n in 0..59 {
                let g = gap(&t, &touch, 30, n);
                assert!(g < 0.02, "{name} image {n} : {g}");
            }
        }
    }

    #[test]
    fn a_stroke_stops_where_the_scene_changes() {
        let t = open("suivi.mp4", None);
        follow(&t, 0.0, 2.0);
        let r = settle(&t, &dab(30));
        assert!(r.from == 0.0 && r.to > 54.0 / 60.0 && r.to < 59.5 / 60.0, "{r:?}");
        assert!((60..90).all(|n| matches!(t.place(&dab(30), n), Place::Gone)));
        // Dans l'autre sens aussi, et sur une partie unie du nouveau plan comme sur le reste.
        for x in [0.2, 0.5, 0.8] {
            let when = Some(When::new(75.0 / 60.0));
            let r = settle(&t, &Touch { keep: true, size: 0.1, points: vec![vec2(x, 0.5)], when });
            assert!(r.from > 59.5 / 60.0 && r.from < 65.0 / 60.0 && r.to > 1.4, "{r:?}");
        }
    }

    fn settle(t: &Trail, touch: &Touch) -> Reach {
        (0..50).map(|_| t.reach(touch).unwrap()).find(|r| r.sure).unwrap()
    }

    #[test]
    fn chosen_ends_are_respected() {
        let t = open("suivi.mp4", None);
        follow(&t, 0.0, 2.0);
        let mut touch = dab(30);
        touch.when = Some(When { at: 0.5, from: Some(20.0 / 60.0), to: Some(66.0 / 60.0) });
        let here = |n: usize| matches!(t.place(&touch, n), Place::Here(_));
        // Tiré au-delà du changement de plan : c'est voulu.
        assert_eq!((0..90).filter(|n| here(*n)).collect::<Vec<_>>(), (20..=66).collect::<Vec<_>>());
        assert_eq!(t.reach(&touch), Some(Reach { from: 20.0 / 60.0, to: 66.0 / 60.0, sure: true }));
    }

    #[test]
    fn the_work_is_kept_for_the_next_time() {
        let dir = std::env::temp_dir().join(format!("motion-suivi-{}", std::process::id()));
        let t = open("suivi.mp4", Some(&dir));
        follow(&t, 0.2, 0.8);
        let some = t.book.known().len();
        // Une image sur deux, et une de plus de chaque côté.
        assert!((18..=20).contains(&some), "{some}");
        drop(t);
        let t = open("suivi.mp4", Some(&dir));
        assert_eq!(t.book.known().len(), some);
        t.need(For::Export, &[(0.2, 0.8)], None);
        assert_eq!(t.progress(For::Export), None);
        assert!(gap(&t, &dab(30), 30, 40) < 0.02);
        _ = std::fs::remove_dir_all(dir);
    }
}
