//! Le grain d'une vidéo, retiré sans la lisser. Chaque morceau d'image est retrouvé dans les images voisines : un vrai
//! détail y est aussi, le grain change à chaque fois. Ce qui en reste est mesuré, puis retiré fréquence par fréquence.

use super::decode::{Data, Planes};
use crate::Within;
use crate::neat::Neat;
use std::sync::Arc;

/// Images voisines consultées, de chaque côté.
pub const REACH: usize = 3;
/// Toutes les valeurs sont sur 12 bits.
const BITS: u32 = 12;
const TOP: i16 = 4095;
/// Côté des morceaux cherchés, à pleine taille.
const CELL: usize = 16;
const N: usize = 8;
const HOP: usize = N / 2;
/// Tranches de clarté où le grain est mesuré à part : il est plus fort dans les ombres.
const TONES: usize = 8;
/// Grain en dessous duquel il n'y a rien à retirer.
const LEAST: f32 = 1.5;
/// Force d'un contour franc, au carré : déjà net, il n'est pas accentué, et n'a donc pas de liseré.
const EDGE: f32 = 700.0 * 700.0;

struct Layer {
    w: usize,
    h: usize,
    v: Vec<i16>,
}

/// Une image prête à être comparée : clarté, couleurs, et la clarté réduite de moitié en moitié.
pub struct Ready {
    all: [Layer; 3],
    small: Vec<Layer>,
    sub: (u32, u32),
}

impl Layer {
    fn half(&self) -> Layer {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            let (a, b) = (&self.v[y * 2 * self.w..][..w * 2], &self.v[(y * 2 + 1) * self.w..][..w * 2]);
            v.extend(a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0).map(|(a, b)| (a[0] + a[1] + b[0] + b[1] + 2) >> 2));
        }
        Layer { w, h, v }
    }

    fn at(&self, x: isize, y: isize) -> i16 {
        self.v[y.within(0, self.h as isize - 1) as usize * self.w + x.within(0, self.w as isize - 1) as usize]
    }

    /// Le carré `S` x `S` dont le coin est là, bords prolongés.
    fn tile<const S: usize>(&self, x: isize, y: isize) -> [[i16; S]; S] {
        let mut out = [[0; S]; S];
        if x >= 0 && y >= 0 && x as usize + S <= self.w && y as usize + S <= self.h {
            for (j, o) in out.iter_mut().enumerate() {
                o.copy_from_slice(&self.v[(y as usize + j) * self.w + x as usize..][..S]);
            }
        } else {
            for (j, o) in out.iter_mut().enumerate() {
                *o = std::array::from_fn(|i| self.at(x + i as isize, y + j as isize));
            }
        }
        out
    }
}

fn gap<const S: usize>(a: &[[i16; S]; S], b: &[[i16; S]; S]) -> i32 {
    a.iter().zip(b).map(|(a, b)| a.iter().zip(b).map(|(a, b)| (*a - *b).unsigned_abs() as i32).sum::<i32>()).sum()
}

impl Ready {
    /// Réduite de moitié `shrink` fois.
    pub fn new(p: &Planes, shrink: u32) -> Ready {
        fn one<T: Copy + Into<u32>>(src: &[T], (w, h): (usize, usize), (nw, nh): (usize, usize), bits: u32, shrink: u32) -> Layer {
            let k = 1usize << shrink;
            let up = |v: u32, more: u32| (((v << (16 - bits)) + ((1 << (3 + more)) >> 1)) >> (4 + more)).min(TOP as u32) as i16;
            let mut v = Vec::with_capacity(nw * nh);
            for y in 0..nh {
                if shrink == 0 {
                    v.extend(src[y * w..][..nw].iter().map(|v| up((*v).into(), 0)));
                    continue;
                }
                let line = |j: usize| &src[(y * k + j).min(h - 1) * w..][..w];
                let sum = |x: usize| {
                    let one = |j: usize| line(j).get(x * k..(x + 1) * k).map(|l| l.iter().map(|v| (*v).into()).sum::<u32>());
                    let edge = |j: usize| (0..k).map(|i| line(j)[(x * k + i).min(w - 1)].into()).sum::<u32>();
                    (0..k).map(|j| one(j).unwrap_or_else(|| edge(j))).sum::<u32>()
                };
                v.extend((0..nw).map(|x| up(sum(x), 2 * shrink)));
            }
            Layer { w: nw, h: nh, v }
        }
        let (cw, ch) = (p.w.div_ceil(1 << p.sub.0), p.h.div_ceil(1 << p.sub.1));
        let small = ((p.w >> shrink).max(1), (p.h >> shrink).max(1));
        let tint = (small.0.div_ceil(1 << p.sub.0), small.1.div_ceil(1 << p.sub.1));
        let size = |i: usize| if i == 0 { ((p.w, p.h), small) } else { ((cw, ch), tint) };
        let all = std::array::from_fn(|i| {
            let (from, to) = size(i);
            match &p.data {
                Data::B8(d) => one(&d[i], from, to, p.bits, shrink),
                Data::B16(d) => one(&d[i], from, to, p.bits, shrink),
            }
        });
        Ready::of(all, p.sub)
    }

    fn of(all: [Layer; 3], sub: (u32, u32)) -> Ready {
        let mut small = vec![all[0].half()];
        while let Some(l) = small.last().filter(|l| l.w.min(l.h) >= 48) {
            small.push(l.half());
        }
        Ready { all, small, sub }
    }
}

/// Où se trouve, dans `b`, chaque carré de `a`, en pixels.
fn follow(a: &Ready, b: &Ready) -> Vec<[f32; 2]> {
    if a.small[0].w.min(a.small[0].h) < N {
        // Trop petite pour y suivre quoi que ce soit.
        return vec![[0.0; 2]; a.all[0].w.div_ceil(CELL) * a.all[0].h.div_ceil(CELL)];
    }
    let mut found: (usize, usize, Vec<[i32; 2]>) = (0, 0, Vec::new());
    for (a, b) in a.small.iter().zip(&b.small).rev() {
        let (gw, gh) = (a.w.div_ceil(N), a.h.div_ceil(N));
        let mut now: Vec<[i32; 2]> = Vec::with_capacity(gw * gh);
        for i in 0..gw * gh {
            let (gx, gy) = (i % gw, i / gw);
            let (x, y) = ((gx * N) as isize, (gy * N) as isize);
            let t = a.tile::<N>(x, y);
            // Une réponse sans raison de s'écarter de ses voisines reste avec elles.
            let near = |dx: isize, dy: isize| {
                let (px, py) = ((gx / 2) as isize + dx, (gy / 2) as isize + dy);
                let there = px >= 0 && py >= 0 && (px as usize) < found.0 && (py as usize) < found.1;
                there.then(|| found.2[py as usize * found.0 + px as usize].map(|v| v * 2))
            };
            let base = near(0, 0).unwrap_or([0, 0]);
            let cost = |u: [i32; 2]| {
                let far = (u[0] - base[0]).abs() + (u[1] - base[1]).abs();
                gap(&t, &b.tile::<N>(x + u[0] as isize, y + u[1] as isize)) + far.min(8) * 48
            };
            let mut best = (cost(base), base);
            let test = |u: [i32; 2], best: &mut (i32, [i32; 2])| {
                let c = cost(u);
                if c < best.0 {
                    *best = (c, u);
                }
            };
            if found.0 == 0 {
                (-5..=5).for_each(|v| (-5..=5).for_each(|u| test([u, v], &mut best)));
            }
            let side = if gx % 2 == 0 { -1 } else { 1 };
            let up = if gy % 2 == 0 { -1 } else { 1 };
            let around = [near(side, 0), near(0, up), (gx > 0).then(|| now[i - 1]), (gy > 0).then(|| now[i - gw]), Some([0, 0])];
            around.into_iter().flatten().for_each(|u| test(u, &mut best));
            for _ in 0..4 {
                let from = best.1;
                for s in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                    test([from[0] + s[0], from[1] + s[1]], &mut best);
                }
                if best.1 == from {
                    break;
                }
            }
            now.push(best.1);
        }
        found = (gw, gh, now);
    }
    let (a, b) = (&a.all[0], &b.all[0]);
    let (gw, gh) = (a.w.div_ceil(CELL), a.h.div_ceil(CELL));
    let one = |i: usize| {
        let (gx, gy) = (i % gw, i / gw);
        let (x, y) = ((gx * CELL) as isize, (gy * CELL) as isize);
        let v = found.2[gy.min(found.1 - 1) * found.0 + gx.min(found.0 - 1)].map(|v| v * 2);
        let t = a.tile::<CELL>(x, y);
        let cost = |u: [i32; 2]| gap(&t, &b.tile::<CELL>(x + u[0] as isize, y + u[1] as isize));
        let mut best = (cost(v), v);
        for _ in 0..3 {
            let from = best.1;
            for s in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                let u = [from[0] + s[0], from[1] + s[1]];
                let c = cost(u);
                if c < best.0 {
                    best = (c, u);
                }
            }
            if best.1 == from {
                break;
            }
        }
        // Entre deux pixels : là où la courbe des écarts a son creux.
        let dip = |l: i32, m: i32, r: i32| {
            let k = l.max(r) - m;
            if k <= 0 { 0.0 } else { ((l - r) as f32 / (2 * k) as f32).within(-0.5, 0.5) }
        };
        let [u, v] = best.1;
        [u as f32 + dip(cost([u - 1, v]), best.0, cost([u + 1, v])), v as f32 + dip(cost([u, v - 1]), best.0, cost([u, v + 1]))]
    };
    (0..gw * gh).map(one).collect()
}

/// Poids des quatre pixels autour d'un point, au seizième près.
fn taps(t: f32) -> [f32; 4] {
    let (a, b) = (t * t, t * t * t);
    [(-t + 2.0 * a - b) / 2.0, (2.0 - 5.0 * a + 3.0 * b) / 2.0, (t + 4.0 * a - 3.0 * b) / 2.0, (b - a) / 2.0]
}

/// `b` remise sur `a`, les lignes `rows` : chaque carré est pris là où il a été retrouvé.
fn moved(b: &Layer, to: &[[f32; 2]], sub: (u32, u32), rows: std::ops::Range<usize>, out: &mut [i16]) {
    const S: usize = 16;
    let (cw, ch) = (CELL >> sub.0, CELL >> sub.1);
    let gw = b.w.div_ceil(cw);
    let gh = to.len() / gw.max(1);
    for gy in rows.start / ch..rows.end.div_ceil(ch) {
        for gx in 0..gw {
            let u = to[gy.min(gh - 1) * gw + gx];
            let u = [u[0] / (1 << sub.0) as f32, u[1] / (1 << sub.1) as f32];
            let u = u.map(|v| (v * 8.0).round() / 8.0);
            let (fx, fy) = (u[0].floor(), u[1].floor());
            let (tx, ty) = (u[0] - fx, u[1] - fy);
            let (x, y) = (gx * cw, gy * ch);
            let t = b.tile::<{ S + 3 }>(x as isize + fx as isize - 1, y as isize + fy as isize - 1);
            let wide = cw.min(b.w - x);
            let lines = y.max(rows.start)..(y + ch).min(rows.end);
            if tx == 0.0 && ty == 0.0 {
                for l in lines {
                    out[(l - rows.start) * b.w + x..][..wide].copy_from_slice(&t[l - y + 1][1..1 + wide]);
                }
                continue;
            }
            let (kx, ky) = (taps(tx), taps(ty));
            let mut mid = [[0f32; S]; S + 3];
            for (m, t) in mid.iter_mut().zip(&t).take(ch + 3) {
                *m = std::array::from_fn(|i| t[i] as f32 * kx[0] + t[i + 1] as f32 * kx[1] + t[i + 2] as f32 * kx[2] + t[i + 3] as f32 * kx[3]);
            }
            for l in lines {
                let j = l - y;
                let line: [f32; S] = std::array::from_fn(|i| mid[j][i] * ky[0] + mid[j + 1][i] * ky[1] + mid[j + 2][i] * ky[2] + mid[j + 3][i] * ky[3]);
                let o = &mut out[(l - rows.start) * b.w + x..][..wide];
                o.iter_mut().zip(line).for_each(|(o, v)| *o = (v + 0.5) as i16);
            }
        }
    }
}

// ---------------------------------------------------------------- fréquences

type Block = [[f32; N]; N];

/// Transformée en cosinus : `BASE[k][x]`.
static BASE: std::sync::LazyLock<Block> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|k| {
        let s = if k == 0 { (1.0 / N as f64).sqrt() } else { (2.0 / N as f64).sqrt() };
        std::array::from_fn(|x| (s * (std::f64::consts::PI * (2 * x + 1) as f64 * k as f64 / (2 * N) as f64).cos()) as f32)
    })
});

fn flip(a: &Block) -> Block {
    std::array::from_fn(|y| std::array::from_fn(|x| a[x][y]))
}

/// Une passe sur les colonnes, puis l'autre sens.
fn pass(b: &Block, a: &Block, back: bool) -> Block {
    // Les fréquences paires ne voient que les sommes des lignes opposées, les impaires leurs différences.
    let mut out = [[0f32; N]; N];
    if back {
        let mut even = [[0f32; N]; N / 2];
        let mut odd = [[0f32; N]; N / 2];
        for x in 0..N / 2 {
            for k in 0..N / 2 {
                let (e, o) = (b[2 * k][x], b[2 * k + 1][x]);
                for i in 0..N {
                    even[x][i] += a[2 * k][i] * e;
                    odd[x][i] += a[2 * k + 1][i] * o;
                }
            }
        }
        for x in 0..N / 2 {
            out[x] = std::array::from_fn(|i| even[x][i] + odd[x][i]);
            out[N - 1 - x] = std::array::from_fn(|i| even[x][i] - odd[x][i]);
        }
    } else {
        let sum: [[f32; N]; N / 2] = std::array::from_fn(|x| std::array::from_fn(|i| a[x][i] + a[N - 1 - x][i]));
        let dif: [[f32; N]; N / 2] = std::array::from_fn(|x| std::array::from_fn(|i| a[x][i] - a[N - 1 - x][i]));
        for (k, o) in out.iter_mut().enumerate() {
            let s = if k % 2 == 0 { &sum } else { &dif };
            for x in 0..N / 2 {
                for i in 0..N {
                    o[i] += b[k][x] * s[x][i];
                }
            }
        }
    }
    out
}

fn dct(b: &Block, a: &Block) -> Block {
    pass(b, &flip(&pass(b, a, false)), false)
}

fn idct(b: &Block, a: &Block) -> Block {
    pass(b, &flip(&pass(b, a, true)), true)
}

/// Le grain d'une couche : sa force à chaque fréquence, et dans chaque tranche de clarté.
struct Grain {
    at: Block,
    tone: [f32; TONES],
}

fn tone(v: f32) -> (usize, f32) {
    let t = (v / (TOP as f32 + 1.0) * TONES as f32 - 0.5).within(0.0, TONES as f32 - 1.001);
    (t as usize, t.fract())
}

impl Grain {
    fn at(&self, light: f32) -> f32 {
        let (i, k) = tone(light);
        self.tone[i] + (self.tone[i + 1] - self.tone[i]) * k
    }

    /// Mesuré sur ce qui change d'une image à l'autre là où rien ne bouge ; à défaut, sur les endroits les plus unis.
    fn of(cur: &Layer, near: Option<&[i16]>, light: impl Fn(usize, usize) -> f32) -> Grain {
        let b = &*BASE;
        let step = ((cur.w * cur.h / (N * N * 4000)).max(1) as f32).sqrt().ceil() as usize * N;
        let read = |x: usize, y: usize, old: Option<&[i16]>| -> Block {
            std::array::from_fn(|j| {
                let a = &cur.v[(y + j) * cur.w + x..][..N];
                match old {
                    Some(o) => {
                        let o = &o[(y + j) * cur.w + x..][..N];
                        std::array::from_fn(|i| (a[i] - o[i]) as f32 * std::f32::consts::FRAC_1_SQRT_2)
                    }
                    None => std::array::from_fn(|i| a[i] as f32),
                }
            })
        };
        let gather = |old: Option<&[i16]>| {
            let mut all: Vec<(f32, f32, Block)> = Vec::new();
            for y in (0..cur.h.saturating_sub(N - 1)).step_by(step) {
                for x in (0..cur.w.saturating_sub(N - 1)).step_by(step) {
                    let l = light(x + N / 2, y + N / 2);
                    // Écrasé dans le noir ou le blanc, le grain ne se mesure plus. Recopié tel quel non plus.
                    let c = dct(b, &read(x, y, old));
                    let e = (c.iter().flatten().map(|v| v * v).sum::<f32>() - c[0][0] * c[0][0]) / (N * N - 1) as f32;
                    if (330.0..3500.0).contains(&l) && e > 0.4 {
                        all.push((e, l, c));
                    }
                }
            }
            all
        };
        let mut all = near.map(|o| gather(Some(o))).unwrap_or_default();
        let most = (cur.w / step) * (cur.h / step);
        // Part des carrés, des plus calmes, qui ne montrent sans doute que du grain.
        let mut share = 0.5;
        if all.len() * 8 < most.max(8) {
            (all, share) = (gather(None), 0.04);
        }
        if all.is_empty() {
            return Grain { at: [[0.0; N]; N], tone: [1.0; TONES] };
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let quiet = &all[..((all.len() as f32 * share) as usize).max(1)];
        let n = quiet.len() as f32;
        let mut at: Block = std::array::from_fn(|k| std::array::from_fn(|j| (quiet.iter().map(|q| q.2[k][j] * q.2[k][j]).sum::<f32>() / n).sqrt()));
        // La moyenne d'un carré change aussi avec l'éclairage : elle vaut ses voisines.
        at[0][0] = (at[0][1] + at[1][0]) / 2.0;
        let whole = quiet.iter().map(|q| q.0).sum::<f32>() / n;
        // Tranche par tranche, rapprochée de l'ensemble quand elle a peu de carrés.
        let one = |i: usize| {
            let mut own: Vec<f32> = all.iter().filter(|q| (q.1 / (TOP as f32 + 1.0) * TONES as f32) as usize == i).map(|q| q.0).collect();
            own.truncate((own.len() as f32 * share) as usize);
            (((own.iter().sum::<f32>() + whole * 12.0) / (own.len() as f32 + 12.0)) / whole).sqrt().within(0.4, 2.5)
        };
        let raw: [f32; TONES] = std::array::from_fn(one);
        let near = |i: usize| raw[i.saturating_sub(1)] + 2.0 * raw[i] + raw[(i + 1).min(TONES - 1)];
        Grain { at, tone: std::array::from_fn(|i| near(i) / 4.0) }
    }

    /// Écart moyen d'un pixel.
    fn sigma(&self) -> f32 {
        (self.at.iter().flatten().map(|v| v * v).sum::<f32>() / (N * N) as f32).sqrt()
    }
}

/// Fils à prendre pour une image.
pub fn share() -> usize {
    super::threads()
}

/// Coupe `h` lignes en bandes, une par fil, et rend ce que chacune a fait.
fn bands<T: Send>(h: usize, threads: usize, f: impl Fn(std::ops::Range<usize>) -> T + Sync) -> Vec<T> {
    let step = h.div_ceil(threads.max(1)).next_multiple_of(CELL).max(CELL);
    let cuts: Vec<_> = (0..h).step_by(step).map(|y| y..(y + step).min(h)).collect();
    if cuts.len() == 1 {
        return cuts.into_iter().map(f).collect();
    }
    std::thread::scope(|s| {
        let f = &f;
        let all: Vec<_> = cuts.into_iter().map(|r| s.spawn(move || f(r))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    })
}

/// L'image du milieu sans son grain. `near` : ses voisines, dans l'ordre.
pub fn clean(cur: &Ready, near: &[Arc<Ready>], set: &Neat, threads: usize) -> Planes {
    let flows: Vec<Vec<[f32; 2]>> = std::thread::scope(|s| {
        let all: Vec<_> = near.chunks(near.len().div_ceil(threads.max(1)).max(1)).map(|c| s.spawn(move || c.iter().map(|n| follow(cur, n)).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let (w, h) = (cur.all[0].w, cur.all[0].h);
    let subs = [(0, 0), cur.sub, cur.sub];
    let laid: Vec<[Vec<i16>; 3]> = (near.iter().zip(&flows))
        .map(|(n, to)| {
            std::array::from_fn(|c| {
                let l = &n.all[c];
                bands(l.h, threads, |rows| {
                    let mut out = vec![0; rows.len() * l.w];
                    moved(l, to, subs[c], rows, &mut out);
                    out
                })
                .concat()
            })
        })
        .collect();
    let light = |c: usize| {
        let (y, s) = (&cur.all[0], subs[c]);
        move |x: usize, z: usize| y.v[(z << s.1).min(h - 1) * w + (x << s.0).min(w - 1)] as f32
    };
    // Mesuré avec l'image d'avant ou celle d'après : à un changement de plan, l'une des deux n'a rien à voir.
    let half = near.len() / 2;
    let beside: Vec<_> = laid.get(half.saturating_sub(1)..(half + 1).min(laid.len())).unwrap_or_default().iter().map(Some).collect();
    let beside = if beside.is_empty() { vec![None] } else { beside };
    let grain: [Grain; 3] = std::thread::scope(|s| {
        let light = &light;
        let ask = |c: usize| beside.iter().map(|b| s.spawn(move || Grain::of(&cur.all[c], b.map(|b| &b[c][..]), light(c)))).collect::<Vec<_>>();
        [ask(0), ask(1), ask(2)].map(|all| all.into_iter().map(|t| t.join().unwrap()).min_by(|a, b| a.sigma().total_cmp(&b.sigma())).unwrap())
    });
    let sigma = grain.each_ref().map(|g| g.sigma().max(LEAST));
    let force = set.force * 2.0;
    let data = std::array::from_fn(|c| {
        let l = &cur.all[c];
        let out = bands(l.h, threads, |rows| {
            // Un carré de fréquences dépasse de sa bande.
            let (y0, y1) = (rows.start.saturating_sub(N), (rows.end + N).min(l.h));
            let (sum, sure) = merge(cur, &laid, c, subs[c], &grain, sigma, force, y0..y1);
            sift(l.w, l.h, &sum, &sure, y0..y1, rows, &grain[c], light(c), force, if c == 0 { set.detail } else { 0.0 })
        });
        out.concat()
    });
    Planes { w, h, sub: cur.sub, bits: BITS, data: Data::B16(data) }
}

/// Réunit une couche et ses voisines, lignes `rows`. Rend aussi la part de grain qui reste dans chaque pixel.
#[allow(clippy::too_many_arguments)]
fn merge(cur: &Ready, laid: &[[Vec<i16>; 3]], c: usize, sub: (u32, u32), grain: &[Grain; 3], sigma: [f32; 3], force: f32, rows: std::ops::Range<usize>) -> (Vec<f32>, Vec<f32>) {
    let l = &cur.all[c];
    let (w, n) = (l.w, rows.len());
    let mut sum: Vec<f32> = l.v[rows.start * w..rows.end * w].iter().map(|v| *v as f32).collect();
    let (mut much, mut squares) = (vec![1f32; w * n], vec![1f32; w * n]);
    // Le grain des carrés : son carré attendu entre deux images, pixel par pixel.
    let expect = |k: usize| {
        let (g, s) = (&grain[k], sigma[k]);
        let table: [f32; 65] = std::array::from_fn(|i| 1.0 / (2.0 * (s * g.at(i as f32 * 64.0)).powi(2)));
        table
    };
    let (own, clear) = (expect(c), expect(0));
    let y = &cur.all[0];
    let shade = |x: usize, z: usize| (y.v[(z << sub.1).min(y.h - 1) * y.w + (x << sub.0).min(y.w - 1)] >> 6) as usize;
    let mut line = vec![0f32; w * n];
    let mut wide = vec![0f32; w];
    for near in laid {
        let square = |k: usize, table: &[f32; 65], line: &mut [f32], add: bool| {
            let (a, b, s) = (&cur.all[k], &near[k], if k == c { (0, 0) } else { sub });
            for (j, o) in line.chunks_exact_mut(w).enumerate() {
                let z = ((j + rows.start) << s.1).min(a.h - 1) * a.w;
                for (x, o) in o.iter_mut().enumerate() {
                    let i = z + (x << s.0).min(a.w - 1);
                    let d = (a.v[i] - b[i]) as f32;
                    let v = d * d * table[shade(x, j + rows.start)];
                    *o = if add { o.max(v) } else { v };
                }
            }
        };
        square(c, &own, &mut line, false);
        if c > 0 {
            // Une couleur n'est pas prise là où la clarté dit que ce n'est pas le même endroit.
            square(0, &clear, &mut line, true);
        }
        let b = &near[c][rows.start * w..rows.end * w];
        for j in 0..n {
            // Moyenne des écarts sur 5 x 5 pixels.
            wide.fill(0.0);
            for k in j.saturating_sub(2)..(j + 3).min(n) {
                wide.iter_mut().zip(&line[k * w..][..w]).for_each(|(o, v)| *o += v);
            }
            let tall = ((j + 3).min(n) - j.saturating_sub(2)) as f32;
            let at = j * w;
            let (sum, much, squares, b) = (&mut sum[at..at + w], &mut much[at..at + w], &mut squares[at..at + w], &b[at..at + w]);
            for x in 0..w {
                let (x0, x1) = (x.saturating_sub(2), (x + 3).min(w));
                let e = wide[x0..x1].iter().sum::<f32>() / (tall * (x1 - x0) as f32);
                // Un écart de grain vaut 1. Deux fois plus, ce n'est plus le même endroit.
                let k = (1.0 - (e - 1.4) / (0.6 + force)).within(0.0, 1.0);
                let k = k * k * (force * 2.0).min(1.0);
                sum[x] += k * b[x] as f32;
                much[x] += k;
                squares[x] += k * k;
            }
        }
    }
    for ((s, m), q) in sum.iter_mut().zip(&much).zip(&mut squares) {
        *s /= m;
        *q /= m * m;
    }
    (sum, squares)
}

/// Retire ce qui reste de grain, fréquence par fréquence, et fait ressortir ce qui n'en est pas.
#[allow(clippy::too_many_arguments)]
fn sift(w: usize, h: usize, sum: &[f32], left: &[f32], have: std::ops::Range<usize>, rows: std::ops::Range<usize>, grain: &Grain, light: impl Fn(usize, usize) -> f32, force: f32, detail: f32) -> Vec<u16> {
    let b = &*BASE;
    let mut out = vec![0f32; w * rows.len()];
    let fade: [f32; N] = std::array::from_fn(|i| (std::f32::consts::PI * (i as f32 + 0.5) / N as f32).sin().powi(2));
    // Les moyennes fréquences portent le piqué ; les plus fines porteraient surtout la compression.
    let boost: Block = std::array::from_fn(|k| {
        std::array::from_fn(|j| {
            let f = ((k * k + j * j) as f32).sqrt() / N as f32;
            detail * 2.0 * (f / 0.45).min(1.0) * (1.3 - f).within(0.0, 1.0)
        })
    });
    let power: Block = std::array::from_fn(|u| std::array::from_fn(|v| grain.at[u][v] * grain.at[u][v]));
    let hop = HOP as isize;
    let first = (rows.start as isize - hop).div_euclid(hop) * hop;
    let mut y = first;
    while y < rows.end as isize {
        let mut x = -hop;
        while x < w as isize {
            let at = |v: isize, n: usize| if v < 0 { (-v - 1) as usize } else if v as usize >= n { (2 * n - 1).saturating_sub(v as usize) } else { v as usize }.min(n - 1);
            let line = |j: usize| at(y + j as isize, h).within(have.start, have.end - 1) - have.start;
            let inside = x >= 0 && x as usize + N <= w;
            let read = |src: &[f32]| -> Block {
                std::array::from_fn(|j| {
                    let l = &src[line(j) * w..][..w];
                    if inside { l[x as usize..x as usize + N].try_into().unwrap() } else { std::array::from_fn(|i| l[at(x + i as isize, w)]) }
                })
            };
            let mut c = dct(b, &read(sum));
            let rest = read(left).iter().flatten().sum::<f32>() / (N * N) as f32;
            let k = grain.at(light(at(x + hop, w), at(y + hop, h))) * rest.sqrt() * force * 2.4;
            let most = c.iter().enumerate().flat_map(|(u, c)| c[(u == 0) as usize..].iter()).fold(0f32, |a, v| a.max(v * v));
            let calm = 1.0 / (1.0 + most / EDGE);
            let (mean, k) = (c[0][0], k * k);
            for (u, c) in c.iter_mut().enumerate() {
                *c = std::array::from_fn(|v| {
                    let r = (power[u][v] * k + 1e-6) / (c[v] * c[v] + 1e-6);
                    let r = if r < 1.0 { r } else { 1.0 };
                    c[v] * (1.0 - r * r) * (1.0 + boost[u][v] * (1.0 - r) * calm)
                });
            }
            c[0][0] = mean;
            let c = idct(b, &c);
            for (j, c) in c.iter().enumerate() {
                let l = y + j as isize;
                if l < rows.start as isize || l >= rows.end as isize {
                    continue;
                }
                let o = &mut out[(l as usize - rows.start) * w..][..w];
                for i in 0..N {
                    let p = x + i as isize;
                    if p >= 0 && (p as usize) < w {
                        o[p as usize] += c[i] * fade[i] * fade[j];
                    }
                }
            }
            x += hop;
        }
        y += hop;
    }
    // Un demi-ton de désordre garde les dégradés fins quand l'image repasse sur 8 bits : un étalonnage appuyé n'y fait pas de marches.
    let near = |x: usize, y: usize| {
        let v = 0.067_110_56 * x as f32 + 0.005_837_15 * y as f32;
        (52.982_918 * v.fract()).fract() - 0.5
    };
    let one = |(i, v): (usize, f32)| (v + 0.5 + near(i % w, i / w + rows.start) * 15.0).within(0.0, TOP as f32) as u16;
    out.into_iter().enumerate().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 192;
    const H: usize = 128;

    fn hash(i: usize) -> f32 {
        let mut h = (i as u32).wrapping_mul(0x9E37_79B1);
        h ^= h >> 15;
        h = h.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 13;
        (h.wrapping_mul(0xC2B2_AE35) >> 8) as f32 / (1 << 24) as f32
    }

    /// Grain en cloche, d'écart moyen 1.
    fn grain(i: usize) -> f32 {
        (0..6).map(|k| hash(i * 6 + k) - 0.5).sum::<f32>() * std::f32::consts::SQRT_2
    }

    /// Un mur finement rayé qui glisse, et un carré clair qui file dans l'autre sens. `noise` : grain, sur 255.
    fn frame(t: usize, noise: f32) -> Planes {
        let mut y = Vec::new();
        for j in 0..H {
            for i in 0..W {
                let x = i as f32 + t as f32 * 1.5;
                let wall = 110.0 + 28.0 * (x * 0.9).sin() * (j as f32 * 0.31).cos() + 20.0 * (x * 0.05).sin();
                let left = 130 - t * 9;
                let v = if (left..left + 24).contains(&i) && (50..74).contains(&j) { 215.0 } else { wall };
                y.push((v + noise * grain(t * W * H + j * W + i)).round().within(0.0, 255.0) as u8);
            }
        }
        let c = |s: usize| (0..W * H / 4).map(|i| (128.0 + noise * 0.7 * grain((t + 50 * s) * W * H + i)).round() as u8).collect();
        Planes { w: W, h: H, sub: (1, 1), bits: 8, data: Data::B8([y, c(1), c(2)]) }
    }

    fn ready(p: &Planes) -> Arc<Ready> {
        Arc::new(Ready::new(p, 0))
    }

    fn values(p: &Planes, c: usize) -> Vec<f32> {
        match &p.data {
            Data::B8(d) => d[c].iter().map(|v| *v as f32).collect(),
            Data::B16(d) => d[c].iter().map(|v| *v as f32 / 16.0).collect(),
        }
    }

    /// Écart moyen avec l'image vraie, dans un rectangle.
    fn off(a: &Planes, b: &Planes, c: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> f32 {
        let (w, a, b) = (if c == 0 { W } else { W / 2 }, values(a, c), values(b, c));
        let all: Vec<f32> = y.flat_map(|j| x.clone().map(move |i| j * w + i)).map(|i| (a[i] - b[i]).powi(2)).collect();
        (all.iter().sum::<f32>() / all.len() as f32).sqrt()
    }

    fn near(t: usize, noise: f32) -> Vec<Arc<Ready>> {
        (t - 3..=t + 3).filter(|k| *k != t).map(|k| ready(&frame(k, noise))).collect()
    }

    const PLAIN: Neat = Neat { force: 0.5, detail: 0.0 };

    #[test]
    fn grain_goes_and_fine_stripes_stay() {
        let out = clean(&ready(&frame(4, 10.0)), &near(4, 10.0), &PLAIN, 3);
        let (raw, good) = (frame(4, 10.0), frame(4, 0.0));
        let was = off(&raw, &good, 0, 0..W, 0..H);
        let now = off(&out, &good, 0, 0..W, 0..H);
        assert!(was > 9.0 && now < was * 0.5, "{was} -> {now}");
        let now = off(&out, &good, 1, 0..W / 2, 0..H / 2);
        assert!(now < 2.0, "couleur : {now}");
    }

    #[test]
    fn what_moves_leaves_no_ghost() {
        let out = clean(&ready(&frame(4, 6.0)), &near(4, 6.0), &PLAIN, 2);
        let good = frame(4, 0.0);
        // Où le carré était, et où il sera.
        for x in [60..90, 122..150] {
            let now = off(&out, &good, 0, x.clone(), 50..74);
            assert!(now < 6.0, "{x:?} : {now}");
        }
    }

    #[test]
    fn another_scene_does_not_bleed_in() {
        let flat = Planes { w: W, h: H, sub: (1, 1), bits: 8, data: Data::B8([vec![40; W * H], vec![90; W * H / 4], vec![170; W * H / 4]]) };
        let mut other = near(4, 0.0);
        (0..3).for_each(|i| other[i] = ready(&flat));
        let out = clean(&ready(&frame(4, 0.0)), &other, &PLAIN, 1);
        let now = off(&out, &frame(4, 0.0), 0, 0..W, 0..H);
        assert!(now < 1.5, "{now}");
        assert!(off(&out, &frame(4, 0.0), 1, 0..W / 2, 0..H / 2) < 1.5);
        // Même quand aucune voisine ne ressemble : la couleur reste la sienne.
        let out = clean(&ready(&frame(4, 0.0)), &[other[0].clone(), other[1].clone()], &PLAIN, 1);
        assert!(off(&out, &frame(4, 0.0), 1, 0..W / 2, 0..H / 2) < 1.5);
    }

    #[test]
    fn a_clean_video_is_left_alone() {
        let out = clean(&ready(&frame(4, 0.0)), &near(4, 0.0), &PLAIN, 4);
        let now = off(&out, &frame(4, 0.0), 0, 0..W, 0..H);
        assert!(now < 1.5, "{now}");
    }

    #[test]
    fn the_same_picture_whatever_the_threads() {
        let set = Neat::default();
        let (me, all) = (ready(&frame(4, 8.0)), near(4, 8.0));
        let (a, b) = (clean(&me, &all, &set, 1), clean(&me, &all, &set, 4));
        for c in 0..3 {
            assert_eq!(values(&a, c), values(&b, c), "couche {c}");
        }
    }

    #[test]
    fn detail_wakes_fine_stripes_without_a_halo() {
        // Le mur, trois fois moins rayé : une matière discrète. Le carré, lui, est un contour franc.
        let faint = |t: usize| {
            let mut p = frame(t, 0.0);
            let Data::B8(d) = &mut p.data else { unreachable!() };
            d[0].iter_mut().filter(|v| **v < 200).for_each(|v| *v = 100 + *v / 4);
            ready(&p)
        };
        let all: Vec<_> = [1, 2, 3, 5, 6, 7].map(faint).into();
        let made = |detail| values(&clean(&faint(4), &all, &Neat { force: 0.5, detail }, 2), 0);
        let spread = |v: &[f32]| (0..40 * W).filter(|i| i % W < W - 2).map(|i| (v[i] - v[i + 2]).abs()).sum::<f32>();
        let (plain, sharp) = (made(0.0), made(0.6));
        assert!(spread(&sharp) > spread(&plain) * 1.15, "{} {}", spread(&plain), spread(&sharp));
        let top = made(1.0).into_iter().fold(0.0, f32::max);
        assert!(top < 215.0 + 8.0, "liseré : {top}");
    }

    #[test]
    fn tiny_pictures_do_not_trip_it() {
        for (w, h) in [(1usize, 1usize), (2, 3), (6, 6), (7, 5), (17, 9), (50, 2), (102, 70)] {
            for sub in [(1, 1), (0, 0), (1, 0)] {
                let n = w.div_ceil(1usize << sub.0) * h.div_ceil(1usize << sub.1);
                let p = Planes { w, h, sub, bits: 10, data: Data::B16([(0..w * h).map(|i| (i * 37 % 1024) as u16).collect(), vec![500; n], vec![530; n]]) };
                for shrink in 0..3 {
                    let r = Arc::new(Ready::new(&p, shrink));
                    let out = clean(&r, &[r.clone(), r.clone()], &Neat::default(), 3);
                    assert_eq!(values(&out, 1).len(), out.w.div_ceil(1 << sub.0) * out.h.div_ceil(1 << sub.1), "{w}x{h} {sub:?} {shrink}");
                    clean(&r, &[], &Neat::default(), 2);
                }
            }
        }
    }
}
