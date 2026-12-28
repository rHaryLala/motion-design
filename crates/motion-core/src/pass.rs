//! Passages d'un plan à l'autre : feu, papier déchiré, rotation… Une seule fonction mélange deux images,
//! que ce soit entre deux scènes ou sous un calque de transition posé sur une coupe.

use crate::Within;
use crate::geom::polygon;
use crate::cut::{self, Cut, CutMode};
use crate::model::{Asset, Color, Dir, TransitionKind};
use crate::paper;
use crate::render::{Quality, blur_pixmap};
use crate::scene::rnd;
use crate::{Ease, texture};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use tiny_skia::{BlendMode, FillRule, FilterQuality, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, SpreadMode, Transform};

pub(crate) struct Pass<'a> {
    pub kind: TransitionKind,
    pub dir: Dir,
    pub color: Color,
    /// Part déjà passée : 0 sur l'ancien plan, 1 sur le nouveau. La coupe est au milieu.
    pub q: f32,
    /// Part de la durée pendant laquelle l'obturateur reste ouvert.
    pub step: f32,
    /// Durée, en secondes.
    pub dur: f32,
    pub seed: u32,
    pub quality: Quality,
    pub old: &'a dyn Fn() -> Pixmap,
    pub new: &'a dyn Fn() -> Pixmap,
    /// Le sujet du nouveau plan, sans son décor.
    pub star: &'a dyn Fn(&Pixmap) -> Option<Arc<Pixmap>>,
}

// ---------------------------------------------------------------- sujet du plan qui arrive

/// Un plan dont on cherche le sujet. L'aperçu et l'export partagent la même recherche.
struct Poster {
    key: u64,
    asset: Arc<Asset>,
}

static POSTERS: Mutex<Vec<Poster>> = Mutex::new(Vec::new());
/// Plans gardés. L'export en demande plus s'il y a plus de pop-up.
static KEPT: AtomicUsize = AtomicUsize::new(24);
/// Derniers sujets découpés, à la taille de l'image.
static STARS: Mutex<Vec<(u64, u32, Arc<Pixmap>)>> = Mutex::new(Vec::new());

/// Garde au moins `n` plans.
pub(crate) fn keep_posters(n: usize) {
    KEPT.fetch_max(n + 8, Relaxed);
}

/// Le plan de cette clé, dessiné une seule fois. `draw` ne rend rien s'il y manque encore une image.
pub(crate) fn poster(key: u64, draw: impl FnOnce() -> Option<Pixmap>) -> Option<Arc<Asset>> {
    let find = |all: &[Poster]| all.iter().find(|p| p.key == key).map(|p| p.asset.clone());
    if let Some(a) = find(&POSTERS.lock().unwrap_or_else(|e| e.into_inner())) {
        return Some(a);
    }
    let asset = Arc::new(Asset::plain(draw()?));
    let mut all = POSTERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(a) = find(&all) {
        return Some(a);
    }
    if all.len() >= KEPT.load(Relaxed) {
        all.remove(0);
    }
    all.push(Poster { key, asset: asset.clone() });
    Some(asset)
}

/// Le sujet de `full`, d'après son plan. Rien s'il n'est pas encore trouvé, ou s'il n'y en a pas de net.
pub(crate) fn star(key: u64, asset: &Asset, full: &Pixmap) -> Option<Arc<Pixmap>> {
    let mask = asset.mask_ready()?;
    let known = |all: &[(u64, u32, Arc<Pixmap>)]| all.iter().find(|s| s.0 == key && s.1 == full.width()).map(|s| s.2.clone());
    if let Some(s) = known(&STARS.lock().unwrap_or_else(|e| e.into_inner())) {
        return Some(s);
    }
    let share = |least: u8| mask.data.iter().filter(|v| **v >= least).count() as f32 / mask.data.len().max(1) as f32;
    let (sure, maybe) = (share(200), share(40));
    if sure < 0.004 || sure < maybe * 0.5 || maybe > 0.85 {
        return None;
    }
    let out = Arc::new(cut::apply(full, Some(mask), &Cut { mode: CutMode::Auto, ..Cut::default() }));
    let mut all = STARS.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= 3 {
        all.remove(0);
    }
    all.push((key, full.width(), out.clone()));
    Some(out)
}

// ---------------------------------------------------------------- outils

const SIDE: usize = 512;

/// Hasard en nuage qui se répète sans couture. Chaque valeur entre 0 et 1 y est aussi fréquente que les autres :
/// ce qu'on y découpe avance donc régulièrement.
static CLOUD: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let at = |i: usize| {
        let (x, y) = ((i % SIDE) as f32 / SIDE as f32, (i / SIDE) as f32 / SIDE as f32);
        let (mut sum, mut force, mut k) = (0.0, 1.0, 4u32);
        for o in 0..7 {
            sum += force * texture::noise(900 + o, x * k as f32, y * k as f32, k);
            (force, k) = (force * 0.52, k * 2);
        }
        sum
    };
    let v: Vec<f32> = (0..SIDE * SIDE).map(at).collect();
    let mut order: Vec<u32> = (0..v.len() as u32).collect();
    order.sort_unstable_by(|a, b| v[*a as usize].total_cmp(&v[*b as usize]));
    let mut out = v;
    for (rank, i) in order.iter().enumerate() {
        out[*i as usize] = rank as f32 / (SIDE * SIDE - 1) as f32;
    }
    out
});

/// Le même nuage, sans ses détails.
static HAZE: LazyLock<Vec<f32>> = LazyLock::new(|| {
    const R: usize = 6;
    let mut v = CLOUD.clone();
    // Deux passes dans chaque sens ; l'image est tournée entre chaque.
    for _ in 0..4 {
        let mut out = vec![0.0; v.len()];
        for y in 0..SIDE {
            let row = &v[y * SIDE..(y + 1) * SIDE];
            let mut sum: f32 = (0..=2 * R).map(|i| row[(SIDE + i - R) % SIDE]).sum();
            for x in 0..SIDE {
                out[x * SIDE + y] = sum / (2 * R + 1) as f32;
                sum += row[(x + R + 1) % SIDE] - row[(SIDE + x - R) % SIDE];
            }
        }
        v = out;
    }
    v
});

/// Valeur du nuage ; 1 en x ou en y fait tout le tour.
fn cloud(x: f32, y: f32) -> f32 {
    read(&CLOUD, x, y)
}

fn haze(x: f32, y: f32) -> f32 {
    read(&HAZE, x, y)
}

/// Les fibres d'un papier, autour de 0. L'unité est le petit côté de l'image.
fn fiber(x: f32, y: f32) -> f32 {
    let (u, v) = (x * 0.93 + y * 0.17, y * 0.93 - x * 0.17);
    cloud(u, v) - haze(u, v)
}

fn read(c: &[f32], x: f32, y: f32) -> f32 {
    let (x, y) = (x * SIDE as f32, y * SIDE as f32);
    let (fx, fy) = (x.floor(), y.floor());
    let (u, v) = (x - fx, y - fy);
    let turn = |i: i32| (i & (SIDE as i32 - 1)) as usize;
    let (i, j) = (fx as i32, fy as i32);
    let at = |i: i32, j: i32| c[turn(j) * SIDE + turn(i)];
    let (a, b) = (at(i, j) + (at(i + 1, j) - at(i, j)) * u, at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * u);
    a + (b - a) * v
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Part de `x` entre `a` et `b`, entre 0 et 1.
fn part(x: f32, a: f32, b: f32) -> f32 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Départ et arrivée très lents, milieu très rapide.
fn rush(t: f32) -> f32 {
    if t < 0.5 { 8.0 * t.powi(4) } else { 1.0 - 8.0 * (1.0 - t).powi(4) }
}

/// Remplit une image ligne par ligne, sur tous les cœurs.
fn rows(pm: &mut Pixmap, f: impl Fn(usize, &mut [u8]) + Sync) {
    let (w, h) = (pm.width() as usize * 4, pm.height() as usize);
    let many = h.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get())).max(16);
    std::thread::scope(|sc| {
        for (n, block) in pm.data_mut().chunks_mut(many * w).enumerate() {
            let f = &f;
            sc.spawn(move || block.chunks_exact_mut(w).enumerate().for_each(|(y, row)| f(n * many + y, row)));
        }
    });
}

/// Une grandeur qui varie doucement dans l'image, calculée en petit puis étalée. L'unité est le petit côté.
struct Soft {
    w: usize,
    v: Vec<[f32; 3]>,
    unit: f32,
}

impl Soft {
    fn new(w: u32, h: u32, cells: f32, f: impl Fn(f32, f32) -> [f32; 3] + Sync) -> Soft {
        let unit = (w.min(h) as f32 / cells).max(1.0);
        let (gw, gh) = ((w as f32 / unit) as usize + 2, (h as f32 / unit) as usize + 2);
        let m = w.min(h) as f32;
        let mut v = vec![[0.0; 3]; gw * gh];
        let many = gh.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get())).max(8);
        std::thread::scope(|sc| {
            for (n, block) in v.chunks_mut(many * gw).enumerate() {
                let f = &f;
                sc.spawn(move || {
                    for (i, d) in block.iter_mut().enumerate() {
                        *d = f((i % gw) as f32 * unit / m, (n * many + i / gw) as f32 * unit / m);
                    }
                });
            }
        });
        Soft { w: gw, v, unit }
    }

    /// Les valeurs d'une ligne de l'image.
    fn row(&self, y: usize, n: usize) -> Vec<[f32; 3]> {
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];
        let v = y as f32 / self.unit;
        let j = v as usize;
        let line: Vec<[f32; 3]> = (0..self.w).map(|i| mix(self.v[j * self.w + i], self.v[(j + 1) * self.w + i], v - j as f32)).collect();
        (0..n)
            .map(|x| {
                let u = x as f32 / self.unit;
                mix(line[u as usize], line[u as usize + 1], u - u.floor())
            })
            .collect()
    }
}

/// Indice d'un pixel quand l'image se reflète à ses bords.
fn mirror(v: i32, n: i32) -> usize {
    if v >= 0 && v < n {
        return v as usize;
    }
    let m = v.rem_euclid(2 * n);
    (if m < n { m } else { 2 * n - 1 - m }) as usize
}

/// Dépasse un peu son but, puis y revient.
fn over(t: f32) -> f32 {
    let t = t - 1.0;
    1.0 + 2.4 * t.powi(3) + 1.4 * t * t
}

fn put(d: &mut [u8], v: [f32; 4]) {
    d[3] = (v[3] + 0.5).clamp(0.0, 255.0) as u8;
    for c in 0..3 {
        d[c] = ((v[c] + 0.5).max(0.0) as u8).min(d[3]);
    }
}

fn get(s: &[u8]) -> [f32; 4] {
    [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32]
}

/// De la sortie vers l'image : `[a, b, c, d, e, f]` donne `(a x + b y + c, d x + e y + f)`.
type View = [f32; 6];

/// Image tournée de `angle` (en degrés), agrandie et décalée, autour de son centre.
fn view(w: f32, h: f32, angle: f32, zoom: f32, dx: f32, dy: f32) -> View {
    let (s, c) = (-angle.to_radians()).sin_cos();
    let (s, c) = (s / zoom, c / zoom);
    let (x, y) = (w / 2.0 + dx, h / 2.0 + dy);
    [c, -s, w / 2.0 - c * x + s * y, s, c, h / 2.0 - s * x - c * y]
}

/// Moyenne de plusieurs vues d'une image dont les bords se reflètent. `split` écarte le rouge et le bleu.
fn warp(src: &Pixmap, views: &[View], split: (f32, f32)) -> Pixmap {
    let (w, h) = (src.width() as i32, src.height() as i32);
    let (d, one) = (src.data(), views.len() == 1);
    let at = |x: f32, y: f32| -> [f32; 4] {
        if !one {
            let i = (mirror(y.floor() as i32, h) * w as usize + mirror(x.floor() as i32, w)) * 4;
            return get(&d[i..i + 4]);
        }
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (u, v) = (x - i, y - j);
        let px = |i: i32, j: i32| {
            let k = (mirror(j, h) * w as usize + mirror(i, w)) * 4;
            get(&d[k..k + 4])
        };
        let (i, j) = (i as i32, j as i32);
        let (a, b, c, e) = (px(i, j), px(i + 1, j), px(i, j + 1), px(i + 1, j + 1));
        std::array::from_fn(|k| lerp(lerp(a[k], b[k], u), lerp(c[k], e[k], u), v))
    };
    let mut out = Pixmap::new(src.width(), src.height()).unwrap();
    let share = 1.0 / views.len() as f32;
    rows(&mut out, |y, row| {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut sum = [0.0; 4];
            for m in views {
                let (u, v) = (m[0] * fx + m[1] * fy + m[2], m[3] * fx + m[4] * fy + m[5]);
                let c = at(u, v);
                let c = if split == (0.0, 0.0) { c } else { [at(u + split.0, v + split.1)[0], c[1], at(u - split.0, v - split.1)[2], c[3]] };
                (0..4).for_each(|k| sum[k] += c[k]);
            }
            put(px, sum.map(|v| v * share));
        }
    });
    out
}

/// Pose une image entière dans un quadrilatère, coins dans l'ordre haut-gauche, haut-droit, bas-droit, bas-gauche.
/// `part` : le morceau de l'image, entre 0 et 1. Sans image, du papier. `light` assombrit, de gauche à droite.
fn plate(dst: &mut Pixmap, src: Option<&Pixmap>, piece: [f32; 4], to: [(f32, f32); 4], light: (f32, f32)) {
    let (x0, x1) = to.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
    let (y0, y1) = to.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    if x1 - x0 < 0.5 || y1 - y0 < 0.5 {
        return;
    }
    // Du carré unité vers le quadrilatère, puis l'inverse.
    let [(ax, ay), (bx, by), (cx, cy), (dx, dy)] = to;
    let (sx, sy) = (ax - bx + cx - dx, ay - by + cy - dy);
    let (d1x, d2x, d1y, d2y) = (bx - cx, dx - cx, by - cy, dy - cy);
    let det = d1x * d2y - d2x * d1y;
    if det.abs() < 1e-6 {
        return;
    }
    let (g, i) = ((sx * d2y - d2x * sy) / det, (d1x * sy - sx * d1y) / det);
    let m = [bx - ax + g * bx, dx - ax + i * dx, ax, by - ay + g * by, dy - ay + i * dy, ay, g, i, 1.0];
    let inv = [
        m[4] * m[8] - m[5] * m[7], m[2] * m[7] - m[1] * m[8], m[1] * m[5] - m[2] * m[4],
        m[5] * m[6] - m[3] * m[8], m[0] * m[8] - m[2] * m[6], m[2] * m[3] - m[0] * m[5],
        m[3] * m[7] - m[4] * m[6], m[1] * m[6] - m[0] * m[7], m[0] * m[4] - m[1] * m[3],
    ];
    let turn = if det < 0.0 { 1.0 } else { -1.0 };
    let sides: [(f32, f32, f32); 4] = std::array::from_fn(|k| {
        let (p, q) = (to[k], to[(k + 1) % 4]);
        let len = (q.0 - p.0).hypot(q.1 - p.1).max(1e-3);
        let (nx, ny) = (-(q.1 - p.1) / len * turn, (q.0 - p.0) / len * turn);
        (nx, ny, -(nx * p.0 + ny * p.1))
    });
    let (w, h) = (dst.width() as f32, dst.height() as f32);
    let (left, right) = ((x0 - 1.0).max(0.0) as usize, (x1 + 1.0).within(0.0, w) as usize);
    let (top, bottom) = ((y0 - 1.0).max(0.0) as usize, (y1 + 1.0).within(0.0, h) as usize);
    let grain = 1.0 / w.min(h);
    rows(dst, |y, row| {
        if y < top || y >= bottom {
            return;
        }
        for x in left..right.max(left) {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cover = sides.iter().fold(1.0f32, |a, s| a.min(s.0 * fx + s.1 * fy + s.2 + 0.5));
            if cover <= 0.0 {
                continue;
            }
            let z = inv[6] * fx + inv[7] * fy + inv[8];
            let u = ((inv[0] * fx + inv[1] * fy + inv[2]) / z).clamp(0.0, 1.0);
            let v = ((inv[3] * fx + inv[4] * fy + inv[5]) / z).clamp(0.0, 1.0);
            let c = match src {
                Some(s) => {
                    let (sw, sh) = (s.width() as i32, s.height() as i32);
                    let (px, py) = (lerp(piece[0], piece[2], u) * sw as f32 - 0.5, lerp(piece[1], piece[3], v) * sh as f32 - 0.5);
                    let (i, j) = (px.floor(), py.floor());
                    let (tx, ty) = (px - i, py - j);
                    let at = |i: i32, j: i32| {
                        let k = (j.within(0, sh - 1) * sw + i.within(0, sw - 1)) as usize * 4;
                        get(&s.data()[k..k + 4])
                    };
                    let (i, j) = (i as i32, j as i32);
                    let (a, b, c, e) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
                    std::array::from_fn(|k| lerp(lerp(a[k], b[k], tx), lerp(c[k], e[k], tx), ty))
                }
                None => {
                    let n = 0.97 + 0.16 * fiber(fx * grain, fy * grain);
                    [250.0 * n, 247.0 * n, 239.0 * n, 255.0]
                }
            };
            let k = lerp(light.0, light.1, u);
            let cover = cover.min(1.0);
            let d = &mut row[x * 4..x * 4 + 4];
            let old = get(d);
            put(d, std::array::from_fn(|i| lerp(old[i], if i < 3 { c[i] * k } else { c[i] }, cover)));
        }
    });
}

/// L'ombre douce d'une forme, posée sous elle.
fn shadow(dst: &mut Pixmap, path: &Path, at: Transform, blur: f32, alpha: f32) {
    let f = (blur / 4.0).max(1.0);
    let pad = blur * 2.0;
    let (w, h) = (((dst.width() as f32 + 2.0 * pad) / f) as u32 + 1, ((dst.height() as f32 + 2.0 * pad) / f) as u32 + 1);
    let Some(mut pm) = Pixmap::new(w, h) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(0, 0, 0, 255);
    pm.fill_path(path, &paint, FillRule::Winding, at.post_translate(pad, pad).post_scale(1.0 / f, 1.0 / f), None);
    blur_pixmap(&mut pm, blur / f);
    let paint = PixmapPaint { opacity: alpha, quality: FilterQuality::Bilinear, ..Default::default() };
    dst.draw_pixmap(0, 0, pm.as_ref(), &paint, Transform::from_scale(f, f).post_translate(-pad, -pad), None);
}

fn flat(dst: &mut Pixmap, path: &Path, c: Color, at: Transform) {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(c.r, c.g, c.b, 255);
    dst.fill_path(path, &paint, FillRule::Winding, at, None);
}

/// Une forme remplie par l'image, qui bouge avec elle.
fn filled(dst: &mut Pixmap, path: &Path, src: &Pixmap, at: Transform) {
    let shader = Pattern::new(src.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::identity());
    let paint = Paint { shader, anti_alias: true, ..Default::default() };
    dst.fill_path(path, &paint, FillRule::Winding, at, None);
}

/// Éclaircit vers le blanc.
fn whiten(pm: &mut Pixmap, e: f32) {
    if e > 0.0 {
        let k = (e.min(1.0) * 256.0) as u32;
        pm.data_mut().iter_mut().for_each(|d| *d += ((255 - *d as u32) * k >> 8) as u8);
    }
}

fn mixed(a: Color, b: Color, t: f32) -> Color {
    let f = |a: u8, b: u8| lerp(a as f32, b as f32, t).round() as u8;
    Color { r: f(a.r, b.r), g: f(a.g, b.g), b: f(a.b, b.b), a: 255 }
}

/// Couleur du feu, du rouge sombre au blanc.
fn flame(i: f32) -> [f32; 3] {
    [(2.1 * i).min(1.0), (1.75 * i - 0.42).clamp(0.0, 1.0), (2.2 * i - 1.5).clamp(0.0, 0.85)]
}

// ---------------------------------------------------------------- les passages

impl Pass<'_> {
    pub fn draw(&self) -> Pixmap {
        if self.q <= 0.0 {
            return (self.old)();
        }
        if self.q >= 1.0 {
            return (self.new)();
        }
        use TransitionKind as T;
        match self.kind {
            T::Fire => self.fire(),
            T::Burn => self.burn(),
            T::Flash => self.flash(),
            T::Photo => self.photo(),
            T::Popup => self.popup(),
            T::Tear => self.tear(),
            T::Sheets => self.sheets(),
            T::Unfold => self.unfold(),
            T::Brush => self.brush(),
            T::Sketch => self.sketch(),
            T::Spin => self.spin(),
            T::Rush => self.rush(),
            T::Roll => self.roll(),
            T::Shake => self.shake(),
            T::Glitch => self.glitch(),
            T::Slices => self.slices(),
            T::Pinwheel => self.pinwheel(),
            T::Bands => self.bands(),
            // Celles qui n'existent qu'entre deux scènes : une simple coupe.
            T::Cut | T::Fade | T::Whip | T::Panel | T::Zoom | T::Mosaic | T::Glide | T::Disc => self.live(),
        }
    }

    /// Le plan qu'on voit : l'ancien avant la coupe, le nouveau après.
    fn live(&self) -> Pixmap {
        if self.q < 0.5 { (self.old)() } else { (self.new)() }
    }

    /// Hasard propre à cette transition.
    fn luck(&self, i: u32) -> f32 {
        rnd(self.seed.wrapping_add(6100), i, 3)
    }

    /// Nombre de vues à mélanger pour le flou de vitesse.
    fn views(&self) -> usize {
        if self.quality == Quality::Full { 18 } else { 6 }
    }

    /// La même vue à plusieurs instants de l'ouverture.
    fn during(&self, f: impl Fn(f32) -> View) -> Vec<View> {
        let n = self.views();
        (0..n).map(|k| f((self.q + self.step * (k as f32 / n as f32 - 0.5)).clamp(0.0, 1.0))).collect()
    }

    fn fire(&self) -> Pixmap {
        let (old, mut out) = ((self.old)(), (self.new)());
        let (w, h) = (out.width(), out.height());
        let m = w.min(h) as f32;
        let (tall, t) = (h as f32 / m, self.q * self.dur);
        let (ox, oy) = (self.luck(1), self.luck(2));
        // Le feu prend par le bas, puis partout.
        let ahead = -0.12 + 1.29 * self.q;
        let front = |x: f32, y: f32| ahead - 0.6 * cloud(x * 0.5 + ox, y * 0.5 + oy) - 0.4 * (1.0 - y / tall);
        let soft = Soft::new(w, h, 210.0, |x, y| {
            let d = front(x, y);
            if !(-0.5..0.62).contains(&d) {
                return [d, 0.0, 0.0];
            }
            // Les flammes : ce qui brûle plus bas monte jusqu'ici, en se tordant et en s'effilochant.
            const TALL: usize = 24;
            let front = |x: f32, y: f32| ahead - 0.6 * haze(x * 0.5 + ox, y * 0.5 + oy) - 0.4 * (1.0 - y / tall);
            let sway = (cloud(x * 0.8 + ox, y * 0.5 + t * 0.55) - 0.5) * 0.14;
            let lick = cloud(x * 1.35 + oy, y * 0.62 + t * 1.05) * 0.65 + cloud(x * 3.1 + ox, y * 1.3 + t * 1.7) * 0.35;
            let mut hot = 0.0f32;
            for k in 0..TALL {
                let up = k as f32 / TALL as f32;
                let d = front(x + sway * up, y + up * 0.3);
                hot = hot.max((1.0 - ((d - 0.02) / 0.075).powi(2)).max(0.0) * (1.0 - up));
            }
            [d, (hot * 1.6 - (1.0 - lick) * 1.25).clamp(0.0, 1.0).powf(1.15), (-d.abs() / 0.09).exp()]
        });
        rows(&mut out, |y, row| {
            let line = soft.row(y, w as usize);
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let [d, hot, near] = line[x];
                if d < -0.4 {
                    let i = (y * w as usize + x) * 4;
                    px.copy_from_slice(&old.data()[i..i + 4]);
                    continue;
                }
                let i = (y * w as usize + x) * 4;
                let (a, b) = (get(&old.data()[i..i + 4]), get(px));
                // Le bord noircit avant de céder.
                let char = 1.0 - 0.96 * smooth(d, -0.075, -0.004);
                let open = smooth(d, -0.004, 0.004);
                let ember = (-(d / 0.0075).powi(2)).exp();
                let glow = flame(hot);
                let lit = [near * 0.75, near * 0.3, near * 0.05];
                let hue = [255.0, 140.0, 40.0];
                // La flamme cache ce qu'elle a derrière elle : sur une image claire, elle reste orange.
                let hide = 1.0 - 0.8 * smooth(hot, 0.0, 0.45);
                let base: [f32; 4] = std::array::from_fn(|c| if c < 3 { lerp(a[c] * char, b[c], open) * hide } else { lerp(a[c], b[c], open) });
                let v: [f32; 4] = std::array::from_fn(|c| match c {
                    3 => base[3].max(255.0 * hot.max(ember)),
                    _ => base[c] * (1.0 + lit[c]) + hue[c] * ember * 1.1 + 255.0 * glow[c],
                });
                put(px, v.map(|v| v.min(255.0)));
            }
        });
        self.sparks(&mut out, t);
        out
    }

    /// Étincelles qui montent en dansant.
    fn sparks(&self, out: &mut Pixmap, t: f32) {
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        for i in 0..110 {
            let r = |j| rnd(self.seed.wrapping_add(77), i, j);
            let born = r(0) * 0.85 * self.dur;
            let life = 0.35 + 0.5 * r(1);
            let age = (t - born) / life;
            if !(0.0..1.0).contains(&age) {
                continue;
            }
            let sway = (t * (5.0 + 6.0 * r(2)) + TAU * r(3)).sin() * 0.018 + (r(4) - 0.5) * 0.25 * age;
            let floor = 1.05 - 1.0 * (born / self.dur) * r(5);
            let (x, y) = (r(6) * w + sway * m, floor * h - (0.12 + 0.45 * r(7)) * m * age * 1.4);
            let size = m * (0.0016 + 0.0034 * r(8) * r(8)) * (1.0 - age * 0.6);
            let force = (1.0 - age).sqrt() * (0.7 + 0.3 * (t * 40.0 + 9.0 * r(9)).sin());
            for (k, c) in [(3.6, [150, 40, 6, 90]), (1.0, [255, 196, 96, 255])] {
                let Some(path) = PathBuilder::from_circle(x, y, (size * k).max(0.4)) else { continue };
                let mut paint = Paint { anti_alias: true, blend_mode: BlendMode::Plus, ..Default::default() };
                paint.set_color_rgba8(c[0], c[1], c[2], (c[3] as f32 * force.clamp(0.0, 1.0)) as u8);
                out.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    fn burn(&self) -> Pixmap {
        let mut out = self.live();
        let (w, h) = (out.width(), out.height());
        let m = w.min(h) as f32;
        let (wide, tall) = (w as f32 / m, h as f32 / m);
        let q = self.q;
        let e = if q < 0.5 { (q / 0.5).powf(1.7) } else { ((1.0 - q) / 0.5).powf(1.5) };
        let (ox, oy) = (self.luck(1), self.luck(2));
        let d = self.dir.vec();
        let c = lerp(-0.15, 1.15, q);
        let soft = Soft::new(w, h, 48.0, |x, y| {
            let (u, v) = (x / wide - 0.5, y / tall - 0.5);
            let (along, across) = (u * d.x + v * d.y + 0.5, u * d.y + v * d.x);
            let n = cloud(x * 0.22 + ox + 0.2 * q, y * 0.22 + oy - 0.12 * q);
            let n2 = cloud(x * 0.11 + oy - 0.15 * q, y * 0.11 + ox);
            let pool = (-((along - c + 0.35 * (n2 - 0.5)) / 0.34).powi(2)).exp();
            let i = e * (0.75 * n * n2 + 0.85 * pool * (0.6 + 0.6 * n) - 0.12 * across.abs()) + 1.35 * e.powi(5);
            // Du rouge au blanc, comme une pellicule trop exposée.
            let ramp = [[0.0, 0.0, 0.0], [0.42, 0.02, 0.02], [0.95, 0.2, 0.02], [1.0, 0.6, 0.1], [1.0, 0.92, 0.62], [1.0, 1.0, 0.98]];
            let p = (i * 4.2).clamp(0.0, 4.999);
            std::array::from_fn(|k| lerp(ramp[p as usize][k], ramp[p as usize + 1][k], p.fract()))
        });
        rows(&mut out, |y, row| {
            for (px, l) in row.chunks_exact_mut(4).zip(soft.row(y, w as usize)) {
                let v = get(px);
                let a = 255.0 - (255.0 - v[3]) * (1.0 - l[0]);
                put(px, [0, 1, 2, 3].map(|c| if c == 3 { a } else { 255.0 - (255.0 - v[c]) * (1.0 - l[c]) }));
            }
        });
        out
    }

    fn flash(&self) -> Pixmap {
        let q = self.q;
        let src = self.live();
        let (w, h) = (src.width() as f32, src.height() as f32);
        let zoom = |q: f32| if q < 0.5 { 1.0 + 0.07 * (q / 0.5).powi(3) } else { 1.0 + 0.12 * (2.0 - 2.0 * q).powi(3) };
        let mut out = warp(&src, &[view(w, h, 0.0, zoom(q), 0.0, 0.0)], (0.0, 0.0));
        let e = if q < 0.5 { part(q, 0.3, 0.5).powi(2) } else { (2.0 - 2.0 * q).powf(2.4) };
        // Les clairs partent les premiers.
        rows(&mut out, |_, row| {
            for px in row.chunks_exact_mut(4) {
                let v = get(px);
                let lum = (v[0] + v[1] + v[2]) / 765.0;
                let k = (e * (0.72 + 0.6 * lum)).min(1.0);
                put(px, v.map(|v| lerp(v, 255.0, k)));
            }
        });
        if (0.495..0.505).contains(&q) {
            whiten(&mut out, 1.0);
        }
        out
    }

    fn photo(&self) -> Pixmap {
        let q = self.q;
        let (old, mut out) = ((self.old)(), (self.new)());
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        let set = over(part(q, 0.07, 0.3));
        let gone = part(q, 0.6, 1.0).powi(2);
        // Derrière, le nouveau plan attend dans l'ombre.
        let dim = 1.0 - 0.45 * smooth(q, 0.05, 0.2) * (1.0 - smooth(q, 0.6, 0.95));
        out.data_mut().chunks_exact_mut(4).for_each(|p| (0..3).for_each(|c| p[c] = (p[c] as f32 * dim) as u8));
        let side = if self.luck(3) < 0.5 { -1.0 } else { 1.0 };
        let size = lerp(1.0, 0.7, set);
        let angle = side * (6.0 * set - 1.6 * part(q, 0.3, 0.62) + 26.0 * gone);
        let (dx, dy) = (side * 0.16 * m * gone, (h * 0.5 + (w * 0.5).hypot(h * 0.5) * 0.95) * gone - 0.02 * m * set);
        let rim = 0.05 * m * set.min(1.0);
        let at = Transform::from_translate(-w / 2.0, -h / 2.0).post_scale(size, size).post_rotate(angle).post_translate(w / 2.0 + dx, h / 2.0 + dy);
        let paper = polygon(&[(-rim, -rim), (w + rim, -rim), (w + rim, h + rim * 2.6), (-rim, h + rim * 2.6)]);
        let image = polygon(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
        let (Some(paper), Some(image)) = (paper, image) else { return out };
        if set > 0.0 {
            shadow(&mut out, &paper, at.post_translate(0.0, 0.02 * m), 0.045 * m, 0.55);
            flat(&mut out, &paper, Color::hex(0xFBF9F3), at);
        }
        filled(&mut out, &image, &old, at);
        whiten(&mut out, smooth(q, 0.02, 0.06) * (1.0 - smooth(q, 0.08, 0.3)).powi(2));
        out
    }

    /// Le sujet du plan suivant surgit, découpé, sur le plan actuel ; puis son décor arrive derrière lui.
    fn popup(&self) -> Pixmap {
        const PUNCH: f32 = 1.07;
        let q = self.q;
        let new = (self.new)();
        let (w, h) = (new.width() as f32, new.height() as f32);
        let m = w.min(h);
        if q >= 0.5 {
            let zoom = 1.0 + (PUNCH - 1.0) * (2.0 - 2.0 * q).powi(3);
            return warp(&new, &[view(w, h, 0.0, zoom, 0.0, 0.0)], (0.0, 0.0));
        }
        let mut out = warp(&(self.old)(), &[view(w, h, 0.0, 1.0 + 0.1 * q, 0.0, 0.0)], (0.0, 0.0));
        let dim = 1.0 - 0.24 * smooth(q, 0.02, 0.3);
        out.data_mut().chunks_exact_mut(4).for_each(|p| (0..3).for_each(|c| p[c] = (p[c] as f32 * dim) as u8));
        let come = part(q, 0.03, 0.3);
        if come <= 0.0 {
            return out;
        }
        let side = if self.luck(3) < 0.5 { -1.0 } else { 1.0 };
        let Some((star, [x0, _, x1, y1])) = (self.star)(&new).and_then(|s| seen(&s).map(|b| (s, b))) else {
            // Pas de sujet net : c'est l'image entière qui surgit, comme une photo, puis s'agrandit.
            let (pop, grow) = (over(come), Ease::Smooth.apply(part(q, 0.3, 0.5)));
            let size = lerp(0.62 * pop, PUNCH, grow);
            let rim = 0.035 * m * (1.0 - grow) / size.max(0.05);
            let at = Transform::from_translate(-w / 2.0, -h / 2.0)
                .post_scale(size, size)
                .post_rotate(side * (4.0 + 14.0 * (1.0 - pop)) * (1.0 - grow))
                .post_translate(w / 2.0, h / 2.0 + (1.0 - pop) * 0.4 * h);
            let quad = |r: f32| polygon(&[(-r, -r), (w + r, -r), (w + r, h + r), (-r, h + r)]);
            if let (Some(card), Some(image)) = (quad(rim), quad(0.0)) {
                shadow(&mut out, &card, at.post_translate(0.0, 0.02 * m), 0.05 * m, 0.5);
                flat(&mut out, &card, Color::WHITE, at);
                filled(&mut out, &image, &new, at);
            }
            return out;
        };
        // Il grandit depuis ses pieds, dépasse un peu, et se pose exactement là où il sera dans son plan.
        let pop = over(come);
        let settle = smooth(q, 0.3, 0.5);
        let size = lerp(0.25, 1.0, pop) * lerp(1.0, PUNCH, settle);
        let foot = ((x0 + x1) / 2.0 * w, y1 * h);
        let to = (w / 2.0 + (foot.0 - w / 2.0) * lerp(1.0, PUNCH, settle), h / 2.0 + (foot.1 - h / 2.0) * lerp(1.0, PUNCH, settle));
        let at = Transform::from_translate(-foot.0, -foot.1)
            .post_scale(size, size)
            .post_rotate(side * 10.0 * (1.0 - pop))
            .post_translate(to.0, to.1 + (1.0 - pop) * (h - to.1 + 0.3 * h));
        // Son ombre, qui s'efface au moment où son propre décor arrive.
        let f = (m / 260.0).max(1.0);
        let pad = 0.12 * m / f;
        if let Some(mut dark) = Pixmap::new((w / f + 2.0 * pad) as u32 + 1, (h / f + 2.0 * pad) as u32 + 1) {
            let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
            dark.draw_pixmap(0, 0, (*star).as_ref(), &paint, at.post_scale(1.0 / f, 1.0 / f).post_translate(pad, pad), None);
            dark.data_mut().chunks_exact_mut(4).for_each(|p| p[..3].fill(0));
            blur_pixmap(&mut dark, 0.035 * m / f);
            let paint = PixmapPaint { opacity: 0.6 * (1.0 - smooth(q, 0.4, 0.5)), quality: FilterQuality::Bilinear, ..Default::default() };
            out.draw_pixmap(0, 0, dark.as_ref(), &paint, Transform::from_scale(f, f).post_translate(-pad * f, -pad * f + 0.018 * m), None);
        }
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        out.draw_pixmap(0, 0, (*star).as_ref(), &paint, at, None);
        out
    }

    fn tear(&self) -> Pixmap {
        let q = self.q;
        let (old, mut out) = ((self.old)(), (self.new)());
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        let d = self.dir.vec();
        // `along` : la longueur de la déchirure ; `across` : la largeur à dégager de chaque côté.
        let (along, across) = if d.x != 0.0 { (w, h) } else { (h, w) };
        let at = |u: f32, v: f32| (w / 2.0 + d.x * u - d.y * v, h / 2.0 + d.y * u + d.x * v);
        let n = |k: u32, x: f32| paper::noise(self.seed.wrapping_mul(13).wrapping_add(k), x + 40.0) - 0.5;
        let steps = ((along * 1.5 / (m * 0.0035)) as usize).clamp(60, 1500);
        let line: Vec<(f32, f32, f32)> = (0..=steps)
            .map(|i| {
                let u = along * 1.5 * (i as f32 / steps as f32 - 0.5);
                let x = u / m;
                let v = n(1, x * 1.7) * 0.2 + n(2, x * 6.0) * 0.05 + n(3, x * 26.0) * 0.014 + n(4, x * 110.0) * 0.006;
                let rim = 0.02 + 0.034 * (n(5, x * 4.0) + 0.5) + 0.012 * n(6, x * 34.0) + 0.006 * n(7, x * 120.0);
                (u, v * m, rim.max(0.004) * m)
            })
            .collect();
        let open = Ease::Smooth.apply(part(q, 0.0, 0.6));
        let away = part(q, 0.22, 1.0).powf(2.3);
        // La moitié du dessus cache la tranche blanche de l'autre tant qu'elles se touchent.
        for (side, wide) in [(1.0f32, 1.0f32), (-1.0, 0.3 * smooth(q, 0.0, 0.2))] {
            let far = side * across * 1.6;
            let shape = |rim: f32| {
                let edge = line.iter().map(|p| at(p.0, p.1 - side * p.2 * rim));
                let ends = [at(along * 0.75, far), at(-along * 0.75, far)];
                polygon(&edge.chain(ends).collect::<Vec<_>>())
            };
            // Chaque moitié tourne autour du bout encore attaché, puis s'en va.
            let pivot = at(along * 0.55, 0.0);
            let angle = -side * (9.0 * open + 5.0 * away);
            let go = side * away * (across * 0.5 + along * 0.32 + m * 0.15);
            let (gx, gy) = (-d.y * go, d.x * go);
            let place = Transform::from_translate(-pivot.0, -pivot.1).post_rotate(angle).post_translate(pivot.0 + gx, pivot.1 + gy);
            let (Some(paper), Some(image)) = (shape(wide), shape(0.0)) else { continue };
            shadow(&mut out, &paper, place.post_translate(0.0, 0.008 * m), 0.03 * m * smooth(q, 0.0, 0.15).max(0.05), 0.6);
            flat(&mut out, &paper, Color::hex(0xF6F3EC), place);
            // La tranche du papier, un peu plus sombre du côté de l'image.
            if let Some(core) = shape(wide * 0.42) {
                flat(&mut out, &core, Color::hex(0xE3DED3), place);
            }
            filled(&mut out, &image, &old, place);
        }
        out
    }

    fn sheets(&self) -> Pixmap {
        // Image par image, comme un collage filmé à la main.
        let steps = (self.dur * 15.0).round().max(8.0);
        let q = ((self.q * steps).floor() + 0.5) / steps;
        let mut out = self.live();
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        let c = self.color;
        let (white, kraft) = (Color::hex(0xF5F1E6), Color::hex(0xD8B98C));
        let sheets = [
            (white, 0.8, 0.62, -0.26, -0.27),
            (mixed(c, Color::BLACK, 0.5), 0.86, 0.6, 0.2, 0.28),
            (kraft, 0.7, 0.7, 0.3, -0.24),
            (white, 0.74, 0.66, -0.28, 0.26),
            (mixed(c, Color::WHITE, 0.32), 0.95, 0.72, 0.1, 0.02),
            (c, 1.5, 1.5, 0.0, 0.0),
        ];
        let n = sheets.len() as f32;
        let mut over = Pixmap::new(out.width(), out.height()).unwrap();
        for (i, (c, sw, sh, x, y)) in sheets.into_iter().enumerate() {
            let r = |j: u32| rnd(self.seed.wrapping_add(21), i as u32, j) - 0.5;
            let k = i as f32;
            let come = Ease::Out.apply(part(q, 0.02 + 0.066 * k, 0.12 + 0.066 * k));
            let go = part(q, 0.53 + 0.066 * (n - 1.0 - k), 0.64 + 0.066 * (n - 1.0 - k)).powi(2);
            if come <= 0.0 || go >= 1.0 {
                continue;
            }
            // Elle arrive d'un bord et repart par un autre, en tournant.
            let (from, to) = (TAU * (r(0) + 0.5), TAU * (r(1) + 0.5));
            let far = (w.hypot(h)) * 1.15;
            let (sx, sy) = (from.cos() * (1.0 - come) + to.cos() * go, from.sin() * (1.0 - come) + to.sin() * go);
            let angle = 11.0 * r(2) + 50.0 * r(3) * (1.0 - come) + 60.0 * r(4) * go;
            let Some(path) = paper::torn(crate::geom::Box2::centered(w * sw, h * sh), 0.05 * m, self.seed.wrapping_add(i as u32)) else { continue };
            let Some(inner) = paper::torn(crate::geom::Box2::centered(w * sw - 0.03 * m, h * sh - 0.03 * m), 0.055 * m, self.seed.wrapping_add(50 + i as u32)) else { continue };
            let at = Transform::from_rotate(angle).post_translate(w * (0.5 + x) + sx * far, h * (0.5 + y) + sy * far);
            shadow(&mut over, &path, at.post_translate(0.006 * m, 0.014 * m), 0.03 * m, 0.5);
            flat(&mut over, &path, mixed(c, Color::WHITE, 0.72), at);
            flat(&mut over, &inner, c, at);
        }
        // Le grain du papier, le même pour toutes les feuilles, qui saute à chaque image.
        let hop = rnd(self.seed, (q * steps) as u32, 9);
        rows(&mut over, |y, row| {
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                if px[3] > 0 {
                    let n = 0.98 + 0.26 * fiber(x as f32 / m + hop, y as f32 / m);
                    (0..3).for_each(|c| px[c] = ((px[c] as f32 * n) as u8).min(px[3]));
                }
            }
        });
        out.draw_pixmap(0, 0, over.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        out
    }

    fn unfold(&self) -> Pixmap {
        let q = self.q;
        let (new, mut out) = ((self.new)(), (self.old)());
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        let dim = 1.0 - 0.5 * smooth(q, 0.0, 0.2);
        out.data_mut().chunks_exact_mut(4).for_each(|p| (0..3).for_each(|c| p[c] = (p[c] as f32 * dim) as u8));
        // Une feuille pliée en quatre : elle s'ouvre vers la droite, puis vers le bas, puis remplit l'image.
        let pop = over(part(q, 0.0, 0.16));
        let right = Ease::Smooth.apply(part(q, 0.18, 0.44));
        let down = Ease::Smooth.apply(part(q, 0.44, 0.7));
        let grow = Ease::Smooth.apply(part(q, 0.7, 1.0));
        let size = pop * lerp(0.66, 1.0, grow);
        let (hw, hh) = (w * size / 2.0, h * size / 2.0);
        // Le paquet reste au milieu de l'image pendant qu'il s'ouvre.
        let (ax, ay) = (PI * (1.0 - right), PI * (1.0 - down));
        let (cx, cy) = (lerp(hw / 2.0, 0.0, right), lerp(hh / 2.0, 0.0, down));
        let tilt = (-5.0 * (1.0 - grow) * pop).to_radians();
        let (s, c) = tilt.sin_cos();
        let put_at = |x: f32, y: f32| {
            let (x, y) = (x + cx, y + cy);
            (w / 2.0 + x * c - y * s, h / 2.0 + x * s + y * c)
        };
        let quad = |x0: f32, y0: f32, x1: f32, y1: f32| [put_at(x0, y0), put_at(x1, y0), put_at(x1, y1), put_at(x0, y1)];
        let lift = 0.16;
        let fold = 1.0 - grow;
        let cast = |out: &mut Pixmap, q: [(f32, f32); 4], a: f32| {
            if let Some(p) = polygon(&q) {
                shadow(out, &p, Transform::from_translate(0.0, 0.02 * m), 0.05 * m, a);
            }
        };
        if down <= 0.0 {
            // Le dos de la feuille, et son volet de droite qui tourne.
            cast(&mut out, quad(-hw, -hh, 0.0, 0.0), 0.55 * pop.min(1.0));
            plate(&mut out, None, [0.0; 4], quad(-hw, -hh, 0.0, 0.0), (1.0, 0.95));
            let (x, z) = (ax.cos() * hw, ax.sin() * lift);
            let flap = [put_at(0.0, -hh), put_at(x, -hh * (1.0 + z)), put_at(x, hh * z), put_at(0.0, 0.0)];
            let light = 1.0 - 0.3 * ax.sin();
            plate(&mut out, None, [0.0; 4], flap, (light * 0.93, light));
        } else {
            // La moitié du haut montre déjà l'image ; celle du bas descend et la complète.
            cast(&mut out, quad(-hw, -hh, hw, 0.0), 0.55);
            plate(&mut out, Some(&new), [0.0, 0.0, 1.0, 0.5], quad(-hw, -hh, hw, 0.0), (1.0, 1.0));
            let (y, z) = (ay.cos() * hh, ay.sin() * lift);
            let light = 1.0 - 0.32 * ay.sin();
            let flap = [put_at(-hw, 0.0), put_at(hw, 0.0), put_at(hw * (1.0 + z), y), put_at(-hw * (1.0 + z), y)];
            if y > 0.0 {
                cast(&mut out, flap, 0.4 * (1.0 - z / lift));
                plate(&mut out, Some(&new), [0.0, 0.5, 1.0, 1.0], flap, (light, light));
            } else {
                plate(&mut out, None, [0.0; 4], flap, (light, light * 0.95));
            }
        }
        // Les plis restent un instant.
        if down > 0.5 && fold > 0.0 {
            for (a, b) in [((-hw, 0.0), (hw, 0.0)), ((0.0, -hh), (0.0, hh * if ay.cos() > 0.0 { ay.cos() } else { 0.0 }))] {
                for (off, c, force) in [(0.0f32, 0u8, 0.22f32), (1.0, 255, 0.28)] {
                    let t = 0.0022 * m;
                    let (ox, oy) = if a.0 == b.0 { (off * t, 0.0) } else { (0.0, off * t) };
                    let (p, q) = (put_at(a.0 + ox, a.1 + oy), put_at(b.0 + ox, b.1 + oy));
                    let mut pb = PathBuilder::new();
                    pb.move_to(p.0, p.1);
                    pb.line_to(q.0, q.1);
                    let Some(path) = pb.finish() else { continue };
                    let mut paint = Paint { anti_alias: true, ..Default::default() };
                    paint.set_color_rgba8(c, c, c, (255.0 * force * fold) as u8);
                    out.stroke_path(&path, &paint, &tiny_skia::Stroke { width: t, ..Default::default() }, Transform::identity(), None);
                }
            }
        }
        out
    }

    fn brush(&self) -> Pixmap {
        const PASSES: f32 = 5.0;
        let (new, mut out) = ((self.new)(), (self.old)());
        let (w, h) = (out.width() as f32, out.height() as f32);
        let m = w.min(h);
        let (sin, cos) = (-0.34f32).sin_cos();
        // Le long du geste, et en travers.
        let (long, wide) = ((w * cos.abs() + h * sin.abs()) / m, (w * sin.abs() + h * cos.abs()) / m);
        let (ox, oy) = (self.luck(1), self.luck(2));
        // Instant où le pinceau peint chaque point : un passage après l'autre, en aller-retour.
        let when = |x: f32, y: f32| {
            let (dx, dy) = ((x - w / 2.0) / m, (y - h / 2.0) / m);
            let (u, v) = (dx * cos + dy * sin + long / 2.0, -dx * sin + dy * cos + wide / 2.0);
            let hair = cloud(u * 0.035 + ox, v * 2.6 + oy);
            let fine = cloud(u * 0.09 + oy, v * 7.0 + ox);
            let row = v / wide * PASSES + (cloud(u * 0.22 + ox, v * 0.1) - 0.5) * 0.16 + (hair - 0.5) * 0.3;
            let pass = row.floor().within(0.0, PASSES - 1.0);
            let along = u / long;
            let along = if pass as i32 % 2 == 0 { along } else { 1.0 - along };
            // Le bout du pinceau est inégal, et ses poils secs laissent des traînées qui se comblent plus tard.
            let dry = smooth(fine * 0.55 + hair * 0.45, 0.6, 0.95);
            (pass + along * 1.25 + hair * 0.3 + dry * 0.9) / (PASSES + 1.45)
        };
        let soft = 0.006;
        let light = mixed(self.color, Color::WHITE, 0.35);
        let tone = |c: Color| [c.r as f32, c.g as f32, c.b as f32, 255.0];
        let (light, dark) = (tone(light), tone(self.color));
        let at = |late: f32| lerp(-0.01, 1.02, part(self.q, late, late + 0.7));
        let (first, second, last) = (at(0.0), at(0.05), at(0.28));
        rows(&mut out, |y, row| {
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let t = when(x as f32, y as f32);
                if t > first + soft {
                    continue;
                }
                let on = |edge: f32| smooth(edge - t, -soft, soft);
                let i = (y * new.width() as usize + x) * 4;
                let (a, b) = (get(px), get(&new.data()[i..i + 4]));
                // La peinture garde la trace des poils.
                let ridge = 0.93 + 0.12 * cloud((x as f32 * cos + y as f32 * sin) / m * 0.04, (y as f32 * cos - x as f32 * sin) / m * 3.4);
                let (p, q, r) = (on(first), on(second), on(last));
                put(px, std::array::from_fn(|c| {
                    let k = if c < 3 { ridge } else { 1.0 };
                    lerp(lerp(lerp(a[c], (light[c] * k).min(255.0), p), (dark[c] * k).min(255.0), q), b[c], r)
                }));
            }
        });
        out
    }

    fn sketch(&self) -> Pixmap {
        let q = self.q;
        let old = (q < 0.68).then(|| (self.old)());
        let new = (q > 0.3).then(|| (self.new)());
        let (w, h) = old.as_ref().or(new.as_ref()).map(|p| (p.width(), p.height())).unwrap();
        let m = w.min(h) as f32;
        let ink = |pm: &Option<Pixmap>, on: bool| if on { pm.as_ref().map(drawn) } else { None };
        let (first, second) = (ink(&old, q < 0.68), ink(&new, q > 0.3));
        // Trois gestes : les couleurs s'en vont, le dessin change, les couleurs reviennent.
        let sweeps = [part(q, 0.0, 0.32), part(q, 0.32, 0.66), part(q, 0.66, 1.0)].map(|p| -0.08 + 1.16 * Ease::Smooth.apply(p));
        let (ox, oy) = (self.luck(1), self.luck(2));
        let grain = 1.0 / m;
        let mut out = Pixmap::new(w, h).unwrap();
        rows(&mut out, |y, row| {
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let i = y * w as usize + x;
                let (u, v) = (x as f32 * grain, y as f32 * grain);
                // Des traits serrés, en biais : le bord avance comme une main qui hachure.
                let lean = (x as f32 / w as f32 + y as f32 / h as f32) / 2.0;
                let hatch = cloud((u - v) * 1.9 + ox, (u + v) * 0.12 + oy);
                let order = 0.82 * lean + 0.18 * hatch;
                let [gone, next, back] = sweeps.map(|s| smooth(s, order - 0.02, order + 0.02));
                let read = |pm: &Option<Pixmap>| pm.as_ref().map_or([0.0; 4], |p| get(&p.data()[i * 4..i * 4 + 4]));
                let of = |v: &Option<Vec<f32>>| v.as_ref().map_or(0.0, |v| v[i]);
                let line = lerp(of(&first), of(&second), next);
                let paper = 0.98 + 0.12 * fiber(u, v);
                let tooth = 0.72 + 0.5 * cloud(u * 2.3 + 0.3, v * 2.3);
                let k = 1.0 - (line * tooth).min(1.0) * 0.86;
                let page = [250.0 * paper * k, 247.0 * paper * k, 240.0 * paper * (k * 0.97 + 0.03), 255.0];
                let (a, b) = (read(&old), read(&new));
                put(px, std::array::from_fn(|c| lerp(lerp(a[c], page[c], gone), b[c], back)));
            }
        });
        out
    }

    fn spin(&self) -> Pixmap {
        let src = self.live();
        let (w, h) = (src.width() as f32, src.height() as f32);
        let way = if matches!(self.dir, Dir::Left | Dir::Up) { -1.0 } else { 1.0 };
        // Un demi-tour en tout, coupé en son milieu, là où tout est flou.
        let at = |q: f32| {
            let q = if self.q < 0.5 { q.min(0.4999) } else { q.max(0.5) };
            let e = rush(q);
            let angle = if q < 0.5 { 180.0 * e } else { 180.0 * (e - 1.0) };
            view(w, h, way * angle, 1.0 + 0.55 * (PI * e).sin(), 0.0, 0.0)
        };
        warp(&src, &self.during(at), (0.0, 0.0))
    }

    fn rush(&self) -> Pixmap {
        let src = self.live();
        let (w, h) = (src.width() as f32, src.height() as f32);
        let out = matches!(self.dir, Dir::Down | Dir::Right);
        // On fonce dans l'ancien plan ; le nouveau arrive de loin et se pose. À l'envers, on recule.
        let at = |q: f32| {
            let q = if self.q < 0.5 { q.min(0.4999) } else { q.max(0.5) };
            let e = rush(q);
            let z = if q < 0.5 { 2.0 * e } else { 2.0 * e - 2.0 };
            let z = (if out { -z } else { z } * 1.25).exp();
            view(w, h, 0.0, z, 0.0, 0.0)
        };
        warp(&src, &self.during(at), (0.0, 0.0))
    }

    fn roll(&self) -> Pixmap {
        const TURNS: f32 = 3.0;
        let (old, new) = ((self.old)(), (self.new)());
        let (w, h) = (old.width() as usize, old.height() as usize);
        let d = self.dir.vec();
        let n = self.views() * 2;
        // Petit élan à l'arrivée, comme un rouleau qui s'arrête.
        let at = |q: f32| TURNS * (rush(q) + 0.012 * part(q, 0.6, 1.0).mul_add(PI, 0.0).sin() * part(q, 0.55, 0.8));
        let spots: Vec<f32> = (0..n).map(|k| at((self.q + self.step * 1.2 * (k as f32 / n as f32 - 0.5)).clamp(0.0, 1.0))).collect();
        let long = if d.x != 0.0 { w } else { h };
        let back = d.x + d.y > 0.0;
        // Position dans le rouleau, en pixels : quelle image, et quel endroit de cette image.
        let find = |spot: f32, p: usize| {
            let v = spot * long as f32 + if back { (long - 1 - p) as f32 } else { p as f32 };
            let v = (v.round().max(0.0) as usize).min((TURNS as usize + 1) * long - 1);
            let (tile, r) = (v / long, v % long);
            (if tile % 2 == 0 { &old } else { &new }, if back { long - 1 - r } else { r })
        };
        let mut out = Pixmap::new(w as u32, h as u32).unwrap();
        let share = 1.0 / n as f32;
        rows(&mut out, |y, row| {
            let mut sum = vec![0.0f32; w * 4];
            for s in &spots {
                if d.x == 0.0 {
                    let (pm, r) = find(*s, y);
                    sum.iter_mut().zip(&pm.data()[r * w * 4..(r + 1) * w * 4]).for_each(|(s, v)| *s += *v as f32);
                    continue;
                }
                for x in 0..w {
                    let (pm, r) = find(*s, x);
                    let i = (y * w + r) * 4;
                    sum[x * 4..x * 4 + 4].iter_mut().zip(&pm.data()[i..i + 4]).for_each(|(s, v)| *s += *v as f32);
                }
            }
            row.iter_mut().zip(&sum).for_each(|(d, s)| *d = (s * share + 0.5) as u8);
        });
        out
    }

    fn shake(&self) -> Pixmap {
        let src = self.live();
        let (w, h) = (src.width() as f32, src.height() as f32);
        let m = w.min(h);
        // L'élan avant le choc, puis les secousses qui s'éteignent.
        let force = |q: f32| if q < 0.5 { 0.4 * (q / 0.5).powi(3) } else { (2.0 - 2.0 * q).powf(1.7) };
        let jolt = |k: u32, q: f32| 2.0 * paper::noise(self.seed.wrapping_add(300 + k), q * self.dur * 17.0) - 1.0;
        let at = |q: f32| {
            let q = if self.q < 0.5 { q.min(0.4999) } else { q.max(0.5) };
            let f = force(q);
            view(w, h, 7.0 * f * jolt(0, q), 1.0 + 0.34 * f, 0.24 * m * f * jolt(1, q), 0.24 * m * f * jolt(2, q))
        };
        let f = force(self.q);
        let mut out = warp(&src, &self.during(at), (0.016 * m * f, 0.004 * m * f));
        whiten(&mut out, if self.q >= 0.5 { 0.5 * part(self.q, 0.68, 0.5).powi(2) } else { 0.0 });
        out
    }

    fn glitch(&self) -> Pixmap {
        let q = self.q;
        let tick = (q * self.dur * 18.0) as u32;
        let force = (PI * q).sin().powf(0.8) * smooth(q, 0.0, 0.12) * (1.0 - smooth(q, 0.86, 1.0));
        let (old, new) = ((self.old)(), (self.new)());
        let (w, h) = (old.width() as usize, old.height() as usize);
        let m = w.min(h) as f32;
        let r = |i: u32, j: u32| rnd(self.seed.wrapping_add(tick.wrapping_mul(131)), i, j);
        // Des bandes de hauteurs inégales, refaites à chaque sursaut.
        let mut bands = Vec::new();
        let mut y = 0.0;
        while y < h as f32 {
            let i = bands.len() as u32;
            let tall = m * lerp(0.008, 0.16, r(i, 0).powi(2));
            let jump = if r(i, 1) < 0.25 + 0.4 * force { (r(i, 2) - 0.5) * 0.55 * m * force } else { 0.0 };
            let late = q + (r(i, 3) - 0.5) * 0.45 * smooth(force, 0.2, 0.9);
            let split = m * force * (0.007 + if r(i, 4) < 0.3 { 0.045 * r(i, 5) } else { 0.0 });
            let odd = r(i, 6) < 0.07 * force;
            bands.push(((y + tall) as usize, jump, late >= 0.5, split, odd));
            y += tall.max(1.0);
        }
        let mut out = Pixmap::new(w as u32, h as u32).unwrap();
        let comb = (m / 270.0).max(1.0);
        rows(&mut out, |y, row| {
            let b = bands[bands.partition_point(|b| b.0 <= y).min(bands.len() - 1)];
            let src = &if b.2 { &new } else { &old }.data()[y * w * 4..(y + 1) * w * 4];
            let at = |x: f32, c: usize| src[mirror(x as i32, w as i32) * 4 + c] as f32;
            let dark = 1.0 - 0.22 * force * if (y as f32 / comb) as u32 % 2 == 0 { 1.0 } else { 0.0 };
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let x = x as f32 - b.1 + 0.5;
                let v = [at(x + b.3, 0), at(x, 1), at(x - b.3, 2), at(x, 3)];
                // Quelques bandes tournent au négatif bleu et rose.
                let v = if b.4 { if b.0 % 2 == 0 { [v[1] * 0.35, v[0] * 0.55 + 90.0, 255.0 - v[2] * 0.25, v[3]] } else { [255.0 - v[1] * 0.3, v[0] * 0.3, v[2] * 0.4 + 110.0, v[3]] } } else { v };
                put(px, [v[0] * dark, v[1] * dark, v[2] * dark, v[3]]);
            }
        });
        out
    }

    fn slices(&self) -> Pixmap {
        const N: usize = 5;
        let (old, new) = ((self.old)(), (self.new)());
        let (w, h) = (old.width() as usize, old.height() as usize);
        let d = self.dir.vec();
        let upright = d.x == 0.0;
        let (long, wide) = if upright { (h, w) } else { (w, h) };
        let first = d.x + d.y > 0.0;
        let n = self.views();
        // Une bande sur deux part dans l'autre sens, chacune un peu après sa voisine.
        let moves: Vec<Vec<f32>> = (0..N)
            .map(|i| {
                let late = 0.075 * i as f32;
                let sign = if (i % 2 == 0) == first { 1.0 } else { -1.0 };
                (0..n)
                    .map(|k| {
                        let q = (self.q + self.step * (k as f32 / n as f32 - 0.5)).clamp(0.0, 1.0);
                        sign * rush(part(q, late, late + 1.0 - 0.075 * (N - 1) as f32)) * long as f32
                    })
                    .collect()
            })
            .collect();
        let share = 1.0 / n as f32;
        let mut out = Pixmap::new(w as u32, h as u32).unwrap();
        rows(&mut out, |y, row| {
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let (a, b) = if upright { (y, x) } else { (x, y) };
                let mut sum = [0.0f32; 4];
                for m in &moves[(b * N / wide).min(N - 1)] {
                    let v = a as i32 - m.round() as i32;
                    let (pm, v) = if v >= 0 && v < long as i32 { (&old, v) } else { (&new, v.rem_euclid(long as i32)) };
                    let i = if upright { v as usize * w + x } else { y * w + v as usize } * 4;
                    (0..4).for_each(|c| sum[c] += pm.data()[i + c] as f32);
                }
                put(px, sum.map(|v| v * share));
            }
        });
        out
    }

    fn pinwheel(&self) -> Pixmap {
        const BLADES: f32 = 4.0;
        let (old, mut out) = ((self.old)(), (self.new)());
        let (w, h) = (out.width() as usize, out.height() as usize);
        let way = if matches!(self.dir, Dir::Left | Dir::Up) { -1.0 } else { 1.0 };
        let e = Ease::Smooth.apply(self.q);
        // Chaque pale tire derrière elle un liseré de couleur puis un liseré blanc.
        let trim = 0.13 * (PI * e).sin();
        let turn = 0.5 * e;
        let c = [self.color.r as f32, self.color.g as f32, self.color.b as f32, 255.0];
        rows(&mut out, |y, row| {
            let dy = y as f32 + 0.5 - h as f32 / 2.0;
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let dx = x as f32 + 0.5 - w as f32 / 2.0;
                let at = ((dy.atan2(dx) * way / TAU + 0.25) * BLADES - turn).rem_euclid(1.0);
                // Longueur d'un pixel dans cette mesure : le bord reste net, sans escalier.
                let one = BLADES / (TAU * dx.hypot(dy).max(0.5));
                let past = |edge: f32| ((edge - at) / one + 0.5).clamp(0.0, 1.0) * if edge > 0.0 { 1.0 } else { 0.0 };
                // L'autre bord de la pale, là où elle rejoint la précédente.
                let seam = (at / one + 0.5).clamp(0.0, 1.0);
                let i = (y * w + x) * 4;
                let (a, b) = (get(&old.data()[i..i + 4]), get(px));
                let (p, q, r) = (past(e - trim), past(e - trim * 0.5), past(e));
                let v: [f32; 4] = std::array::from_fn(|k| lerp(lerp(lerp(a[k], c[k], r), 255.0, q), b[k], p));
                put(px, std::array::from_fn(|k| lerp(if e > 0.98 { b[k] } else { a[k] }, v[k], seam)));
            }
        });
        out
    }

    fn bands(&self) -> Pixmap {
        let q = self.q;
        let mut out = self.live();
        let (w, h) = (out.width() as f32, out.height() as f32);
        let d = self.dir.vec();
        let (along, across) = if d.x != 0.0 { (w, h) } else { (h, w) };
        let slant = across * 0.22;
        let at = |u: f32, v: f32| (w / 2.0 + d.x * u - d.y * v, h / 2.0 + d.y * u + d.x * v);
        let c = self.color;
        let list = [mixed(c, Color::BLACK, 0.55), Color::WHITE, mixed(c, Color::WHITE, 0.45), c];
        let n = list.len();
        for (i, c) in list.into_iter().enumerate() {
            let ease = |p: f32| lerp(-1.0, 1.0, rush(p.powf(0.9))) * (along + slant + 4.0) / 2.0;
            let head = ease(part(q, 0.05 * i as f32, 0.35 + 0.05 * i as f32));
            let last = (n - 1 - i) as f32;
            let tail = ease(part(q, 0.5 + 0.05 * last, 0.85 + 0.05 * last));
            if head - tail < 0.5 {
                continue;
            }
            let (v, s) = (across / 2.0 + 2.0, slant / 2.0);
            if let Some(p) = polygon(&[at(tail - s, -v), at(head - s, -v), at(head + s, v), at(tail + s, v)]) {
                flat(&mut out, &p, c, Transform::identity());
            }
        }
        out
    }
}

/// Ce qui se voit d'une image détourée, de (0, 0) à (1, 1) : gauche, haut, droite, bas.
fn seen(pm: &Pixmap) -> Option<[f32; 4]> {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let step = (w.min(h) / 200).max(1);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step).filter(|x| pm.data()[(y * w + x) * 4 + 3] > 127) {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + step), y1.max(y + step));
        }
    }
    (x1 > x0).then(|| [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32])
}

/// Le même plan au crayon : ses contours, et des hachures dans ses ombres. Entre 0 et 1, la force du trait.
fn drawn(pm: &Pixmap) -> Vec<f32> {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let m = w.min(h) as f32;
    let gray: Vec<f32> = pm.data().chunks_exact(4).map(|p| (0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32 + 255.0 - p[3] as f32) / 255.0).collect();
    let r = (m / 760.0).max(1.0).round() as i32;
    let at = |x: i32, y: i32| gray[y.within(0, h as i32 - 1) as usize * w + x.within(0, w as i32 - 1) as usize];
    let gap = m / 78.0;
    let mut out = vec![0.0f32; w * h];
    let many = h.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get())).max(16);
    std::thread::scope(|sc| {
        for (n, block) in out.chunks_mut(many * w).enumerate() {
            let at = &at;
            sc.spawn(move || {
                for (i, d) in block.iter_mut().enumerate() {
                    let (x, y) = ((i % w) as i32, (n * many + i / w) as i32);
                    let (a, b, c) = (at(x - r, y - r), at(x, y - r), at(x + r, y - r));
                    let (e, f) = (at(x - r, y), at(x + r, y));
                    let (g, j, k) = (at(x - r, y + r), at(x, y + r), at(x + r, y + r));
                    let (gx, gy) = (c + 2.0 * f + k - a - 2.0 * e - g, g + 2.0 * j + k - a - 2.0 * b - c);
                    let edge = smooth(gx.hypot(gy), 0.14, 1.15) * 0.92;
                    let lum = (a + b + c + e + f + g + j + k) / 8.0;
                    let wave = 1.5 * cloud(x as f32 / m * 0.6, y as f32 / m * 0.6);
                    let line = |v: f32| smooth((((v / gap + wave).fract() - 0.5).abs() * 2.0 - 0.45) * 2.0, 0.0, 1.0);
                    let (x, y) = (x as f32 + 4.0 * m, y as f32);
                    let shade = smooth(0.62 - lum, 0.0, 0.5) * 0.62 * line(x + y) + smooth(0.34 - lum, 0.0, 0.34) * 0.6 * line(x - y * 0.8);
                    *d = (edge + shade * 0.8).min(1.0);
                }
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Fill, ImageProps, Kind, Layer, Project, Scene, ShapeKind, ShapeProps, Transition, vec2};
    use crate::render::{Options, render};

    const PASSES: usize = 18;

    fn kinds() -> impl Iterator<Item = (TransitionKind, &'static str)> {
        TransitionKind::ALL.into_iter().filter(|k| k.0.is_pass())
    }

    /// Un fond, et un rectangle dans le coin.
    fn scene(id: u64, back: u32, side: u32) -> Scene {
        let mut s = Scene::new(id, "s", 2.0, Fill::solid(Color::hex(back)));
        let mut l = Layer::new(id * 10, "r", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 400.0, 700.0)), 0.0, 2.0);
        (l.pos, l.fill) = (vec2(200.0, 350.0).into(), Fill::solid(Color::hex(side)));
        s.layers.push(l);
        s
    }

    fn between(t: Transition) -> Project {
        let mut p = Project::empty("t", 1080, 1080);
        p.scenes.extend([scene(1, 0x203040, 0xC04020), scene(2, 0x30A050, 0xE0E0F0)]);
        p.scenes[0].transition = t;
        p.next_id = 500;
        p
    }

    /// Les deux mêmes plans dans une seule scène, l'un après l'autre, sous un calque de transition.
    fn inside(t: Transition) -> Project {
        let mut p = Project::empty("t", 1080, 1080);
        let mut s = Scene::new(1, "s", 4.0, Fill::solid(Color::BLACK));
        for (k, (back, side)) in [(0x203040, 0xC04020), (0x30A050, 0xE0E0F0)].into_iter().enumerate() {
            let (a, b) = (2.0 * k as f64, 2.0 * k as f64 + 2.0);
            for (i, (w, h, c)) in [(1080.0, 1080.0, back), (400.0, 700.0, side)].into_iter().enumerate() {
                let mut l = Layer::new(10 * k as u64 + i as u64 + 2, "r", Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h)), a, b);
                (l.pos, l.fill) = (vec2(w / 2.0, h / 2.0).into(), Fill::solid(Color::hex(c)));
                s.layers.push(l);
            }
        }
        let half = t.dur as f64 / 2.0;
        s.layers.push(Layer::new(90, "t", Kind::Pass(t), 2.0 - half, 2.0 + half));
        p.scenes.push(s);
        p.next_id = 500;
        p
    }

    fn shot(p: &Project, t: f64) -> Pixmap {
        render(p, t, &Options::fit(p, 180))
    }

    /// Écart moyen entre deux images, de 0 à 255.
    fn gap(a: &Pixmap, b: &Pixmap) -> f32 {
        let sum: u64 = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        sum as f32 / a.data().len() as f32
    }

    #[test]
    fn a_passage_leaves_the_old_shot_gently_and_lands_exactly_on_the_new_one() {
        assert_eq!(kinds().count(), PASSES);
        for (kind, name) in kinds() {
            for (dir, _) in Dir::ALL {
                let t = Transition { dir, dur: 1.0, ..Transition::of(kind) };
                let p = between(t);
                let (old, new) = (shot(&p, 0.9), shot(&p, 2.0));
                assert_eq!(gap(&shot(&p, 1.0), &old), 0.0, "{name}");
                assert!(gap(&shot(&p, 1.004), &old) < 4.0, "{name} part d'un coup : {}", gap(&shot(&p, 1.004), &old));
                assert!(gap(&shot(&p, 1.998), &new) < 2.5, "{name} arrive d'un coup : {}", gap(&shot(&p, 1.998), &new));
                // Entre les deux, il se passe quelque chose.
                let far = |t: f64| gap(&shot(&p, t), &old).min(gap(&shot(&p, t), &new));
                let most = (1..10).map(|i| far(1.0 + i as f64 * 0.1)).fold(0.0, f32::max);
                assert!(most > 5.0, "{name} ne se voit pas : {most}");
                assert_eq!(shot(&p, 1.4).data(), shot(&p, 1.4).data(), "{name} : toujours la même image");
            }
        }
    }

    #[test]
    fn a_passage_layer_does_the_same_on_a_cut_inside_a_scene() {
        for (kind, name) in kinds() {
            let t = Transition { dur: 1.0, ..Transition::of(kind) };
            let (p, bare) = (inside(t.clone()), {
                let mut p = inside(t);
                p.scenes[0].layers.pop();
                p
            });
            assert_eq!(shot(&p, 1.45).data(), shot(&bare, 1.45).data(), "{name}");
            assert_eq!(shot(&p, 2.55).data(), shot(&bare, 2.55).data(), "{name}");
            assert!(gap(&shot(&p, 1.504), &shot(&bare, 1.504)) < 4.0, "{name}");
            assert!(gap(&shot(&p, 2.498), &shot(&bare, 2.498)) < 2.5, "{name}");
            let worst = (0..20).map(|i| gap(&shot(&p, 1.52 + i as f64 * 0.05), &shot(&bare, 1.52 + i as f64 * 0.05))).fold(0.0, f32::max);
            assert!(worst > 6.0, "{name} ne se voit pas : {worst}");
        }
    }

    #[test]
    fn what_is_above_a_passage_layer_stays_still() {
        let mut p = inside(Transition { dur: 1.0, ..Transition::of(TransitionKind::Spin) });
        let mut l = Layer::new(91, "titre", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 200.0, 200.0)), 0.0, 4.0);
        (l.pos, l.fill) = (vec2(540.0, 540.0).into(), Fill::solid(Color::hex(0xFFEE00)));
        p.scenes[0].layers.push(l);
        for t in [1.6, 1.95, 2.05, 2.4] {
            let c = shot(&p, t).pixel(90, 90).unwrap();
            assert_eq!((c.red(), c.green(), c.blue()), (0xFF, 0xEE, 0), "{t}");
        }
    }

    #[test]
    fn a_passage_keeps_an_empty_background_empty() {
        for (kind, name) in kinds() {
            let mut p = between(Transition { dur: 1.0, ..Transition::of(kind) });
            for s in &mut p.scenes {
                s.layers[0].pos = vec2(100.0, 540.0).into();
            }
            let o = Options { transparent: true, ..Options::fit(&p, 120) };
            for t in [1.1, 1.5, 1.9] {
                let pm = render(&p, t, &o);
                assert!(pm.data().chunks_exact(4).all(|c| c[..3].iter().all(|v| *v <= c[3])), "{name} : couleurs hors de leur opacité");
            }
        }
    }

    #[test]
    fn a_popup_shows_the_next_subject_before_its_background() {
        let mut p = between(Transition { dur: 1.0, ..Transition::of(TransitionKind::Popup) });
        // Un objet déjà détouré : un disque bleu dans une image vide.
        let mut pm = Pixmap::new(400, 400).unwrap();
        let path = PathBuilder::from_circle(200.0, 200.0, 150.0).unwrap();
        flat(&mut pm, &path, Color::hex(0x1030F0), Transform::identity());
        p.assets.insert(77, Arc::new(Asset::plain(pm)));
        let mut l = Layer::new(78, "objet", Kind::Image(ImageProps::new(77, vec2(800.0, 800.0))), 0.0, 2.0);
        l.pos = vec2(540.0, 540.0).into();
        p.scenes[1].layers.push(l);
        let at = |t: f64, x: u32, y: u32| {
            let c = shot(&p, t).pixel(x, y).unwrap();
            [c.red(), c.green(), c.blue()]
        };
        // Juste avant la coupe : l'objet est à sa place, mais autour c'est encore l'ancien plan.
        assert_eq!(at(1.49, 90, 90), [0x10, 0x30, 0xF0]);
        let corner = at(1.49, 6, 6);
        assert!(corner[0] > 2 * corner[1], "l'ancien décor, un peu assombri : {corner:?}");
        // Juste après : son décor est arrivé, et l'objet n'a pas sauté.
        assert_eq!(at(1.51, 90, 90), [0x10, 0x30, 0xF0]);
        assert_eq!(at(1.51, 6, 6), [0xE0, 0xE0, 0xF0]);
    }

    #[test]
    fn a_popup_takes_the_people_already_cut_out_in_front_of_a_photo() {
        use crate::render::posters;
        let t = crate::templates::ALL.iter().find(|t| t.name == "Campus en pop-up").unwrap();
        for (a, _) in crate::Aspect::ALL {
            let p = (t.build)(a);
            let o = Options::fit(&p, 200);
            // Rien à chercher : dès la première image, la personne surgit sans attendre et sans cadre blanc.
            assert!(posters(&p, &o).is_empty(), "{a:?}");
            let cut = p.scenes[0].duration;
            let white = |t: f64| shot(&p, t).pixels().iter().filter(|c| c.red() > 250 && c.green() > 250 && c.blue() > 250).count();
            assert!(white(cut - 0.15) < 160, "{a:?} : {}", white(cut - 0.15));
        }
    }

    #[test]
    fn an_export_looks_for_the_subject_of_every_popup_first() {
        use crate::render::posters;
        let mut p = between(Transition::of(TransitionKind::Popup));
        let bytes = include_bytes!("../assets/pictures/visage1.jpg");
        p.assets.insert(77, Arc::new(Asset::decode("photo", bytes.to_vec()).unwrap()));
        let mut l = Layer::new(78, "photo", Kind::Image(ImageProps::new(77, vec2(1080.0, 1620.0))), 0.0, 2.0);
        l.pos = vec2(540.0, 540.0).into();
        p.scenes[1].layers.push(l);
        let o = Options::fit(&p, 300);
        let all = posters(&p, &o);
        assert_eq!(all.len(), 1);
        assert!(all[0].find_mask().is_some());
        // Le visage est là avant son décor vert, qui n'arrive qu'à la coupe.
        let at = |t: f64| render(&p, t, &o).pixel(12, 12).unwrap();
        let (before, after) = (at(1.49), at(1.51));
        assert!(before.red() > before.green(), "{before:?}");
        assert!(after.green() > after.red(), "{after:?}");
        assert!(posters(&between(Transition::of(TransitionKind::Fire)), &o).is_empty());
    }

    #[test]
    fn a_passage_survives_a_project_file_and_keeps_its_color() {
        let mut t = Transition::of(TransitionKind::Bands);
        t.color = Some(Color::hex(0x123456));
        let mut p = inside(t.clone());
        p.scenes[0].transition = t;
        let back = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(matches!(&back.scenes[0].layers.last().unwrap().kind, Kind::Pass(t) if t.color == Some(Color::hex(0x123456))));
        assert!(back.scenes[0].layers.last().unwrap().still);
        // Un projet d'avant ne parle pas de couleur.
        let old = r#"{"kind":"Whip","dir":"Up","dur":0.35}"#;
        assert_eq!(serde_json::from_str::<Transition>(old).unwrap(), Transition::default());
        assert!(!serde_json::to_string(&Transition::default()).unwrap().contains("color"));
    }
}
