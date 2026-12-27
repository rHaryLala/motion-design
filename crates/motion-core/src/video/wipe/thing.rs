//! Un objet garde son aspect pendant que le décor défile derrière lui. En comparant les images déjà placées, on sait
//! quels points peints sont à lui et lesquels ne sont que du décor pris dans le trait : seuls les siens guident la suite.

use super::super::threads;
use super::film::{Film, Still};
use super::shade::taste;
use super::zone::{Place, Track, Zones, strays};

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Points comparés sur la taille d'un objet.
const CELLS: f32 = 26.0;
/// Images entre deux images étudiées, et combien servent à en placer une autre.
const PACE: usize = 4;
const NEAR: usize = 14;
/// Écart de couleur (en logarithme) auquel un point n'a plus l'air d'appartenir à l'objet.
const VARY: f32 = 0.07;

type Rgb = [f32; 3];

/// Une image déjà placée : ce qu'on voit à chaque point de l'objet, s'il est dans l'image.
struct Seen {
    frame: usize,
    v: Vec<Option<Rgb>>,
}

/// Aspect attendu d'un point, et combien il compte.
type Model = Vec<Option<(Rgb, f32)>>;

struct Study<'a> {
    film: &'a Film,
    track: &'a Track,
    nodes: Vec<(f32, f32)>,
    r: f32,
    size: f32,
}

/// La place de l'objet sur chaque image de `span`, affinée. Rien si l'on a abandonné.
pub fn refine(film: &Film, track: &Track, span: Range<usize>, go: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Option<Place>>> {
    let b = &track.blob;
    let size = b.across();
    let cell = (size / CELLS).max(1.0);
    let (w, h) = ((b.size.0 / cell) as i32 / 2 + 1, (b.size.1 / cell) as i32 / 2 + 1);
    let home = Place { x: 0.0, y: 0.0, k: 1.0, turn: 0.0 };
    let nodes = (-h..=h).flat_map(|j| (-w..=w).map(move |i| (i as f32 * cell, j as f32 * cell)));
    let nodes: Vec<(f32, f32)> = nodes.filter(|(u, v)| b.depth(&home, *u, *v) < 0.0).collect();
    let mut out: Vec<Option<Place>> = track.stands.iter().enumerate().map(|(i, s)| s.filter(|_| span.contains(&i)).map(|s| s.at)).collect();
    let me = Study { film, track, nodes, r: cell * 0.3, size };
    let rough = out.clone();
    let own = film.still(b.at)?;
    if me.nodes.len() < 30 {
        return Some(out);
    }
    let first = Seen { frame: b.at, v: me.look(&own, &b.home()) };
    // Des deux côtés de l'image peinte, de proche en proche ; puis encore une fois, en sachant tout.
    let mut seen = vec![first];
    for round in 0..2 {
        for side in [1i64, -1] {
            let mut last = b.at;
            loop {
                let next = last as i64 + side * PACE as i64;
                let Some(i) = usize::try_from(next).ok().filter(|i| rough.get(*i).is_some_and(Option::is_some)) else { break };
                if !go() {
                    return None;
                }
                let Some(still) = film.still(i) else { break };
                let (Some(p), Some(q), Some(s)) = (out[last], rough[last], rough[i]) else { break };
                let model = me.model(&seen, i);
                let guess = Place { x: s.x + p.x - q.x, y: s.y + p.y - q.y, k: s.k * p.k / q.k, turn: 0.0 };
                let guesses = if round == 0 { vec![guess, p, s] } else { vec![out[i]?, guess, p] };
                let place = me.track.hold(i, me.seek(&still, &model, &guesses, true), f32::MAX);
                out[i] = Some(place);
                seen.retain(|k| k.frame != i);
                let at = seen.partition_point(|k| k.frame < i);
                seen.insert(at, Seen { frame: i, v: me.look(&still, &place) });
                last = i;
            }
        }
    }
    // Puis les images d'entre-deux.
    let keys: Vec<usize> = seen.iter().map(|k| k.frame).collect();
    let rest: Vec<usize> = (0..film.len()).filter(|i| rough[*i].is_some() && keys.binary_search(i).is_err()).collect();
    let next = AtomicUsize::new(0);
    let done: Vec<Vec<(usize, Place)>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads())
            .map(|_| {
                s.spawn(|| {
                    let mut found = Vec::new();
                    while let Some(i) = rest.get(next.fetch_add(1, Relaxed)).copied().filter(|_| go()) {
                        let n = keys.partition_point(|k| *k < i);
                        let fix = |k: Option<&usize>| k.and_then(|k| Some((*k, out[*k]?, rough[*k]?)));
                        let (a, z) = (fix(n.checked_sub(1).map(|n| &keys[n])), fix(keys.get(n)));
                        let (Some(s), Some((f, p, q))) = (rough[i], a.or(z)) else { continue };
                        let (g, p2, q2) = z.unwrap_or((f, p, q));
                        let u = if g == f { 0.0 } else { (i as f32 - f as f32) / (g as f32 - f as f32) };
                        let mix = |a: f32, b: f32| a + (b - a) * u;
                        let guess = Place { x: s.x + mix(p.x - q.x, p2.x - q2.x), y: s.y + mix(p.y - q.y, p2.y - q2.y), k: s.k * mix(p.k / q.k, p2.k / q2.k), turn: 0.0 };
                        let Some(still) = me.film.still(i) else { continue };
                        found.push((i, me.track.hold(i, me.seek(&still, &me.model(&seen, i), &[guess], false), f32::MAX)));
                    }
                    found
                })
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    done.into_iter().flatten().for_each(|(i, p)| out[i] = Some(p));
    for (i, calm) in strays(&out, size) {
        if let (Some(p), Some(still), true) = (out[i], film.still(i), go()) {
            out[i] = Some(me.track.hold(i, me.seek(&still, &me.model(&seen, i), &[calm, p], false), f32::MAX));
        }
    }
    go().then_some(out)
}

/// Un trait est toujours plus large que l'objet. Rend, pour chaque endroit peint autour du milieu, s'il appartient au
/// décor : ce qu'on y voit défile avec le sol, au lieu de rester avec l'objet. Rien si l'on ne peut pas trancher.
pub fn spare(film: &Film, zones: &Zones, track: &Track) -> Option<impl Fn(f32, f32) -> f32 + use<>> {
    let b = &track.blob;
    let cell = (b.across() / CELLS).max(1.0);
    let (w, h) = ((b.size.0 / cell) as i32 / 2 + 2, (b.size.1 / cell) as i32 / 2 + 2);
    let (nx, ny) = ((2 * w + 1) as usize, (2 * h + 1) as usize);
    let node = |n: usize| ((n % nx) as f32 * cell - w as f32 * cell, (n / nx) as f32 * cell - h as f32 * cell);
    let home = Place { x: 0.0, y: 0.0, k: 1.0, turn: 0.0 };
    let inside: Vec<bool> = (0..nx * ny).map(|n| b.depth(&home, node(n).0, node(n).1) < 0.0).collect();
    // À quel point chaque endroit contredit le sol, puis l'objet, et combien de fois on a pu regarder.
    let mut sums = vec![[0.0f32; 3]; nx * ny];
    let hop = (film.len() / 40).max(PACE);
    let keys: Vec<usize> = (0..film.len()).step_by(hop).filter(|i| track.stands[*i].is_some()).collect();
    let score = |a: Rgb, b: Rgb, slack: f32| {
        let e = (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>() / 3.0 / slack;
        e * e / (e * e + 4.0)
    };
    for (n, i) in keys.iter().enumerate() {
        let (sa, a) = (track.stands[*i]?, film.still(*i)?);
        // Dans les deux sens : ce que l'objet recouvre d'un côté est à découvert de l'autre.
        for j in [2i64, 5, 11, 22].iter().flat_map(|g| [n as i64 + g, n as i64 - g]).filter_map(|n| keys.get(usize::try_from(n).ok()?)) {
            let (sb, b2) = (track.stands[*j]?, film.still(*j)?);
            let way = sb.ground.back().after(&sa.ground);
            let r = cell * 0.3;
            let other = |i: usize, x: f32, y: f32| zones.0.iter().filter(|t| !std::ptr::eq(*t, track) && !t.blob.keep).all(|t| t.stands[i].is_none_or(|s| t.blob.depth(&s.at, x, y) > 4.0));
            let open = |x: f32, y: f32| x > 3.0 && y > 3.0 && x < film.w as f32 - 4.0 && y < film.h as f32 - 4.0;
            for n in (0..nx * ny).filter(|n| inside[*n]) {
                let (u, v) = node(n);
                let ((x, y), (x2, y2)) = (sa.at.outside(u, v), sb.at.outside(u, v));
                let (g, h) = way.map(x as f64, y as f64);
                let (g, h) = (g as f32, h as f32);
                // Tant que l'objet et le sol vont ensemble, rien ne les distingue.
                if (g - x2).hypot(h - y2) < cell * 1.2 * sb.at.k || !open(x, y) || !open(x2, y2) || !open(g, h) || !other(*i, x, y) || !other(*j, g, h) {
                    continue;
                }
                let ((ca, na), (cg, ng), (cs, ns)) = (taste(&a, x, y, r * sa.at.k), taste(&b2, g, h, r * sb.at.k), taste(&b2, x2, y2, r * sb.at.k));
                let s = &mut sums[n];
                *s = [s[0] + score(ca, cg, na + ng + 0.02), s[1] + score(ca, cs, na + ns + 0.02), s[2] + 1.0];
            }
        }
    }
    let far = |n: usize| if sums[n][2] < 4.0 { 0.0 } else if sums[n][0] / sums[n][2] < 0.35 && sums[n][0] < sums[n][1] - 0.08 * sums[n][2] { 1.0 } else { 0.0 };
    let raw: Vec<f32> = (0..nx * ny).map(far).collect();
    // Une case ne compte que si ses voisines disent comme elle.
    let around = |v: &[f32], n: usize, r: i32| {
        let (x, y) = ((n % nx) as i32, (n / nx) as i32);
        let near = (-r..=r).flat_map(|j| (-r..=r).map(move |i| (x + i, y + j))).filter(|(x, y)| *x >= 0 && *y >= 0 && (*x as usize) < nx && (*y as usize) < ny);
        near.map(|(x, y)| y as usize * nx + x as usize).filter(|m| inside[*m]).map(|m| v[m]).fold((0.0, 0.0f32), |s, v| (s.0 + v, s.1 + 1.0))
    };
    let calm: Vec<f32> = (0..nx * ny).map(|n| around(&raw, n, 1)).map(|(s, c)| (s > c * 0.5) as u8 as f32).collect();
    // Et l'objet garde une marge.
    let out: Vec<f32> = (0..nx * ny).map(|n| around(&calm, n, 1)).map(|(s, c)| (c > 0.0 && s >= c - 0.5) as u8 as f32).collect();
    let left = (0..nx * ny).filter(|n| inside[*n] && out[*n] == 0.0).count();
    let all = inside.iter().filter(|i| **i).count();
    (left * 8 > all && left < all).then_some(move |u: f32, v: f32| {
        let (x, y) = ((u / cell + w as f32).round(), (v / cell + h as f32).round());
        if x < 0.0 || y < 0.0 || x >= nx as f32 || y >= ny as f32 { 0.0 } else { out[y as usize * nx + x as usize] }
    })
}

impl Study<'_> {
    fn one(&self, s: &Still, p: &Place, (u, v): (f32, f32)) -> Option<(Rgb, f32)> {
        let (x, y) = p.outside(u, v);
        let inside = x > 2.0 && y > 2.0 && x < self.film.w as f32 - 3.0 && y < self.film.h as f32 - 3.0;
        inside.then(|| taste(s, x, y, self.r * p.k))
    }

    fn look(&self, s: &Still, p: &Place) -> Vec<Option<Rgb>> {
        self.nodes.iter().map(|n| self.one(s, p, *n).map(|t| t.0)).collect()
    }

    /// L'aspect attendu sur l'image `i`, d'après les plus proches.
    fn model(&self, seen: &[Seen], i: usize) -> Model {
        let mut near: Vec<&Seen> = seen.iter().filter(|k| k.frame != i || seen.len() == 1).collect();
        near.sort_by_key(|k| k.frame.abs_diff(i));
        // L'image peinte est la seule sûre : elle compte toujours.
        let sure = near.iter().position(|k| k.frame == self.track.blob.at);
        let extra = sure.filter(|n| *n >= NEAR).map(|n| near[n]);
        near.truncate(NEAR);
        near.extend(extra);
        let mid = |v: &mut Vec<f32>| {
            let n = v.len() / 2;
            *v.select_nth_unstable_by(n, f32::total_cmp).1
        };
        let one = |n: usize| {
            let v: Vec<Rgb> = near.iter().filter_map(|k| k.v[n]).collect();
            if v.is_empty() {
                return None;
            }
            let c: Rgb = std::array::from_fn(|k| mid(&mut v.iter().map(|v| v[k]).collect()));
            let off = mid(&mut v.iter().map(|v| (0..3).map(|k| (v[k] - c[k]).abs()).sum::<f32>() / 3.0).collect());
            Some((c, 1.0 / (1.0 + (off / VARY).powi(2))))
        };
        (0..self.nodes.len()).map(one).collect()
    }

    /// À quel point l'objet n'est pas là, de 0 à 1.
    fn miss(&self, s: &Still, model: &Model, p: &Place) -> f32 {
        let (mut sum, mut all) = (0.0f32, 1e-6f32);
        for (n, m) in self.nodes.iter().zip(model) {
            let Some((c, w)) = m else { continue };
            let Some((v, slack)) = self.one(s, p, *n) else { continue };
            let e = (0..3).map(|k| (v[k] - c[k]).abs()).sum::<f32>() / 3.0 / (slack + 0.02);
            sum += w * e * e / (e * e + 4.0);
            all += w;
        }
        sum / all
    }

    fn seek(&self, s: &Still, model: &Model, guesses: &[Place], wide: bool) -> Place {
        let first = guesses[0];
        // Sans raison franche, il est là où on l'attend.
        let cost = |p: &Place| {
            let far = (p.x - first.x).hypot(p.y - first.y) / (self.size * first.k);
            self.miss(s, model, p) + 0.08 * far * (far + 1.0) + 0.3 * (p.k / first.k).ln().powi(2)
        };
        let mut best = (f32::MAX, first);
        let mut try_at = |p: Place| {
            let e = cost(&p);
            if e < best.0 {
                best = (e, p);
            }
            best.1
        };
        for g in guesses {
            try_at(*g);
            if wide {
                for n in 0..9 * 9 {
                    let step = self.size * g.k * 0.05;
                    try_at(Place { x: g.x + (n % 9 - 4) as f32 * step, y: g.y + (n / 9 - 4) as f32 * step, ..*g });
                }
            }
        }
        for (step, grow) in [(0.025, 1.04), (0.012, 1.02), (0.006, 1.01), (0.003, 1.005)] {
            let c = try_at(first);
            for n in 0..27 {
                let k = c.k * [1.0 / grow, 1.0, grow][n as usize / 9];
                let step = step * self.size * c.k;
                try_at(Place { x: c.x + (n % 3 - 1) as f32 * step, y: c.y + (n / 3 % 3 - 1) as f32 * step, k, ..c });
            }
        }
        best.1
    }
}
