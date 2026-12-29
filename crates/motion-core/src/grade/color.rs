//! Le calcul des couleurs. Une suite de corrections devient une seule table : chaque pixel n'a plus qu'à y lire son
//! résultat, aussi vite sur le processeur que sur la carte graphique.

use super::{Cube, Curves, Pick, Recipe, Wheel};
use crate::model::Vec2;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Points par côté : les tables « .cube » de 17, 33 et 65 points tombent juste dessus.
pub const SIDE: usize = 65;
/// Tables gardées. Une table pèse deux mégaoctets.
const KEPT: usize = 16;

pub fn luma(c: [f32; 3]) -> f32 {
    c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
}

/// Teinte, saturation et valeur, chacune de 0 à 1.
pub fn hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let hi = c[0].max(c[1]).max(c[2]);
    let d = hi - c[0].min(c[1]).min(c[2]);
    if d < 1e-6 {
        return (0.0, 0.0, hi);
    }
    let h = if hi == c[0] {
        (c[1] - c[2]) / d
    } else if hi == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    ((h / 6.0).rem_euclid(1.0), d / hi.max(1e-6), hi)
}

/// Couleur vive d'une teinte.
pub fn hue(h: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    [(h - 3.0).abs() - 1.0, 2.0 - (h - 2.0).abs(), 2.0 - (h - 4.0).abs()].map(|v| v.clamp(0.0, 1.0))
}

fn from_hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    hue(h).map(|c| v * (1.0 + (c - 1.0) * s))
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn encoded(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
fn ramp(x: f32, a: f32, b: f32) -> f32 {
    if b - a < 1e-6 {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Courbe lisse par ces points, qui ne dépasse jamais entre deux. Avant le premier et après le dernier : à plat.
pub fn curve(points: &[Vec2], x: f32) -> f32 {
    let n = points.len();
    if n == 0 {
        return x;
    }
    if x <= points[0].x {
        return points[0].y;
    }
    if x >= points[n - 1].x {
        return points[n - 1].y;
    }
    let i = points.iter().rposition(|p| p.x <= x).unwrap().min(n - 2);
    let long = |i: usize| (points[i + 1].x - points[i].x).max(1e-6);
    let steep = |i: usize| (points[i + 1].y - points[i].y) / long(i);
    let slope = |i: usize| {
        if i == 0 {
            return steep(0);
        }
        if i == n - 1 {
            return steep(n - 2);
        }
        let (a, b) = (steep(i - 1), steep(i));
        if a * b <= 0.0 {
            return 0.0;
        }
        let (p, q) = (2.0 * long(i) + long(i - 1), long(i) + 2.0 * long(i - 1));
        (p + q) / (p / a + q / b)
    };
    let (h, t) = (long(i), (x - points[i].x) / long(i));
    let (a, b) = (points[i], points[i + 1]);
    let (t2, t3) = (t * t, t * t * t);
    // Une pente trop forte au bout dépasserait.
    let tame = |m: f32| m.clamp(-3.0 * steep(i).abs(), 3.0 * steep(i).abs());
    (2.0 * t3 - 3.0 * t2 + 1.0) * a.y + (t3 - 2.0 * t2 + t) * h * tame(slope(i)) + (3.0 * t2 - 2.0 * t3) * b.y + (t3 - t2) * h * tame(slope(i + 1))
}

/// Même courbe, le long du tour des teintes. Sans point : une demie.
pub fn around(points: &[Vec2], h: f32) -> f32 {
    let Some((first, last)) = points.first().zip(points.last()) else { return 0.5 };
    if points.len() == 1 {
        return first.y;
    }
    let far = |p: &Vec2, by: f32| Vec2 { x: p.x + by, y: p.y };
    let mut all = Vec::with_capacity(points.len() + 4);
    let n = points.len();
    all.push(far(&points[n - 2], -1.0));
    all.push(far(last, -1.0));
    all.extend_from_slice(points);
    all.push(far(first, 1.0));
    all.push(far(&points[1], 1.0));
    curve(&all, h.rem_euclid(1.0))
}

/// Couleur que pousse une roue, sans changer la lumière.
fn push(w: &Wheel) -> [f32; 3] {
    let r = w.x.hypot(w.y).min(1.0);
    if r < 1e-4 {
        return [0.0; 3];
    }
    // Le rouge à droite, puis dans le sens inverse des aiguilles.
    let c = hue(w.y.atan2(w.x) / std::f32::consts::TAU);
    let l = luma(c);
    c.map(|v| (v - l) * r)
}

/// Où se trouve une couleur pure sur une roue : l'inverse de ce que fait une roue.
pub fn spot(c: [f32; 3], r: f32) -> (f32, f32) {
    let a = hsv(c).0 * std::f32::consts::TAU;
    (a.cos() * r, a.sin() * r)
}

fn soft_band(v: f32, [lo, hi]: [f32; 2], soft: f32) -> f32 {
    let a = if lo <= 0.0 { 1.0 } else { ramp(v, lo - soft, lo) };
    let b = if hi >= 1.0 { 1.0 } else { 1.0 - ramp(v, hi, hi + soft) };
    a * b
}

impl Pick {
    /// À quel point cette couleur en fait partie.
    pub fn takes(&self, c: [f32; 3]) -> f32 {
        let (h, s, _) = hsv(c);
        let d = (h - self.hue + 0.5).rem_euclid(1.0) - 0.5;
        let near = if self.wide >= 0.4999 {
            1.0
        } else {
            // Une couleur presque grise n'a pas de teinte sûre.
            (1.0 - ramp(d.abs(), self.wide, self.wide * (1.0 + 1.5 * self.soft) + 0.004)) * ramp(s, 0.01, 0.06)
        };
        let k = near * soft_band(s, self.sat, 0.3 * self.soft) * soft_band(luma(c), self.light, 0.3 * self.soft);
        if self.flip { 1.0 - k } else { k }
    }
}

impl Curves {
    fn bends_hues(&self) -> bool {
        [&self.hue, &self.hue_sat, &self.hue_light].iter().any(|c| c.iter().any(|p| (p.y - 0.5).abs() > 1e-4))
    }
}

/// Une recette prête à servir : ce qui est commun à toutes les couleurs est déjà calculé.
struct Ready<'a> {
    r: &'a Recipe,
    gains: [f32; 3],
    white: f32,
    lift: [f32; 3],
    gamma: [f32; 3],
    gain: [f32; 3],
    offset: [f32; 3],
    lut: Option<(&'a Cube, f32)>,
}

impl Recipe {
    /// Vrai si aucune couleur n'en sort changée.
    pub fn is_idle(&self) -> bool {
        let r = Recipe { pick: None, force: 1.0, ..self.clone() };
        self.force <= 0.0 || r == Recipe::default()
    }

    fn ready<'a>(&'a self, cubes: &'a BTreeMap<u64, Arc<Cube>>) -> Ready<'a> {
        let (t, w) = (&self.tone, &self.wheels);
        let g = [(0.42 * t.warmth + 0.12 * t.tint).exp(), (-0.28 * t.tint).exp(), (-0.55 * t.warmth + 0.12 * t.tint).exp()];
        let k = t.exposure.exp2() / luma(g);
        let gains = g.map(|v| v * k);
        // Ce que devient le blanc : au-dessus, les hautes lumières sont retenues au lieu d'être coupées.
        let white = encoded(gains[0].max(gains[1]).max(gains[2]));
        let (lo, mi, hi, all) = (push(&w.lows), push(&w.mids), push(&w.highs), push(&w.all));
        Ready {
            r: self,
            gains,
            white,
            lift: std::array::from_fn(|i| 0.22 * lo[i] + 0.25 * w.lows.light),
            gamma: std::array::from_fn(|i| (-(0.75 * mi[i] + 0.9 * w.mids.light)).exp()),
            gain: std::array::from_fn(|i| (0.5 * hi[i] + 0.7 * w.highs.light).exp()),
            offset: std::array::from_fn(|i| 0.16 * all[i] + 0.25 * w.all.light),
            lut: self.lut.and_then(|l| Some((&**cubes.get(&l.id)?, l.force))),
        }
    }
}

impl Ready<'_> {
    fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let part = self.r.force * self.r.pick.as_ref().map_or(1.0, |p| p.takes(c));
        if part <= 0.0 {
            return c;
        }
        let o = self.whole(c);
        std::array::from_fn(|i| (c[i] + (o[i] - c[i]) * part).clamp(0.0, 1.0))
    }

    fn whole(&self, mut c: [f32; 3]) -> [f32; 3] {
        let (t, w) = (&self.r.tone, &self.r.wheels);
        if t.exposure != 0.0 || t.warmth != 0.0 || t.tint != 0.0 {
            for (v, g) in c.iter_mut().zip(self.gains) {
                *v = encoded(linear(*v) * g);
                const KNEE: f32 = 0.7;
                if self.white > 1.0 && *v > KNEE {
                    let s = (self.white - KNEE) / (1.0 - KNEE);
                    let x = (*v - KNEE) / (self.white - KNEE);
                    *v = KNEE + (1.0 - KNEE) * s * x / (1.0 + (s - 1.0) * x);
                }
            }
        }
        if t.whites != 0.0 || t.blacks != 0.0 {
            let (lo, hi) = (0.14 * t.blacks, 1.0 + 0.22 * t.whites);
            c = c.map(|v| (lo + v * (hi - lo)).clamp(0.0, 1.0));
        }
        if t.contrast != 0.0 {
            const P: f32 = 0.45;
            let g = (1.1 * t.contrast).exp2();
            c = c.map(|v| if v < P { P * (v / P).powf(g) } else { 1.0 - (1.0 - P) * ((1.0 - v).max(0.0) / (1.0 - P)).powf(g) });
        }
        if t.highs != 0.0 || t.lows != 0.0 {
            let l = luma(c).clamp(0.0, 1.0);
            let k = |v: f32, up: f32, down: f32| if v > 0.0 { v * up } else { v * down };
            let u = 1.0 - l;
            let n = l + k(t.lows, 1.7, 0.95) * l * u * u * u + k(t.highs, 0.95, 1.7) * u * l * l * l;
            let up = n / l.max(1e-5);
            c = c.map(|v| v * up);
        }
        if *w != Default::default() {
            for i in 0..3 {
                let mut v = c[i] + self.offset[i];
                v += self.lift[i] * (1.0 - v);
                c[i] = (v * self.gain[i]).clamp(0.0, 1.0).powf(self.gamma[i]);
            }
        }
        let k = &self.r.curves;
        if !k.light.is_empty() {
            c = c.map(|v| curve(&k.light, v.clamp(0.0, 1.0)));
        }
        for (v, line) in c.iter_mut().zip([&k.red, &k.green, &k.blue]) {
            if !line.is_empty() {
                *v = curve(line, v.clamp(0.0, 1.0));
            }
        }
        if k.bends_hues() {
            c = c.map(|v| v.clamp(0.0, 1.0));
            let (h, s, v) = hsv(c);
            let l = luma(c);
            let turned = from_hsv(h + (around(&k.hue, h) - 0.5) * 0.4, s, v);
            let up = l - luma(turned);
            c = turned.map(|v| v + up);
            // Un gris n'a pas de teinte : il ne bouge pas.
            let sure = ramp(s, 0.0, 0.25);
            let sat = 1.0 + (2.0 * around(&k.hue_sat, h) - 1.0) * sure;
            let l = l + (around(&k.hue_light, h) - 0.5) * 0.9 * sure * s.sqrt() * (4.0 * l * (1.0 - l)).clamp(0.0, 1.0);
            let was = luma(c);
            c = c.map(|v| l + (v - was) * sat);
        }
        if t.sat != 0.0 || t.vibrance != 0.0 {
            c = c.map(|v| v.clamp(0.0, 1.0));
            let (_, s, _) = hsv(c);
            let l = luma(c);
            let sat = if t.sat > 0.0 { 1.0 + 1.2 * t.sat } else { 1.0 + t.sat };
            let sat = sat * (1.0 + t.vibrance * (1.0 - s) * if t.vibrance > 0.0 { 1.0 } else { 0.8 });
            c = c.map(|v| l + (v - l) * sat);
        }
        if let Some((cube, force)) = self.lut {
            c = c.map(|v| v.clamp(0.0, 1.0));
            let o = cube.at(c);
            c = std::array::from_fn(|i| c[i] + (o[i] - c[i]) * force);
        }
        c.map(|v| v.clamp(0.0, 1.0))
    }
}

/// Chaleur et teinte qui rendent grise une couleur qui devrait l'être.
pub fn neutral(c: crate::Color) -> (f32, f32) {
    let rgb = [c.r, c.g, c.b].map(|v| v as f32 / 255.0);
    let off = |w: f32, t: f32| {
        let tone = super::Tone { warmth: w, tint: t, ..super::Tone::default() };
        let o = cooked(&[Recipe { tone, ..Recipe::default() }], &BTreeMap::new(), rgb);
        let l = luma(o).max(1e-3);
        o.iter().map(|v| (v / l - 1.0).powi(2)).sum::<f32>()
    };
    let (mut best, mut step) = ((0.0f32, 0.0f32), 0.5f32);
    while step > 0.004 {
        let near = (0..9).map(|i| (best.0 + (i % 3 - 1) as f32 * step, best.1 + (i / 3 - 1) as f32 * step));
        let next = near.filter(|n| n.0.abs() <= 1.0 && n.1.abs() <= 1.0).min_by(|a, b| off(a.0, a.1).total_cmp(&off(b.0, b.1))).unwrap_or(best);
        if off(next.0, next.1) < off(best.0, best.1) { best = next } else { step /= 2.0 }
    }
    best
}

/// Ce que devient une couleur après ces recettes.
pub fn cooked(recipes: &[Recipe], cubes: &BTreeMap<u64, Arc<Cube>>, c: [f32; 3]) -> [f32; 3] {
    recipes.iter().fold(c, |c, r| r.ready(cubes).apply(c))
}

/// Ce que devient chaque couleur, sur une grille.
pub struct Table {
    /// Rouge, vert, bleu, et rien. Le rouge varie le plus vite.
    pub data: Vec<[u16; 4]>,
}

impl Table {
    pub fn new(f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> Table {
        let mut data = vec![[0u16; 4]; SIDE * SIDE * SIDE];
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let slab = SIDE * SIDE;
        std::thread::scope(|s| {
            for (i, part) in data.chunks_mut(SIDE.div_ceil(n) * slab).enumerate() {
                let f = &f;
                s.spawn(move || {
                    let from = i * SIDE.div_ceil(n);
                    for (j, d) in part.iter_mut().enumerate() {
                        let v = [j % SIDE, j / SIDE % SIDE, from + j / slab].map(|v| v as f32 / (SIDE - 1) as f32);
                        let o = f(v);
                        *d = [o[0], o[1], o[2], 0.0].map(|v| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16);
                    }
                });
            }
        });
        Table { data }
    }

    /// Résultat pour une couleur de 0 à 1, entre les quatre points de la grille qui l'entourent.
    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let u = c.map(|v| v.clamp(0.0, 1.0) * (SIDE - 1) as f32);
        let i = u.map(|v| (v as usize).min(SIDE - 2));
        let t: [f32; 3] = std::array::from_fn(|n| u[n] - i[n] as f32);
        const STEP: [usize; 3] = [1, SIDE, SIDE * SIDE];
        let base = i[0] + i[1] * STEP[1] + i[2] * STEP[2];
        // Du plus fort au plus faible : le chemin d'un coin de la case à l'autre.
        let (a, b, z) = match (t[0] >= t[1], t[1] >= t[2], t[0] >= t[2]) {
            (true, true, _) => (0, 1, 2),
            (true, false, true) => (0, 2, 1),
            (true, false, false) => (2, 0, 1),
            (false, true, true) => (1, 0, 2),
            (false, true, false) => (1, 2, 0),
            (false, false, _) => (2, 1, 0),
        };
        let p = [base, base + STEP[a], base + STEP[a] + STEP[b], base + STEP[0] + STEP[1] + STEP[2]].map(|i| &self.data[i]);
        let k = [1.0 - t[a], t[a] - t[b], t[b] - t[z], t[z]];
        std::array::from_fn(|n| (0..4).map(|j| p[j][n] as f32 * k[j]).sum::<f32>() / 65535.0)
    }
}

/// Ce qui montre une zone : tout le reste est gris et sombre.
fn dimmed(c: [f32; 3]) -> [f32; 3] {
    [0.06 + luma(c) * 0.3; 3]
}

/// Une couleur : passée par ces recettes, ou montrée si la dernière la choisit.
#[derive(Clone, PartialEq)]
pub(crate) enum Dish {
    Cooked(Vec<Recipe>),
    /// Ces recettes, puis seules restent en couleur celles que choisit la zone.
    Shown(Vec<Recipe>, Option<Pick>),
    Dim,
}

/// La table d'un plat, gardée pour les images suivantes.
pub(crate) fn table(dish: Dish, cubes: &BTreeMap<u64, Arc<Cube>>) -> Arc<Table> {
    type Kept = Vec<(Dish, Arc<Table>)>;
    static ALL: Mutex<Kept> = Mutex::new(Vec::new());
    let find = |all: &mut Kept| {
        let i = all.iter().position(|(d, _)| *d == dish)?;
        let one = all.remove(i);
        let t = one.1.clone();
        all.push(one);
        Some(t)
    };
    if let Some(t) = find(&mut ALL.lock().unwrap_or_else(|e| e.into_inner())) {
        return t;
    }
    let made = Arc::new(match &dish {
        Dish::Cooked(all) => {
            let all: Vec<Ready> = all.iter().map(|r| r.ready(cubes)).collect();
            Table::new(|c| all.iter().fold(c, |c, r| r.apply(c)))
        }
        Dish::Shown(all, pick) => {
            let all: Vec<Ready> = all.iter().map(|r| r.ready(cubes)).collect();
            Table::new(|c| {
                let c = all.iter().fold(c, |c, r| r.apply(c));
                let (k, d) = (pick.as_ref().map_or(1.0, |p| p.takes(c)), dimmed(c));
                std::array::from_fn(|i| d[i] + (c[i] - d[i]) * k)
            })
        }
        Dish::Dim => Table::new(dimmed),
    });
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= KEPT {
        all.remove(0);
    }
    all.push((dish, made.clone()));
    made
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crate::model::vec2;

    fn colors() -> impl Iterator<Item = [f32; 3]> {
        (0..4096u32).map(|i| [i * 37 % 256, i * 91 % 256, i * 151 % 256].map(|v| v as f32 / 255.0))
    }
    fn none() -> BTreeMap<u64, Arc<Cube>> {
        BTreeMap::new()
    }
    fn with(f: impl FnOnce(&mut Recipe)) -> Recipe {
        let mut r = Recipe::default();
        f(&mut r);
        r
    }
    fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn at_rest_no_colour_moves() {
        let r = Recipe::default();
        assert!(r.is_idle());
        let t = table(Dish::Cooked(vec![r]), &none());
        for c in colors() {
            let o = t.at(c);
            (0..3).for_each(|i| assert_eq!((o[i] * 255.0).round(), c[i] * 255.0));
        }
    }

    #[test]
    fn the_table_tells_the_truth() {
        let r = with(|r| {
            r.tone = Tone { exposure: 0.6, contrast: 0.4, highs: -0.6, lows: 0.5, warmth: 0.3, tint: -0.1, sat: 0.3, vibrance: 0.3, ..Tone::default() };
            r.wheels.lows = Wheel { x: -0.3, y: -0.2, light: 0.05 };
            r.curves.light = vec![vec2(0.0, 0.03), vec2(0.3, 0.25), vec2(0.7, 0.8), vec2(1.0, 0.98)];
        });
        let t = table(Dish::Cooked(vec![r.clone()]), &none());
        let (mut worst, mut sum) = (0.0f32, 0.0);
        for c in colors() {
            let d = far(t.at(c), cooked(std::slice::from_ref(&r), &none(), c));
            (worst, sum) = (worst.max(d), sum + d / 4096.0);
        }
        assert!(sum < 0.4 / 255.0 && worst < 6.0 / 255.0, "moyenne {} pire {}", sum * 255.0, worst * 255.0);
    }

    #[test]
    fn each_setting_goes_the_way_it_says() {
        let gray = [0.5; 3];
        let one = |f: &dyn Fn(&mut Tone), c: [f32; 3]| cooked(&[with(|r| f(&mut r.tone))], &none(), c);
        assert!(one(&|t| t.exposure = 1.0, gray)[1] > 0.62 && one(&|t| t.exposure = -1.0, gray)[1] < 0.4);
        // Le blanc reste blanc, et les hautes lumières gardent leur dessin.
        let (a, b) = (one(&|t| t.exposure = 1.5, [0.9; 3])[0], one(&|t| t.exposure = 1.5, [1.0; 3])[0]);
        assert!(a < b - 0.005 && (b - 1.0).abs() < 1e-3, "{a} {b}");
        let c = one(&|t| t.contrast = 0.5, [0.2; 3])[0];
        assert!(c < 0.17 && one(&|t| t.contrast = 0.5, [0.8; 3])[0] > 0.83);
        let w = one(&|t| t.warmth = 0.5, gray);
        assert!(w[0] > w[1] && w[1] > w[2] && (luma(w) - 0.5).abs() < 0.04, "{w:?}");
        let m = one(&|t| t.tint = 0.5, gray);
        assert!(m[0] > m[1] && m[2] > m[1]);
        assert!(one(&|t| t.lows = 0.8, [0.15; 3])[0] > 0.24 && (one(&|t| t.lows = 0.8, [0.9; 3])[0] - 0.9).abs() < 0.01);
        assert!(one(&|t| t.highs = -0.8, [0.85; 3])[0] < 0.78 && (one(&|t| t.highs = -0.8, [0.1; 3])[0] - 0.1).abs() < 0.01);
        assert!(one(&|t| t.blacks = 1.0, [0.0; 3])[0] > 0.1 && one(&|t| t.blacks = -1.0, [0.1; 3])[0] < 0.01);
        assert!(one(&|t| t.whites = -1.0, [1.0; 3])[0] < 0.8);
        let red = [0.6, 0.4, 0.4];
        let (none, vivid) = (one(&|t| t.sat = -1.0, red), one(&|t| t.sat = 1.0, red));
        assert!((none[0] - none[2]).abs() < 1e-4 && vivid[0] - vivid[2] > 0.35, "{none:?} {vivid:?}");
        let dull = one(&|t| t.vibrance = 1.0, [0.5, 0.45, 0.45]);
        let bright = one(&|t| t.vibrance = 1.0, [0.9, 0.1, 0.1]);
        assert!((dull[0] - dull[1]) / 0.05 > (bright[0] - bright[1]) / 0.8 + 0.3);
    }

    #[test]
    fn brighter_in_is_never_darker_out() {
        for v in [-1.0f32, -0.5, 0.5, 1.0] {
            let all: [&dyn Fn(&mut Tone); 7] =
                [&|t| t.exposure = v * 3.0, &|t| t.contrast = v, &|t| t.highs = v, &|t| t.lows = v, &|t| t.whites = v, &|t| t.blacks = v, &|t| (t.highs, t.lows) = (v, -v)];
            for (n, f) in all.iter().enumerate() {
                let r = with(|r| f(&mut r.tone));
                let mut last = -1.0;
                for i in 0..=255 {
                    let o = cooked(std::slice::from_ref(&r), &none(), [i as f32 / 255.0; 3])[1];
                    assert!(o >= last - 1e-4, "réglage {n} à {v} : {i} donne {o} après {last}");
                    last = o;
                }
            }
        }
    }

    #[test]
    fn a_gray_that_is_not_gray_becomes_gray() {
        for c in [0xC0A080, 0x7088B0, 0x90A080, 0x808080] {
            let (warmth, tint) = neutral(Color::hex(c));
            let one = Recipe { tone: super::super::Tone { warmth, tint, ..Default::default() }, ..Recipe::default() };
            let c = Color::hex(c);
            let o = cooked(&[one], &BTreeMap::new(), [c.r, c.g, c.b].map(|v| v as f32 / 255.0));
            let (hi, lo) = (o.iter().fold(0.0f32, |a, b| a.max(*b)), o.iter().fold(1.0f32, |a, b| a.min(*b)));
            assert!(hi - lo < 0.03, "{o:?}");
        }
    }

    #[test]
    fn a_wheel_tints_its_own_part() {
        let blue = spot([0.0, 0.0, 1.0], 0.8);
        let w = Wheel { x: blue.0, y: blue.1, light: 0.0 };
        let lows = with(|r| r.wheels.lows = w);
        let highs = with(|r| r.wheels.highs = w);
        let tint = |r: &Recipe, v: f32| {
            let o = cooked(std::slice::from_ref(r), &none(), [v; 3]);
            o[2] - o[0]
        };
        assert!(tint(&lows, 0.15) > 3.0 * tint(&lows, 0.9), "{} {}", tint(&lows, 0.15), tint(&lows, 0.9));
        assert!(tint(&highs, 0.7) > 3.0 * tint(&highs, 0.1));
        let mids = with(|r| r.wheels.mids.light = 0.5);
        assert!(cooked(&[mids], &none(), [0.5; 3])[0] > 0.6);
    }

    #[test]
    fn a_curve_passes_through_its_points_without_overshoot() {
        let p = [vec2(0.0, 0.0), vec2(0.4, 0.4), vec2(0.45, 0.8), vec2(1.0, 0.82)];
        p.iter().for_each(|p| assert!((curve(&p_all(), p.x) - p.y).abs() < 1e-4));
        fn p_all() -> [Vec2; 4] {
            [vec2(0.0, 0.0), vec2(0.4, 0.4), vec2(0.45, 0.8), vec2(1.0, 0.82)]
        }
        let mut last = 0.0;
        for i in 0..=1000 {
            let v = curve(&p, i as f32 / 1000.0);
            assert!((0.0..=0.8201).contains(&v) && v >= last - 1e-5, "{i} {v} {last}");
            last = v;
        }
        // Le tour des teintes se referme.
        let r = [vec2(0.1, 0.9), vec2(0.6, 0.2)];
        assert!((around(&r, 0.0) - around(&r, 0.99999)).abs() < 1e-3 && around(&[], 0.3) == 0.5);
    }

    #[test]
    fn a_single_hue_changes_alone() {
        let r = with(|r| r.curves.hue_sat = vec![vec2(0.5, 0.5), vec2(0.6, 0.0), vec2(0.7, 0.5)]);
        let sky = cooked(std::slice::from_ref(&r), &none(), from_hsv(0.6, 0.6, 0.8));
        assert!(hsv(sky).1 < 0.05, "{sky:?}");
        let skin = [0.8, 0.6, 0.5];
        assert!(far(cooked(&[r], &none(), skin), skin) < 0.01);
        let turn = with(|r| r.curves.hue = vec![vec2(0.2, 0.5), vec2(0.33, 0.8), vec2(0.5, 0.5)]);
        let leaf = from_hsv(0.33, 0.7, 0.6);
        let o = cooked(&[turn], &none(), leaf);
        assert!(hsv(o).0 > 0.4 && (luma(o) - luma(leaf)).abs() < 0.05, "{o:?}");
    }

    #[test]
    fn a_pick_takes_its_colours_only() {
        let skin = Pick::skin();
        for c in [[0.87, 0.67, 0.55], [0.55, 0.36, 0.26], [0.36, 0.22, 0.15]] {
            assert!(skin.takes(c) > 0.8, "{c:?} {}", skin.takes(c));
        }
        assert!(skin.takes([0.4, 0.6, 0.9]) < 0.02 && skin.takes([0.3, 0.6, 0.2]) < 0.02 && skin.takes([0.5; 3]) < 0.02);
        assert!(Pick::sky().takes([0.45, 0.65, 0.92]) > 0.9);
        assert!(Pick::leaves().takes([0.35, 0.5, 0.18]) > 0.9);
        let mut p = Pick::around(Color::hex(0x3366CC));
        assert!(p.takes([0.2, 0.4, 0.8]) > 0.95 && p.takes([0.2, 0.7, 0.75]) < 0.5);
        p.widen(Color::hex(0x33B2BF));
        assert!(p.takes([0.2, 0.7, 0.75]) > 0.9 && p.takes([0.2, 0.4, 0.8]) > 0.9);
        let out = Pick { flip: true, ..skin };
        assert!(out.takes([0.4, 0.6, 0.9]) > 0.98);
        // Une recette ne touche que ce qu'elle choisit.
        let r = with(|r| (r.tone.sat, r.pick) = (-1.0, Some(Pick::sky())));
        let c = [0.8, 0.4, 0.2];
        assert!(far(cooked(&[r], &none(), c), c) < 1e-4);
    }
}
