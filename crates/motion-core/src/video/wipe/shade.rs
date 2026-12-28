//! Une ombre ne cache rien : elle assombrit. En suivant chaque point du sol pendant que l'ombre glisse dessus, on
//! trouve de combien elle assombrit chacun de ses endroits, puis on rend la lumière. Le vrai décor réapparaît, avec
//! ce qui y bouge ; rien n'est inventé.

use crate::Within;
use super::super::index::Bytes;
use super::super::threads;
use super::film::{Film, Still};
use super::zone::{Place, Track, Zones, strays};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Cases sur la taille d'une ombre, pour la placer puis pour la connaître finement.
const ROUGH: f32 = 24.0;
const FINE: f32 = 56.0;
/// Images comparées entre elles, et de combien en combien.
const KEYS: usize = 40;
const GAPS: [usize; 5] = [1, 3, 7, 13, 21];
/// Le noir n'est jamais tout à fait noir : ce qu'on ajoute avant de comparer des rapports.
pub const FLOOR: f32 = 2.0;
/// Une ombre n'éclaircit jamais, et ne va pas jusqu'au noir complet.
const DEEP: f32 = -2.6;
/// En dessous de cette part de sa force habituelle, l'ombre est trop mêlée à une autre pour apprendre d'elle.
const WEAK: f32 = 0.75;

/// L'ombre dans ses propres repères.
const CENTER: Place = Place { x: 0.0, y: 0.0, k: 1.0, turn: 0.0 };

type Rgb = [f32; 3];

/// De combien une ombre assombrit chacun de ses endroits (en logarithme), dans ses propres repères.
#[derive(Clone)]
pub struct Shade {
    x: f32,
    y: f32,
    cell: f32,
    w: usize,
    h: usize,
    v: Vec<Rgb>,
}

impl Shade {
    /// L'assombrissement à un endroit, donné autour du milieu de l'ombre et à sa taille d'origine.
    pub fn look(&self, u: f32, v: f32) -> Rgb {
        let (x, y) = ((u - self.x) / self.cell, (v - self.y) / self.cell);
        if x < 0.0 || y < 0.0 || x >= self.w as f32 - 1.0 || y >= self.h as f32 - 1.0 {
            return [0.0; 3];
        }
        let (i, j) = (x as usize, y as usize);
        let (a, b) = (x - i as f32, y - j as f32);
        let p = |i: usize, j: usize| self.v[j * self.w + i];
        let (p, q, r, s) = (p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1));
        std::array::from_fn(|c| (p[c] * (1.0 - a) + q[c] * a) * (1.0 - b) + (r[c] * (1.0 - a) + s[c] * a) * b)
    }

    /// Ce que couvre une tache, de 0 à 1.
    pub fn cover(t: &Track) -> Shade {
        let (s, _) = Study::grid(t, FINE);
        let v = (0..s.v.len()).map(|n| s.node(n)).map(|(u, v)| [(0.5 - t.blob.depth(&CENTER, u, v) / 3.0).clamp(0.0, 1.0); 3]).collect();
        Shade { v, ..s }
    }

    pub fn corners(&self) -> [(f32, f32); 4] {
        let (x, y) = (self.x + (self.w - 1) as f32 * self.cell, self.y + (self.h - 1) as f32 * self.cell);
        [(self.x, self.y), (x, self.y), (self.x, y), (x, y)]
    }

    pub fn fold(&self, add: &mut impl FnMut(u32)) {
        [self.x.to_bits(), self.y.to_bits(), self.cell.to_bits(), self.w as u32, self.h as u32].into_iter().for_each(&mut *add);
        self.v.iter().flatten().for_each(|v| add(v.to_bits()));
    }

    pub fn unfold(r: &mut Bytes) -> Option<Shade> {
        let mut f = || r.u32().map(f32::from_bits);
        let (x, y, cell) = (f()?, f()?, f()?);
        let (w, h) = (r.u32()? as usize, r.u32()? as usize);
        let data = r.take(w.checked_mul(h)?.checked_mul(12)?)?;
        let one = |b: &[u8]| f32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        let v: Vec<Rgb> = data.chunks_exact(12).map(|b| [one(b), one(&b[4..]), one(&b[8..])]).collect();
        (w > 1 && h > 1 && cell > 0.0).then_some(Shade { x, y, cell, w, h, v })
    }

    fn node(&self, n: usize) -> (f32, f32) {
        (self.x + (n % self.w) as f32 * self.cell, self.y + (n / self.w) as f32 * self.cell)
    }
}

/// Une image prête à être comparée.
#[derive(Clone)]
struct Key {
    frame: usize,
    still: Arc<Still>,
    /// L'ombre y est bien placée.
    ready: bool,
    /// Elle y est mêlée à une autre ombre.
    weak: bool,
}

/// « Cet endroit de l'ombre assombrit de tant de plus que celui-là. »
struct Link {
    p: u32,
    /// Coin de la case où tombe l'autre endroit, et où dedans. `u32::MAX` : hors de l'ombre.
    q: u32,
    a: f32,
    b: f32,
    d: Rgb,
    /// Écart auquel s'attendre.
    slack: f32,
}

/// Ce que l'ombre change en un point d'une image : sa couleur en logarithme, et le flou de cette mesure.
pub fn taste(s: &Still, x: f32, y: f32, r: f32) -> (Rgb, f32) {
    let taps = [(-r, -r), (r, -r), (-r, r), (r, r)].map(|(a, b)| s.at(x + a, y + b));
    let ln = |c: usize| (taps.iter().map(|t| t[c]).sum::<f32>() / 4.0 + FLOOR).ln();
    let g = taps.map(|t| t[0] * 0.3 + t[1] * 0.6 + t[2] * 0.1);
    let mean = g.iter().sum::<f32>() / 4.0 + FLOOR;
    let busy = ((g[1] + g[3] - g[0] - g[2]).abs() + (g[2] + g[3] - g[0] - g[1]).abs()) / (4.0 * r.max(0.3)) / mean;
    ([ln(0), ln(1), ln(2)], busy * 0.5 + 2.0 / mean + 0.01)
}

pub struct Study<'a> {
    film: &'a Film,
    zones: &'a Zones,
    track: &'a Track,
    /// Cases dont l'assombrissement est à trouver, et tendance de chacune à n'en avoir aucun.
    free: Vec<Option<f32>>,
    pub shade: Shade,
    /// Place de l'ombre sur chaque image, affinée.
    pub places: Vec<Option<Place>>,
    /// Ce qu'il y a d'elle sur chaque image, de 0 à 1 : sous un arbre, elle disparaît dans une ombre plus grande.
    pub forces: Vec<f32>,
    /// Vrai quand on la connaît assez pour en juger.
    sure: bool,
    keys: Vec<Key>,
    /// Image d'où l'on part.
    at: usize,
    /// Passage étudié, et ce qui en était déjà connu.
    pub span: Range<usize>,
    known: Range<usize>,
    go: &'a (dyn Fn() -> bool + Sync),
}

impl<'a> Study<'a> {
    /// La grille où l'on cherche l'ombre, avec `cells` cases sur sa taille.
    fn grid(track: &Track, cells: f32) -> (Shade, Vec<Option<f32>>) {
        let b = &track.blob;
        let size = b.across();
        let cell = (size / cells).max(1.0);
        let more = size * 0.45 + 4.0;
        let (hw, hh) = (b.size.0 / 2.0 + more, b.size.1 / 2.0 + more);
        let (w, h) = ((hw * 2.0 / cell).ceil() as usize + 1, (hh * 2.0 / cell).ceil() as usize + 1);
        let shade = Shade { x: -hw, y: -hh, cell, w, h, v: vec![[0.0; 3]; w * h] };
        let rim = size * 0.15 + 2.0;
        let free = (0..w * h).map(|n| shade.node(n)).map(|(u, v)| {
            let d = b.depth(&CENTER, u, v);
            (d < rim).then(|| 0.02 + 40.0 * (d / rim).max(0.0).powi(2))
        });
        let free = free.collect();
        (shade, free)
    }

    /// L'étude d'un passage qui contient l'image peinte. `go` répond faux pour abandonner.
    pub fn new(film: &'a Film, zones: &'a Zones, track: &'a Track, span: Range<usize>, go: &'a (dyn Fn() -> bool + Sync)) -> Option<Study<'a>> {
        let (shade, free) = Self::grid(track, ROUGH);
        let places = track.stands.iter().map(|s| s.map(|s| s.at)).collect();
        let at = track.blob.at;
        let keys = Self::open_keys(film, track, &span, at);
        let forces = vec![1.0; film.len()];
        (keys.len() > 2).then_some(Study { film, zones, track, free, shade, places, forces, sure: false, keys, at, span, known: at..at + 1, go })
    }

    /// La suite de cette étude sur un autre passage, qui partage quelques images avec elle.
    pub fn next(&self, span: Range<usize>) -> Option<Study<'a>> {
        let known = span.start.max(self.span.start)..span.end.min(self.span.end);
        let at = if span.end > self.span.end { known.end.checked_sub(1)? } else { known.start };
        let at = (0..self.film.len()).filter(|i| known.contains(i) && self.places[*i].is_some()).min_by_key(|i| i.abs_diff(at))?;
        let keys = Self::open_keys(self.film, self.track, &span, at);
        let (rough, free) = Self::grid(self.track, ROUGH);
        let v = (0..rough.v.len()).map(|n| rough.node(n)).map(|(x, y)| self.shade.look(x, y)).collect();
        let (places, forces) = (self.places.clone(), self.forces.clone());
        (keys.len() > 2).then_some(Study { free, shade: Shade { v, ..rough }, places, forces, sure: true, keys, at, span, known, ..*self })
    }

    fn open_keys(film: &Film, track: &Track, span: &Range<usize>, at: usize) -> Vec<Key> {
        let seen: Vec<usize> = span.clone().filter(|i| track.stands[*i].is_some()).collect();
        let n = seen.len().min(KEYS);
        let mut picks: Vec<usize> = (0..n).map(|k| seen[k * (seen.len() - 1) / (n - 1).max(1)]).collect();
        // L'image de départ en fait toujours partie : sa place, elle, est sûre.
        if let Err(i) = picks.binary_search(&at) {
            picks.insert(i, at);
        }
        let next = AtomicUsize::new(0);
        let keys: Mutex<Vec<Key>> = Mutex::default();
        std::thread::scope(|s| {
            for _ in 0..threads() {
                s.spawn(|| {
                    while let Some(i) = picks.get(next.fetch_add(1, Relaxed)) {
                        if let Some(p) = film.still(*i) {
                            super::super::lock(&keys).push(Key { frame: *i, still: Arc::new(p), ready: true, weak: false });
                        }
                    }
                });
            }
        });
        let mut keys = keys.into_inner().unwrap_or_else(|e| e.into_inner());
        keys.sort_by_key(|k| k.frame);
        keys
    }

    /// Un point qui se voit, et que rien d'autre qu'on efface ne touche.
    fn open(&self, i: usize, x: f32, y: f32) -> bool {
        x > 2.0 && y > 2.0 && x < self.film.w as f32 - 3.0 && y < self.film.h as f32 - 3.0
            && self.zones.0.iter().filter(|t| !std::ptr::eq(*t, self.track) && !t.blob.keep).all(|t| t.stands[i].is_none_or(|s| t.blob.depth(&s.at, x, y) > 4.0))
    }

    /// Ce que deux images disent de l'ombre, l'une par l'autre.
    fn compare(&self, a: &Key, b: &Key, out: &mut Vec<Link>) {
        let (Some(pa), Some(pb), Some(sa), Some(sb)) = (self.places[a.frame], self.places[b.frame], self.track.stands[a.frame], self.track.stands[b.frame]) else { return };
        let way = sb.ground.back().after(&sa.ground);
        let s = &self.shade;
        let r = s.cell * 0.25;
        let start = out.len();
        let mut ring: [Vec<f32>; 3] = Default::default();
        for p in 0..s.v.len() {
            let (u, v) = s.node(p);
            let (x, y) = pa.outside(u, v);
            if !self.open(a.frame, x, y) {
                continue;
            }
            let (x2, y2) = way.map(x as f64, y as f64);
            let (x2, y2) = (x2 as f32, y2 as f32);
            if !self.open(b.frame, x2, y2) {
                continue;
            }
            let (u2, v2) = pb.inside(x2, y2);
            let (fx, fy) = ((u2 - s.x) / s.cell, (v2 - s.y) / s.cell);
            let on = fx >= 0.0 && fy >= 0.0 && fx < s.w as f32 - 1.0 && fy < s.h as f32 - 1.0;
            let q = if on { fy as usize * s.w + fx as usize } else { usize::MAX };
            let free = |n: usize| self.free[n].is_some();
            let touched = on && (free(q) || free(q + 1) || free(q + s.w) || free(q + s.w + 1));
            let ((ca, na), (cb, nb)) = (taste(&a.still, x, y, r * pa.k), taste(&b.still, x2, y2, r * pb.k));
            let d: Rgb = std::array::from_fn(|c| ca[c] - cb[c]);
            if !free(p) && !touched {
                (0..3).for_each(|c| ring[c].push(d[c]));
                continue;
            }
            let q = if touched { q as u32 } else { u32::MAX };
            out.push(Link { p: p as u32, q, a: fx.fract(), b: fy.fract(), d, slack: na + nb });
        }
        // La lumière de toute l'image a pu changer : ce que disent les alentours, que l'ombre ne touche pas.
        let gain = ring.map(|mut v| {
            let mid = v.len() / 2;
            if mid < 40 { 0.0 } else { *v.select_nth_unstable_by(mid, f32::total_cmp).1 }
        });
        out[start..].iter_mut().for_each(|l| (0..3).for_each(|c| l.d[c] -= gain[c]));
    }

    /// Les comparaisons de chaque paire d'images, toujours dans le même ordre : leur somme dépend un peu de l'ordre où on
    /// les prend, et un même trait doit toujours donner le même résultat.
    fn links(&self) -> Vec<Vec<Link>> {
        let keys: Vec<&Key> = self.keys.iter().filter(|k| k.ready && !k.weak).collect();
        let n = keys.len();
        let pairs: Vec<(usize, usize)> = (0..n).flat_map(|i| GAPS.iter().filter(move |g| i + **g < n).flat_map(move |g| [(i, i + g), (i + g, i)])).collect();
        let next = AtomicUsize::new(0);
        let mut all: Vec<(usize, Vec<Link>)> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads())
                .map(|_| {
                    s.spawn(|| {
                        let mut out = Vec::new();
                        loop {
                            let k = next.fetch_add(1, Relaxed);
                            let Some((a, b)) = pairs.get(k) else { return out };
                            let mut links = Vec::new();
                            self.compare(keys[*a], keys[*b], &mut links);
                            out.push((k, links));
                        }
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
        });
        all.sort_by_key(|l| l.0);
        all.into_iter().map(|l| l.1).collect()
    }

    /// Trouve l'assombrissement qui contente au mieux toutes les comparaisons. `soft` : à quel point le lisser.
    fn solve(&mut self, links: &[Vec<Link>], soft: f32) {
        if self.sure && self.keys.iter().filter(|k| k.ready && !k.weak).count() < 8 {
            // Elle ne se montre presque pas ici : on garde ce qu'on savait d'elle.
            return;
        }
        let free: Vec<Option<f32>> = self.free.clone();
        let (w, h) = (self.shade.w, self.shade.h);
        let now = &self.shade.v;
        let planes: Vec<Vec<f32>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..3)
                .map(|c| {
                    let free = &free;
                    s.spawn(move || {
                        let mut x: Vec<f32> = now.iter().map(|v| v[c]).collect();
                        for _ in 0..3 {
                            relax(&mut x, links, c, free, w, h, soft);
                            x.iter_mut().for_each(|v| *v = v.within(DEEP, 0.0));
                        }
                        x
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| vec![0.0; w * h])).collect()
        });
        for (n, v) in self.shade.v.iter_mut().enumerate() {
            *v = [planes[0][n], planes[1][n], planes[2][n]];
        }
    }

    /// La forme peinte, d'une seule teinte.
    fn flat(&mut self, tone: Rgb) {
        let soft = self.track.blob.across() * 0.08 + 1.0;
        let form = (0..self.shade.v.len()).map(|n| self.shade.node(n)).map(|(u, v)| (0.5 - self.track.blob.depth(&CENTER, u, v) / soft).clamp(0.0, 1.0));
        self.shade.v = form.map(|f| tone.map(|t| t * f)).collect();
    }

    /// La teinte qui contente au mieux toutes les comparaisons, si l'ombre a la forme peinte.
    fn tone(&mut self, links: &[Vec<Link>], from: f32) -> Rgb {
        self.flat([1.0; 3]);
        let (w, form) = (self.shade.w, self.shade.v.iter().map(|v| v[0]).collect::<Vec<_>>());
        let mut tone = [from; 3];
        for _ in 0..4 {
            let (mut up, mut low) = ([0.0f64; 3], [1e-6f64; 3]);
            for l in links.iter().flatten() {
                let q = l.q as usize;
                let far = if l.q == u32::MAX { 0.0 } else { (form[q] * (1.0 - l.a) + form[q + 1] * l.a) * (1.0 - l.b) + (form[q + w] * (1.0 - l.a) + form[q + w + 1] * l.a) * l.b };
                let g = form[l.p as usize] - far;
                for c in 0..3 {
                    let e = (g * tone[c] - l.d[c]) / (l.slack * 2.0);
                    let k = ((0.05 / l.slack).powi(2).min(4.0) / (1.0 + e * e)) as f64;
                    up[c] += k * (g * l.d[c]) as f64;
                    low[c] += k * (g * g) as f64;
                }
            }
            tone = std::array::from_fn(|c| (up[c] / low[c]) as f32);
        }
        tone
    }

    /// Ce qui contredit encore les comparaisons, de 0 à 1.
    fn doubt(&self, links: &[Vec<Link>]) -> f32 {
        let (v, w) = (&self.shade.v, self.shade.w);
        let (mut sum, mut all) = (0.0f64, 1e-6f64);
        for l in links.iter().flatten() {
            let q = l.q as usize;
            let far = if l.q == u32::MAX { 0.0 } else { (v[q][1] * (1.0 - l.a) + v[q + 1][1] * l.a) * (1.0 - l.b) + (v[q + w][1] * (1.0 - l.a) + v[q + w + 1][1] * l.a) * l.b };
            let e = ((v[l.p as usize][1] - far - l.d[1]) / (l.slack * 2.0)).powi(2);
            let k = (0.05 / l.slack).powi(2).min(4.0) as f64;
            sum += k * (e / (1.0 + e)) as f64;
            all += k;
        }
        (sum / all) as f32
    }

    /// Recale l'ombre sur l'image `i` d'après ce qu'on sait d'elle et du sol, à partir de ces places possibles.
    /// `wide` : chercher tout autour, au lieu de seulement affiner.
    fn settle(&self, i: usize, still: &Still, guesses: &[Place], wide: bool) -> Option<Place> {
        let mut p = *guesses.first()?;
        let s = &self.shade;
        let pts = self.bare(i, still, &p)?;
        if pts.len() < 60 {
            return Some(p);
        }
        if guesses.len() > 1 || wide {
            p = self.seek(&pts, guesses, wide);
        }
        let start = p;
        let size = self.track.blob.across();
        for _ in 0..3 {
            // Moindres carrés sur la place, la taille, l'angle, et un éclairage d'ensemble.
            let (mut m, mut v) = ([[0.0f64; 5]; 5], [0.0f64; 5]);
            let e = s.cell;
            for (x, y, d, slack) in &pts {
                let (u, t) = p.inside(*x, *y);
                let (l, lx, ly) = (s.look(u, t), s.look(u + e, t), s.look(u, t + e));
                let (lx0, ly0) = (s.look(u - e, t), s.look(u, t - e));
                for c in 0..3 {
                    let (gu, gv) = ((lx[c] - lx0[c]) / (2.0 * e), (ly[c] - ly0[c]) / (2.0 * e));
                    let off = d[c] - l[c];
                    let w = 1.0 / (slack * slack + off * off * 0.3);
                    // Avancer l'ombre d'un point recule d'autant l'endroit regardé.
                    let j = [-gu, -gv, -(gu * u + gv * t) / size, (gu * t - gv * u) / size, 1.0].map(|v| v as f64);
                    for a in 0..5 {
                        (0..5).for_each(|b| m[a][b] += w as f64 * j[a] * j[b]);
                        v[a] += w as f64 * j[a] * off as f64;
                    }
                }
            }
            let scale = (m[0][0] + m[1][1]) * 0.5;
            // Taille et angle ne bougent que s'ils y gagnent franchement.
            m[0][0] += scale * 0.02 + 1e-6;
            m[1][1] += scale * 0.02 + 1e-6;
            m[2][2] += scale * 0.01 + 1e-6;
            m[3][3] += scale * 0.01 + 1e-6;
            m[4][4] += 1e-6;
            let Some(d) = gauss(m, v) else { break };
            let lim = size as f64 * 0.08;
            let (du, dv) = (d[0].within(-lim, lim) as f32, d[1].within(-lim, lim) as f32);
            let (x, y) = p.outside(du, dv);
            (p.x, p.y) = (x, y);
            p.k *= 1.0 + (d[2] / size as f64).clamp(-0.05, 0.05) as f32;
            p.turn += (d[3] / size as f64).clamp(-0.06, 0.06) as f32;
        }
        let old = start;
        ((p.x - old.x).hypot(p.y - old.y) < size * p.k * 0.6 && (0.4..2.5).contains(&(p.k / old.k))).then_some(p).or(Some(old))
    }

    /// Autour de cette place : chaque point, de combien il diffère du sol sans ombre, et le flou de cette mesure.
    fn bare(&self, i: usize, still: &Still, p: &Place) -> Option<Vec<(f32, f32, Rgb, f32)>> {
        let si = self.track.stands[i]?;
        let s = &self.shade;
        let r = s.cell * 0.25;
        // Le sol sans ombre, vu par quelques autres images, proches et lointaines.
        let keys: Vec<&Key> = self.keys.iter().filter(|k| k.ready && k.frame != i).collect();
        let near = keys.partition_point(|k| k.frame < i) as i32;
        let picks = [-15, -8, -4, -2, -1, 0, 1, 3, 7, 14].iter().filter_map(|d| keys.get(usize::try_from(near + d).ok()?));
        let others: Vec<_> = picks.filter_map(|k| Some((k, self.places[k.frame]?, self.track.stands[k.frame]?.ground.back().after(&si.ground)))).collect();
        let mut pts = Vec::new();
        let stride = 1 + (s.w * s.h / 9000);
        for n in (0..s.v.len()).step_by(stride) {
            let (u, v) = s.node(n);
            let (x, y) = p.outside(u, v);
            if !self.open(i, x, y) {
                continue;
            }
            let (mut sum, mut all) = ([0.0f32; 3], 0.0f32);
            for (k, pk, way) in &others {
                let (a, b) = way.map(x as f64, y as f64);
                let (a, b) = (a as f32, b as f32);
                if !self.open(k.frame, a, b) {
                    continue;
                }
                let (c, slack) = taste(&k.still, a, b, r * pk.k);
                let q = pk.inside(a, b);
                let l = s.look(q.0, q.1);
                if k.weak && l[1] < -0.02 {
                    continue;
                }
                // Un endroit clair en dit plus long qu'un endroit rendu à la lumière.
                let w = (0.05 / slack).powi(2) * (0.6 + 2.0 * l[1]).exp().min(1.0);
                (0..3).for_each(|m| sum[m] += w * (c[m] - l[m]));
                all += w;
            }
            if all > 0.0 {
                let (c, slack) = taste(still, x, y, r * p.k);
                pts.push((x, y, [0, 1, 2].map(|m| c[m] - sum[m] / all), slack));
            }
        }
        Some(pts)
    }

    /// Ce qu'il y a de l'ombre sur cette image, à cette place : 1 quand elle y est entière, 0 quand on ne la voit pas.
    fn force(&self, i: usize, still: &Still, p: &Place) -> f32 {
        let Some(pts) = self.bare(i, still, p).filter(|v| v.len() >= 60) else { return self.forces[i] };
        let (mut force, mut base) = (1.0f64, [0.0f64; 3]);
        for _ in 0..6 {
            // Une force, et un éclairage d'ensemble pour chaque couleur.
            let (mut ll, mut ld) = (1e-6f64, 0.0f64);
            let (mut n, mut sl, mut sd) = ([1e-9f64; 3], [0.0f64; 3], [0.0f64; 3]);
            let mut rows = Vec::with_capacity(pts.len());
            for (x, y, d, slack) in &pts {
                let (u, v) = p.inside(*x, *y);
                let l = self.shade.look(u, v);
                for c in 0..3 {
                    let (l, d) = (l[c] as f64, d[c] as f64);
                    let off = d - force * l - base[c];
                    let w = 1.0 / ((slack * slack) as f64 + off * off * 0.5);
                    (n[c], sl[c], sd[c]) = (n[c] + w, sl[c] + w * l, sd[c] + w * d);
                    rows.push((c, l, d, w));
                }
            }
            for (c, l, d, w) in rows {
                let l0 = l - sl[c] / n[c];
                ll += w * l0 * l0;
                ld += w * l0 * (d - sd[c] / n[c]);
            }
            force = (ld / ll).clamp(0.0, 1.5);
            base = std::array::from_fn(|c| (sd[c] - force * sl[c]) / n[c]);
        }
        force as f32
    }

    /// La meilleure place parmi celles-ci, ou tout autour.
    fn seek(&self, pts: &[(f32, f32, Rgb, f32)], guesses: &[Place], wide: bool) -> Place {
        let size = self.track.blob.across();
        let some: Vec<_> = pts.iter().step_by(1 + pts.len() / 700).collect();
        let score = |p: &Place| {
            let off: Vec<(Rgb, f32)> = some.iter().map(|(x, y, d, slack)| {
                let (u, v) = p.inside(*x, *y);
                let l = self.shade.look(u, v);
                (std::array::from_fn(|c| d[c] - l[c]), *slack)
            }).collect();
            // La lumière de toute l'image a pu changer entre-temps.
            let mut mid: Vec<f32> = off.iter().map(|o| o.0[1]).collect();
            let half = mid.len() / 2;
            let g = *mid.select_nth_unstable_by(half, f32::total_cmp).1;
            off.iter().map(|(o, slack)| o.iter().map(|o| { let e = ((o - g) / slack).powi(2); e / (e + 6.0) }).sum::<f32>()).sum::<f32>() / off.len() as f32
        };
        let first = guesses[0];
        let far = |p: &Place| ((p.x - first.x).hypot(p.y - first.y) / (size * first.k)).powi(2) * 0.1;
        let mut best = (f32::MAX, first);
        for g in guesses {
            for n in if wide { 0..11 * 11 } else { 60..61 } {
                let step = size * g.k * 0.06;
                let q = Place { x: g.x + (n % 11 - 5) as f32 * step, y: g.y + (n / 11 - 5) as f32 * step, ..*g };
                let e = score(&q) + far(&q);
                if e < best.0 {
                    best = (e, q);
                }
            }
        }
        for (step, grow) in [(0.03, 1.12), (0.03, 1.06), (0.015, 1.03)] {
            let c = best.1;
            for n in 0..27 {
                let k = c.k * [1.0 / grow, 1.0, grow][n as usize / 9];
                let q = Place { x: c.x + (n % 3 - 1) as f32 * step * size * c.k, y: c.y + (n / 3 % 3 - 1) as f32 * step * size * c.k, k, ..c };
                let e = score(&q) + far(&q);
                if e < best.0 {
                    best = (e, q);
                }
            }
        }
        best.1
    }

    /// Recale l'ombre sur ces images.
    fn settle_all(&mut self, frames: &[usize], wide: bool) {
        self.settle_from(frames, wide, &[]);
    }

    /// De même, en essayant aussi ces places-là.
    fn settle_from(&mut self, frames: &[usize], wide: bool, also: &[(usize, Place)]) {
        let next = AtomicUsize::new(0);
        let me = &*self;
        let done: Vec<Vec<(usize, Option<Place>)>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads())
                .map(|_| {
                    s.spawn(|| {
                        let mut out = Vec::new();
                        while let Some(i) = frames.get(next.fetch_add(1, Relaxed)) {
                            let still = me.keys.iter().find(|k| k.frame == *i).map(|k| k.still.clone()).or_else(|| me.film.still(*i).map(Arc::new));
                            if let Some(still) = still {
                                // Une image mal placée peut se rattraper d'après ses voisines.
                                let beside = |j: Option<usize>| -> Option<Place> {
                                    me.places[j?]
                                };
                                let at = me.keys.partition_point(|k| k.frame < *i);
                                let near = [at.checked_sub(1), Some(at + 1)].map(|k| beside(k.and_then(|k| me.keys.get(k)).map(|k| k.frame)));
                                let guesses: Vec<Place> = me.places[*i].into_iter().chain(near.into_iter().flatten().filter(|_| wide)).chain(also.iter().filter(|a| a.0 == *i).map(|a| a.1)).collect();
                                out.push((*i, me.settle(*i, &still, &guesses, wide).map(|p| me.track.hold(*i, p, 1.0))));
                            }
                        }
                        out
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        done.into_iter().flatten().for_each(|(i, p)| self.places[i] = p);
    }

    /// Endroits de la tache qui changent vraiment le décor : un trait large en prend aussi qui n'y sont pour rien.
    fn core(&self) -> Vec<(f32, f32)> {
        let size = self.track.blob.across();
        let force = |n: usize| self.shade.v[n].iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let inside: Vec<usize> = (0..self.shade.v.len()).filter(|n| { let (u, v) = self.shade.node(*n); self.track.blob.depth(&CENTER, u, v) < -0.04 * size }).collect();
        let mut all: Vec<f32> = inside.iter().map(|n| force(*n)).collect();
        if all.is_empty() {
            return Vec::new();
        }
        let top = all.len() * 9 / 10;
        let least = *all.select_nth_unstable_by(top, f32::total_cmp).1 * 0.4;
        inside.into_iter().filter(|n| force(*n) >= least).map(|n| self.shade.node(n)).collect()
    }

    /// Ce qui contredit l'idée d'une ombre, et ce qui contredit celle d'un objet opaque qui garde son aspect et se
    /// trouve à ces places-là.
    pub fn trial(&self, thing_at: &[Option<Place>]) -> (f32, f32) {
        let r = self.shade.cell * 0.25;
        let core = self.core();
        let (mut shade, mut thing, mut all) = (0.0f64, 0.0f64, 1e-6f64);
        let score = |d: Rgb, slack: f32| -> f64 { let e = ((d[0].abs() + d[1].abs() + d[2].abs()) / (3.0 * slack)).powi(2); (e / (1.0 + e)) as f64 };
        for (n, a) in self.keys.iter().enumerate() {
            for b in [3, 9, 17].iter().filter_map(|g| self.keys.get(n + g)) {
                let (Some(pa), Some(pb), Some(sa), Some(sb)) = (self.places[a.frame], self.places[b.frame], self.track.stands[a.frame], self.track.stands[b.frame]) else { continue };
                let (Some(ta), Some(tb)) = (thing_at[a.frame], thing_at[b.frame]) else { continue };
                let way = sb.ground.back().after(&sa.ground);
                for (u, v) in &core {
                    let (x, y) = pa.outside(*u, *v);
                    let (g, h) = way.map(x as f64, y as f64);
                    let (g, h) = (g as f32, h as f32);
                    let (u2, v2) = ta.inside(x, y);
                    let (x2, y2) = tb.outside(u2, v2);
                    if !self.open(a.frame, x, y) || !self.open(b.frame, x2, y2) || !self.open(b.frame, g, h) {
                        continue;
                    }
                    let ((ca, na), (cg, ng), (cs, ns)) = (taste(&a.still, x, y, r * pa.k), taste(&b.still, g, h, r * pb.k), taste(&b.still, x2, y2, r * tb.k));
                    let (la, q) = (self.shade.look(*u, *v), pb.inside(g, h));
                    let lg = self.shade.look(q.0, q.1);
                    shade += score(std::array::from_fn(|c| ca[c] - la[c] - cg[c] + lg[c]), na + ng);
                    thing += score(std::array::from_fn(|c| ca[c] - cs[c]), na + ns);
                    all += 1.0;
                }
            }
        }
        ((shade / all) as f32, (thing / all) as f32)
    }

    /// À quel point ce qu'on voit à travers la tache suit le décor qui passe dessous : 1 pour une ombre, 0 pour un
    /// objet opaque.
    pub fn glass(&self) -> f32 {
        let r = self.shade.cell * 0.25;
        let core = self.core();
        // Pour chaque endroit : somme des poids, de x, de y, de xx, de xy.
        let mut sums = vec![[0.0f64; 5]; core.len()];
        for (n, a) in self.keys.iter().enumerate() {
            for b in [n.checked_sub(9), n.checked_sub(4), Some(n + 4), Some(n + 9)].into_iter().flatten().filter_map(|g| self.keys.get(g)) {
                let (Some(pa), Some(pb), Some(sa), Some(sb)) = (self.places[a.frame], self.places[b.frame], self.track.stands[a.frame], self.track.stands[b.frame]) else { continue };
                let way = sb.ground.back().after(&sa.ground);
                for ((u, v), s) in core.iter().zip(&mut sums) {
                    let (x, y) = pa.outside(*u, *v);
                    let (g, h) = way.map(x as f64, y as f64);
                    let (g, h) = (g as f32, h as f32);
                    if !self.open(a.frame, x, y) || !self.open(b.frame, g, h) {
                        continue;
                    }
                    let ((ca, na), (cg, ng)) = (taste(&a.still, x, y, r * pa.k), taste(&b.still, g, h, r * pb.k));
                    let q = pb.inside(g, h);
                    let (x, y) = ((cg[1] - self.shade.look(q.0, q.1)[1]) as f64, ca[1] as f64);
                    let w = 1.0 / ((na + ng) as f64).powi(2).max(1e-4);
                    [w, w * x, w * y, w * x * x, w * x * y].iter().zip(s).for_each(|(v, s)| *s += v);
                }
            }
        }
        let (mut xx, mut xy) = (0.0, 0.0);
        for [w, x, y, x2, x_y] in sums {
            if w > 0.0 {
                xx += x2 - x * x / w;
                xy += x_y - x * y / w;
            }
        }
        (xy / xx.max(1e-9)) as f32
    }

    /// Place l'ombre sur l'image suivante, d'après celles où elle l'est déjà.
    fn step(&mut self, order: &[usize], n: usize) {
        let frame = |k: &usize| self.keys[*k].frame;
        let i = frame(&order[n]);
        // Là où le suivi la voyait, corrigé de ce dont il se trompait à côté.
        let Some(seen) = self.track.stands[i].map(|s| s.at) else { return };
        let beside = order[..n].iter().map(frame).min_by_key(|f| f.abs_diff(i));
        let fix = beside.and_then(|f| Some((self.places[f]?, self.track.stands[f]?.at)));
        let guess = fix.map_or(seen, |(p, s)| Place { x: seen.x + p.x - s.x, y: seen.y + p.y - s.y, k: seen.k * p.k / s.k, turn: p.turn });
        let calm = fix.map_or(seen, |(p, _)| p);
        let still = self.keys[order[n]].still.clone();
        self.places[i] = self.settle(i, &still, &[guess, seen, calm], true).map(|p| self.track.hold(i, p, 1.0));
        if self.sure {
            self.keys[order[n]].weak = self.places[i].is_some_and(|p| self.force(i, &still, &p) < WEAK);
        }
        self.keys[order[n]].ready = true;
    }

    /// Images étudiées, de la plus proche à la plus éloignée de celle d'où l'on part.
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.keys.len()).collect();
        order.sort_by_key(|k| (!self.known.contains(&self.keys[*k].frame), self.keys[*k].frame.abs_diff(self.at)));
        order
    }

    /// Trouve l'ombre à partir de l'image peinte. Faux si l'on a abandonné.
    pub fn run(&mut self) -> bool {
        let at = self.at;
        let frames: Vec<usize> = self.keys.iter().map(|k| k.frame).collect();
        // On part de l'image peinte et de ses voisines, puis on avance des deux côtés : chaque image se place d'après
        // celles qui le sont déjà, et en apprend un peu plus sur l'ombre.
        let order = self.order();
        // On ne sait pas encore à quel point elle est sombre : on essaie, et on garde ce qui se contredit le moins.
        let first = order.len().min(9);
        let mut best: Option<(f32, Vec<Option<Place>>, Shade)> = None;
        let old = self.places.clone();
        for guess in [-0.25, -0.5, -0.9] {
            self.places.clone_from(&old);
            self.keys.iter_mut().for_each(|k| k.ready = k.frame == at);
            self.flat([guess; 3]);
            for n in 1..first {
                self.step(&order, n);
            }
            let links = self.links();
            let tone = self.tone(&links, guess);
            self.flat(tone);
            let doubt = self.doubt(&links);
            if best.as_ref().is_none_or(|b| doubt < b.0) {
                best = Some((doubt, self.places.clone(), self.shade.clone()));
            }
            if !(self.go)() {
                return false;
            }
        }
        if let Some(b) = best {
            (self.places, self.shade) = (b.1, b.2);
        }
        let near: Vec<usize> = order[1..first].iter().map(|k| frames[*k]).collect();
        self.settle_all(&near, true);
        self.walk(first)
    }

    /// Continue à partir de ce que le passage d'avant savait déjà. Faux si l'on a abandonné.
    pub fn run_on(&mut self) -> bool {
        let known = self.known.clone();
        self.keys.iter_mut().for_each(|k| k.ready = known.contains(&k.frame));
        let first = self.keys.iter().filter(|k| k.ready).count();
        self.walk(first)
    }

    /// Avance d'image en image, les `first` plus proches étant déjà placées, puis affine le tout.
    fn walk(&mut self, first: usize) -> bool {
        let order = self.order();
        for n in first..order.len() {
            if n % 3 == 2 {
                let links = self.links();
                self.solve(&links, 12.0);
                if !(self.go)() {
                    return false;
                }
            }
            self.step(&order, n);
        }
        // Maintenant qu'on la connaît, on refait le chemin : ce qui s'était égaré en route retrouve sa place.
        let links = self.links();
        self.solve(&links, 12.0);
        self.sure = true;
        let known = self.known.clone();
        self.keys.iter_mut().for_each(|k| k.ready = known.contains(&k.frame));
        for n in self.keys.iter().filter(|k| k.ready).count()..order.len() {
            self.step(&order, n);
        }
        let frames: Vec<usize> = self.keys.iter().map(|k| k.frame).collect();
        // Seule, l'image peinte peut bouger avec les autres ; tout un passage déjà placé reste où il est.
        let loose: Vec<usize> = frames.iter().copied().filter(|f| known.len() == 1 || !known.contains(f)).collect();
        for soft in [12.0, 6.0] {
            let links = self.links();
            self.solve(&links, soft);
            self.settle_all(&loose, true);
            if !(self.go)() {
                return false;
            }
        }
        // Puis tout, finement.
        let (fine, free) = Self::grid(self.track, FINE);
        let v = (0..fine.v.len()).map(|n| fine.node(n)).map(|(x, y)| self.shade.look(x, y)).collect();
        (self.shade, self.free) = (Shade { v, ..fine }, free);
        for _ in 0..2 {
            let links = self.links();
            self.solve(&links, 3.0);
            self.settle_all(&loose, false);
            if !(self.go)() {
                return false;
            }
        }
        let links = self.links();
        self.solve(&links, 2.0);
        for (a, b) in frames.iter().zip(&frames[1..]) {
            for i in (a + 1..*b).filter(|i| !known.contains(i)) {
                let fix = |f: usize| Some((self.places[f]?, self.track.stands[f]?.at));
                let (Some(seen), Some((p, s)), Some((q, t))) = (self.track.stands[i].map(|s| s.at), fix(*a), fix(*b)) else { continue };
                let u = (i - a) as f32 / (b - a) as f32;
                let mix = |a: f32, b: f32| a + (b - a) * u;
                self.places[i] = Some(Place { x: seen.x + mix(p.x - s.x, q.x - t.x), y: seen.y + mix(p.y - s.y, q.y - t.y), k: seen.k * mix(p.k / s.k, q.k / t.k), turn: mix(p.turn, q.turn) });
            }
        }
        let all: Vec<usize> = self.span.clone().filter(|i| self.places[*i].is_some() && (known.len() == 1 || !known.contains(i))).collect();
        for some in all.chunks(32) {
            self.settle_all(some, false);
            if !(self.go)() {
                return false;
            }
        }
        // Une place fausse sur une seule image se verrait comme un éclair.
        for _ in 0..3 {
            let odd: Vec<(usize, Place)> = strays(&self.places, self.track.blob.across()).into_iter().filter(|(i, _)| all.binary_search(i).is_ok()).collect();
            let frames: Vec<usize> = odd.iter().map(|o| o.0).collect();
            self.settle_from(&frames, false, &odd);
            if !(self.go)() {
                return false;
            }
        }
        self.weigh(&all);
        (self.go)()
    }

    /// Mesure ce qu'il y a de l'ombre sur chacune de ces images.
    fn weigh(&mut self, frames: &[usize]) {
        let next = AtomicUsize::new(0);
        let me = &*self;
        let done: Vec<(usize, f32)> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads())
                .map(|_| {
                    s.spawn(|| {
                        let mut out = Vec::new();
                        while let Some(i) = frames.get(next.fetch_add(1, Relaxed)).filter(|_| (me.go)()) {
                            if let (Some(p), Some(still)) = (me.places[*i], me.film.still(*i)) {
                                out.push((*i, me.force(*i, &still, &p)));
                            }
                        }
                        out
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
        });
        done.into_iter().for_each(|(i, f)| self.forces[i] = f);
    }
}

/// Ce qu'il faut rendre de lumière sur chaque image, sans sursaut d'une image à l'autre. Presque rien : rien.
pub fn calm(forces: &[f32]) -> Vec<f32> {
    let near = |i: usize, r: usize, v: &[f32]| v[i.saturating_sub(r)..(i + r + 1).min(v.len())].to_vec();
    let mid: Vec<f32> = (0..forces.len()).map(|i| { let mut v = near(i, 2, forces); let half = v.len() / 2; *v.select_nth_unstable_by(half, f32::total_cmp).1 }).collect();
    (0..mid.len()).map(|i| { let v = near(i, 1, &mid); v.iter().sum::<f32>() / v.len() as f32 }).map(|f| if (0.93..1.07).contains(&f) { 1.0 } else { f.min(1.2) * ((f - 0.08) / 0.12).clamp(0.0, 1.0) }).collect()
}

/// Gradient conjugué sur les cases libres, chaque comparaison comptant d'autant moins qu'elle est contredite.
fn relax(x: &mut [f32], links: &[Vec<Link>], c: usize, free: &[Option<f32>], w: usize, h: usize, soft: f32) {
    let far = |l: &Link, x: &[f32]| {
        if l.q == u32::MAX {
            return 0.0;
        }
        let q = l.q as usize;
        (x[q] * (1.0 - l.a) + x[q + 1] * l.a) * (1.0 - l.b) + (x[q + w] * (1.0 - l.a) + x[q + w + 1] * l.a) * l.b
    };
    let weights: Vec<Vec<f32>> = links.iter().map(|links| links.iter().map(|l| {
        let e = (x[l.p as usize] - far(l, x) - l.d[c]) / (l.slack * 2.0);
        (0.05 / l.slack).powi(2).min(4.0) / (1.0 + e * e)
    }).collect()).collect();
    // Produit par la matrice des équations ; `rhs` ajoute ce qu'elles disent.
    let apply = |v: &[f32], rhs: bool| -> Vec<f32> {
        let mut out = vec![0.0f32; v.len()];
        for (links, weights) in links.iter().zip(&weights) {
            for (l, k) in links.iter().zip(weights) {
                let e = k * if rhs { l.d[c] } else { v[l.p as usize] - far(l, v) };
                out[l.p as usize] += e;
                if l.q != u32::MAX {
                    let q = l.q as usize;
                    out[q] -= e * (1.0 - l.a) * (1.0 - l.b);
                    out[q + 1] -= e * l.a * (1.0 - l.b);
                    out[q + w] -= e * (1.0 - l.a) * l.b;
                    out[q + w + 1] -= e * l.a * l.b;
                }
            }
        }
        if !rhs {
            for n in 0..v.len() {
                if n % w + 1 < w {
                    let d = (v[n] - v[n + 1]) * soft;
                    out[n] += d;
                    out[n + 1] -= d;
                }
                if n / w + 1 < h {
                    let d = (v[n] - v[n + w]) * soft;
                    out[n] += d;
                    out[n + w] -= d;
                }
                out[n] += v[n] * free[n].unwrap_or(0.0);
            }
        }
        out.iter_mut().zip(free).filter(|(_, f)| f.is_none()).for_each(|(o, _)| *o = 0.0);
        out
    };
    x.iter_mut().zip(free).filter(|(_, f)| f.is_none()).for_each(|(o, _)| *o = 0.0);
    let ax = apply(x, false);
    let mut r: Vec<f32> = apply(x, true).iter().zip(&ax).map(|(b, a)| b - a).collect();
    let mut p = r.clone();
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| *a as f64 * *b as f64).sum::<f64>();
    let mut rr = dot(&r, &r);
    let stop = rr * 1e-6;
    for _ in 0..40 {
        if rr <= stop || rr < 1e-9 {
            break;
        }
        let ap = apply(&p, false);
        let k = (rr / dot(&p, &ap).max(1e-12)) as f32;
        x.iter_mut().zip(&p).for_each(|(x, p)| *x += k * p);
        r.iter_mut().zip(&ap).for_each(|(r, a)| *r -= k * a);
        let next = dot(&r, &r);
        let k = (next / rr) as f32;
        rr = next;
        p.iter_mut().zip(&r).for_each(|(p, r)| *p = r + k * *p);
    }
}

/// Résout cinq équations à cinq inconnues.
fn gauss(mut m: [[f64; 5]; 5], mut v: [f64; 5]) -> Option<[f64; 5]> {
    for i in 0..5 {
        let best = (i..5).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, best);
        v.swap(i, best);
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for j in 0..5 {
            if j != i {
                let k = m[j][i] / m[i][i];
                (i..5).for_each(|c| m[j][c] -= k * m[i][c]);
                v[j] -= k * v[i];
            }
        }
    }
    Some(std::array::from_fn(|i| v[i] / m[i][i]))
}
