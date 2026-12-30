//! Le même dessin, dans la mémoire de la carte graphique.
//!
//! Les photos, les vidéos, les flous, les ombres et les mélanges y sont calculés. Les formes et les lettres sont
//! tracées par le processeur, seulement là où elles sont, puis envoyées.

use super::surface::{How, Surface};
use super::*;
use crate::gpu::frame::{Frame, P};
use crate::gpu::{Block, Gpu};
use P::{F, I, U};
use std::rc::Rc;

pub(super) struct Sheet {
    f: Rc<Frame>,
    w: u32,
    h: u32,
    /// Rien : la surface est vide.
    buf: Option<Block>,
    /// Formes à tracer, dans l'ordre, par-dessus.
    ink: Vec<(tiny_skia::Path, Shader<'static>, FillRule)>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.buf.take().into_iter().for_each(|b| self.f.give(b));
    }
}

/// Groupes de huit pixels de côté.
fn tiles(w: u32, h: u32) -> (u32, u32) {
    (w.div_ceil(8), h.div_ceil(8))
}

impl Sheet {
    fn new(f: Rc<Frame>, w: u32, h: u32) -> Sheet {
        Sheet { f, w, h, buf: None, ink: Vec::new() }
    }

    fn bytes(&self) -> u64 {
        self.w as u64 * self.h as u64 * 4
    }

    /// La surface devient cette image.
    fn load(&mut self, pm: &Pixmap) {
        self.ink.clear();
        self.buf.take().into_iter().for_each(|b| self.f.give(b));
        let empty = pm.pixels()[0].alpha() == 0 && pm.data().chunks(4096).all(|c| c.iter().all(|v| *v == 0));
        if empty {
            return;
        }
        // Une copie que la carte pourra modifier : ce qu'on envoie ne ressert pas.
        if let (Some(b), Some(d)) = (self.f.send(pm.data()), self.f.clean(self.bytes())) {
            self.step("over", &over(self.w, self.w, (0, 0), (0, 0), (self.w, self.h), 1.0, 0), &d, &b, tiles(self.w, self.h));
            self.buf = Some(d);
        } else {
            self.lost();
        }
    }

    fn lost(&self) {
        self.f.lose();
    }

    fn step(&self, name: &str, set: &[P], dst: &Block, src: &Block, size: (u32, u32)) {
        self.f.step(name, set, dst, src, size);
    }

    /// Trace les formes en attente.
    fn flush(&mut self) {
        if self.ink.is_empty() {
            return;
        }
        let ink = std::mem::take(&mut self.ink);
        let mut b = Box2::EMPTY;
        for (p, ..) in &ink {
            let r = p.bounds();
            b = b.union(&Box2::new(r.left(), r.top(), r.right(), r.bottom()));
        }
        let limit = Box2::new(0.0, 0.0, self.w as f32, self.h as f32);
        let Some((x, y, w, h)) = region(b.grow(1.5), limit) else { return };
        let Some(mut pm) = Pixmap::new(w, h) else { return };
        let at = Transform::from_translate(-x as f32, -y as f32);
        for (path, shader, rule) in ink {
            let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
            pm.fill_path(&path, &paint, rule, at, None);
        }
        self.lay(&pm, x, y, 1.0);
    }

    /// Pose une image faite par le processeur.
    fn lay(&mut self, pm: &Pixmap, x: i32, y: i32, opacity: f32) {
        let Some(b) = self.f.send(pm.data()) else { return self.lost() };
        self.put(&b, (pm.width(), pm.height()), x, y, opacity, 0);
    }

    fn put(&mut self, src: &Block, (sw, sh): (u32, u32), x: i32, y: i32, opacity: f32, mode: u32) {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x as i64 + sw as i64).min(self.w as i64), (y as i64 + sh as i64).min(self.h as i64));
        if x0 as i64 >= x1 || y0 as i64 >= y1 {
            return;
        }
        let size = ((x1 - x0 as i64) as u32, (y1 - y0 as i64) as u32);
        let set = over(self.w, sw, (x0 as u32, y0 as u32), ((x0 - x) as u32, (y0 - y) as u32), size, opacity, mode);
        self.own();
        let Some(d) = &self.buf else { return };
        self.step("over", &set, d, src, tiles(size.0, size.1));
    }

    /// Sa zone de mémoire, réservée au premier geste.
    fn own(&mut self) {
        if self.buf.is_none() {
            self.buf = self.f.clean(self.bytes());
            if self.buf.is_none() {
                self.lost();
            }
        }
    }

    /// Remplace le contenu par le résultat d'un geste qui le lit.
    fn turn(&mut self, name: &str, set: &[P], size: (u32, u32)) {
        let Some(old) = self.buf.take() else { return };
        let Some(new) = self.f.raw(self.bytes()) else { return self.lost() };
        self.step(name, set, &new, &old, size);
        self.f.give(old);
        self.buf = Some(new);
    }

    /// Trois moyennes glissantes de suite, dans chaque sens.
    fn soften(&mut self, half: f32) {
        // Un flou plus large que l'image, sur une image minuscule : le processeur s'en charge.
        if half > 60.0 {
            return self.cpu(&mut |pm| blur_xy(pm, half, half, 3));
        }
        let k = weights(half);
        for (axis, long) in [(0, self.w), (1, self.h)] {
            let (rows, wide, edge) = border(half, long as usize);
            let mut set = vec![U(self.w), U(self.h), U(axis), U(k.len() as u32 - 1), U(rows as u32), U(wide as u32)];
            set.extend(k.iter().chain(&edge).map(|v| F(*v)));
            self.turn("kernel", &set, tiles(self.w, self.h));
        }
    }

    /// L'image réduite `f` fois, avec `margin` pixels vides autour ; seulement sa silhouette si `tint` la colore.
    fn reduced(&mut self, f: usize, margin: usize, tint: Option<Color>) -> Option<Sheet> {
        self.flush();
        let long = |v: u32| (v as usize + 2 * margin).div_ceil(f) as u32;
        let mut out = Sheet::new(self.f.clone(), long(self.w), long(self.h));
        let src = self.buf.as_ref()?;
        let Some(b) = self.f.raw(out.bytes()) else {
            self.lost();
            return None;
        };
        let c = tint.unwrap_or(Color::CLEAR);
        let a = c.a as f32 / 255.0;
        let one = |v: u8| F(v as f32 / 255.0 * a);
        let set = [U(out.w), U(out.h), U(self.w), U(self.h), U(f as u32), U(margin as u32), U(tint.is_some() as u32), one(c.r), one(c.g), one(c.b), F(a)];
        self.step("down", &set, &b, src, tiles(out.w, out.h));
        out.buf = Some(b);
        Some(out)
    }
}

/// Réglages du geste « poser ».
fn over(dw: u32, sw: u32, at: (u32, u32), from: (u32, u32), size: (u32, u32), opacity: f32, mode: u32) -> [P; 10] {
    [U(dw), U(sw), U(at.0), U(at.1), U(from.0), U(from.1), U(size.0), U(size.1), F(opacity.clamp(0.0, 1.0)), U(mode)]
}

/// Moitié droite de trois moyennes glissantes enchaînées, centre compris.
fn weights(half: f32) -> Vec<f32> {
    let h = half.floor() as usize;
    let (part, k) = (half - h as f32, 1.0 / (2.0 * half + 1.0));
    let one: Vec<f32> = (0..2 * h + 3).map(|i| if i == 0 || i == 2 * h + 2 { part * k } else { k }).collect();
    let mix = |a: &[f32], b: &[f32]| {
        let mut out = vec![0f32; a.len() + b.len() - 1];
        for (i, x) in a.iter().enumerate() {
            for (j, y) in b.iter().enumerate() {
                out[i + j] += x * y;
            }
        }
        out
    };
    let all = mix(&mix(&one, &one), &one);
    all[all.len() / 2..].to_vec()
}

/// Les mêmes moyennes près du bord d'une ligne de `n` pixels : nombre de pixels concernés, nombre de poids pour
/// chacun, et ces poids.
fn border(half: f32, n: usize) -> (usize, usize, Vec<f32>) {
    let reach = half.floor() as usize + 1;
    // Une ligne courte a ses deux bords à la fois.
    let rows = if n < 4 * reach { n } else { 2 * reach };
    let wide = n.min(rows + 3 * reach);
    let mut out = Vec::with_capacity(rows * wide);
    // Assez long pour que l'autre bout ne compte pas, sauf s'il compte vraiment.
    let mut a = vec![[0f32; 4]; n.min(wide + 3 * reach)];
    let mut b = a.clone();
    for at in 0..rows {
        a.fill([0.0; 4]);
        a[at] = [1.0; 4];
        for _ in 0..3 {
            box_line(&a, &mut b, half);
            std::mem::swap(&mut a, &mut b);
        }
        out.extend(a[..wide].iter().map(|v| v[0]));
    }
    (rows, wide, out)
}

impl Surface for Sheet {
    fn width(&self) -> u32 {
        self.w
    }
    fn height(&self) -> u32 {
        self.h
    }
    fn blank(&self, w: u32, h: u32) -> Option<Sheet> {
        (w > 0 && h > 0).then(|| Sheet::new(self.f.clone(), w, h))
    }
    fn path(&mut self, path: tiny_skia::Path, shader: Shader<'static>, rule: FillRule) {
        self.ink.push((path, shader, rule));
    }
    fn photo(&mut self, proj: &Proj, asset: &Arc<Asset>, part: [f32; 4], hold: Option<&Homo>, area: Box2, radius: f32, look: &PhotoLook, relief: Option<&Lit>, alpha: f32) {
        self.flush();
        let Some(inv) = proj.inverse() else { return };
        let crossed = !area.corners().iter().all(|c| proj.faces(c.0, c.1));
        let limit = Box2::new(0.0, 0.0, self.w as f32, self.h as f32);
        let Some((x0, y0, w, h)) = region(area.mapped(proj).grow(1.0), limit) else { return };
        let (cx, cy) = area.center();
        let scale = proj.scale_near(cx, cy).max(1e-4);
        let (pw, ph) = (part[2] - part[0], part[3] - part[1]);
        let img = asset.level(scale * area.w() / (pw * asset.image.width() as f32));
        let picture = if relief.is_none() { self.f.gpu.picture(asset, img) } else { None };
        let Some(picture) = picture else {
            // Un relief, ou une photo trop grande pour elle.
            let Some(mut pm) = Pixmap::new(w, h) else { return };
            super::photo(&mut pm, &proj.shifted(-x0 as f32, -y0 as f32), asset, part, hold, area, radius, look, relief, 1.0);
            return self.lay(&pm, x0, y0, alpha);
        };
        self.f.keep(picture.clone());
        let hold = hold.map(|h| h.pixels(img.width() as usize, img.height() as usize).0.map(|v| v as f32));
        let radius = radius.within(0.0, area.w().min(area.h()) / 2.0);
        let treated = look.tone != PhotoTone::Original || look.contrast != 0.0 || look.halftone > 0.0;
        let cell = look.dot.max(2.0);
        let flags = treated as u32 | (hold.is_some() as u32) << 1 | (crossed as u32) << 2;
        let tone = match look.tone {
            PhotoTone::Original => 0,
            PhotoTone::Mono => 1,
            PhotoTone::Duo => 2,
        };
        let mut set = vec![U(self.w), U(img.width()), U(img.height()), U(x0 as u32), U(y0 as u32), U(w), U(h)];
        set.extend(inv.0.map(F));
        set.extend([cx, cy, area.w() / 2.0, area.h() / 2.0, radius, scale, part[0], part[1], pw, ph, area.x0, area.y0, alpha].map(F));
        set.extend([U(flags), U(tone), F(1.0 + look.contrast * 1.6)]);
        set.extend([look.halftone.clamp(0.0, 1.0) * smooth(cell * scale, 1.6, 3.2), std::f32::consts::TAU / cell * std::f32::consts::FRAC_1_SQRT_2, (1.4 / (cell * scale)).clamp(0.05, 0.5)].map(F));
        set.extend([look.dark, look.light].into_iter().flat_map(|c| [c.r, c.g, c.b]).map(|v| F(v as f32)));
        set.extend(hold.unwrap_or_default().map(F));
        let fine = super::finesse(look, scale * area.w() / (pw * img.width() as f32));
        set.extend([fine.0, fine.1].map(F));
        self.own();
        let Some(d) = &self.buf else { return };
        self.step("photo", &set, d, &picture, tiles(w, h));
    }
    fn over(&mut self, x: i32, y: i32, src: &mut Sheet, opacity: f32, mode: BlendMode) {
        self.flush();
        src.flush();
        let mode = match mode {
            BlendMode::Screen => 1,
            BlendMode::Plus => 2,
            BlendMode::Multiply => 3,
            BlendMode::Overlay => 4,
            _ => 0,
        };
        let Some(b) = src.buf.take() else { return };
        self.put(&b, (src.w, src.h), x, y, opacity, mode);
        src.buf = Some(b);
    }
    fn blur(&mut self, radius: f32) {
        self.flush();
        if radius < 0.3 || self.buf.is_none() {
            return;
        }
        let f = shrink(radius, self.w as usize, self.h as usize);
        if f == 1 {
            return self.soften(radius / 2.0);
        }
        let Some(mut small) = self.reduced(f, 0, None) else { return };
        small.soften(radius / f as f32 / 2.0);
        let (Some(b), Some(d)) = (&small.buf, &self.buf) else { return };
        let (w, h) = (self.w, self.h);
        let set = [U(w), U(small.w), U(small.h), U(0), U(0), U(w), U(h), I(0), I(0), I(0), I(0), F(f as f32), F(1.0), U(0), F(0.0)];
        self.step("grow", &set, d, b, tiles(w, h));
    }
    fn streak(&mut self, v: (f32, f32)) {
        self.flush();
        for (axis, v, lines) in [(0, v.0, self.h), (1, v.1, self.w)] {
            if v != 0.0 {
                self.turn("trail", &[U(self.w), U(self.h), U(axis), F(v.abs() / 2.0)], (lines.div_ceil(64), 1));
            }
        }
    }
    fn flash(&mut self, k: f32) {
        self.flush();
        if let Some(d) = &self.buf {
            self.step("dye", &[U(self.w), U(self.h), U(0), F(k)], d, d_none(&self.f).as_ref().unwrap_or(d), tiles(self.w, self.h));
        }
    }
    fn keep(&mut self, path: Option<tiny_skia::Path>) {
        self.flush();
        if self.buf.is_none() {
            return;
        }
        let Some(path) = path else {
            self.buf.take().into_iter().for_each(|b| self.f.give(b));
            return;
        };
        let Some(mut m) = Mask::new(self.w, self.h) else { return };
        m.fill_path(&path, FillRule::Winding, true, Transform::identity());
        let mut data = m.data().to_vec();
        data.resize(data.len().next_multiple_of(4), 0);
        let Some(b) = self.f.send(&data) else { return self.lost() };
        self.step("keep", &[U(self.w), U(self.h)], self.buf.as_ref().unwrap(), &b, tiles(self.w, self.h));
    }
    fn shine(&mut self, s: &Shine, t: f32, x0: f32, x1: f32, h: f32) {
        self.flush();
        let Some((a, b)) = sheen(s, t, x0, x1, h, self.h as f32) else { return };
        let Some(d) = &self.buf else { return };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).max(1e-6);
        let c = [s.color.r, s.color.g, s.color.b, s.color.a].map(|v| F(v as f32 / 255.0));
        let mut set = vec![U(self.w), U(self.h)];
        set.extend(c);
        set.extend([a.0, a.1, dx / l, dy / l].map(F));
        self.step("gleam", &set, d, d_none(&self.f).as_ref().unwrap_or(d), tiles(self.w, self.h));
    }
    fn cutout(&mut self, width: f32, c: Color) {
        self.cpu(&mut |pm| super::cutout(pm, width, c));
    }
    fn tint(&mut self, c: Color) {
        self.flush();
        if let Some(d) = &self.buf {
            let set = [U(self.w), U(self.h), U(1), U(c.r as u32), U(c.g as u32), U(c.b as u32), U(c.a as u32)];
            self.step("dye", &set, d, d_none(&self.f).as_ref().unwrap_or(d), tiles(self.w, self.h));
        }
    }
    fn mean(&mut self, n: usize, draw: &mut dyn FnMut(usize, &mut Sheet)) {
        let Some(sum) = self.f.clean(self.bytes() * 2) else { return self.lost() };
        let count = self.w * self.h;
        let size = (count.min(16384).div_ceil(256), count.div_ceil(16384));
        for i in 0..n {
            let mut one = Sheet::new(self.f.clone(), self.w, self.h);
            draw(i, &mut one);
            one.flush();
            if let Some(b) = &one.buf {
                self.step("gather", &[U(count), U(0)], &sum, b, size);
            }
        }
        self.buf.take().into_iter().for_each(|b| self.f.give(b));
        self.ink.clear();
        let Some(d) = self.f.raw(self.bytes()) else { return self.lost() };
        self.step("share", &[U(count), U(n.max(1) as u32)], &d, &sum, size);
        self.f.give(sum);
        self.buf = Some(d);
    }
    fn halo(&mut self, pm: &mut Sheet, margin: usize, at: (i32, i32), radius: f32, color: Color, alpha: f32) -> bool {
        let (w, h) = (pm.w as usize + 2 * margin, pm.h as usize + 2 * margin);
        let f = shrink(radius, w, h);
        if f == 1 {
            return false;
        }
        self.flush();
        let Some(mut small) = pm.reduced(f, margin, Some(color)) else { return true };
        small.soften(radius / f as f32 / 2.0);
        let (x0, x1) = (at.0.max(0), (at.0 + w as i32).min(self.w as i32));
        let (y0, y1) = (at.1.max(0), (at.1 + h as i32).min(self.h as i32));
        if x0 >= x1 || y0 >= y1 {
            return true;
        }
        let (sw, sh) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let set = [U(self.w), U(small.w), U(small.h), U(x0 as u32), U(y0 as u32), U(sw), U(sh), I(x0 - at.0), I(y0 - at.1), I(0), I(0), F(f as f32), F(alpha), U(1), F(0.3)];
        let Some(b) = small.buf.take() else { return true };
        self.own();
        if let Some(d) = &self.buf {
            self.step("grow", &set, d, &b, tiles(sw, sh));
        }
        small.buf = Some(b);
        true
    }
    fn enlarge(&mut self, small: &mut Sheet, from: (i32, i32), f: usize, (x, y, w, h): (i32, i32, u32, u32), opacity: f32) {
        self.flush();
        small.flush();
        let (x0, x1) = (x.max(0), (x + w as i32).min(self.w as i32));
        let (y0, y1) = (y.max(0), (y + h as i32).min(self.h as i32));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (sw, sh) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let set = [U(self.w), U(small.w), U(small.h), U(x0 as u32), U(y0 as u32), U(sw), U(sh), I(x0), I(y0), I(from.0), I(from.1), F(f as f32), F(opacity), U(1), F(0.25)];
        let Some(b) = small.buf.take() else { return };
        self.own();
        if let Some(d) = &self.buf {
            self.step("grow", &set, d, &b, tiles(sw, sh));
        }
        small.buf = Some(b);
    }
    fn back(&mut self, fill: &Fill, t: f64) {
        self.ink.clear();
        let (c1, c2) = (fill.c1.at(t), fill.c2.at(t));
        if self.buf.is_none() {
            self.buf = self.f.raw(self.bytes());
        }
        let Some(d) = &self.buf else { return self.lost() };
        let none = d_none(&self.f);
        let src = none.as_ref().unwrap_or(d);
        match fill.mode {
            FillMode::None => {}
            FillMode::Solid => {
                let c = sk(c1, 1.0).premultiply().to_color_u8();
                let v = u32::from_le_bytes([c.red(), c.green(), c.blue(), c.alpha()]);
                self.step("fill", &[U(self.w), U(self.h), U(v)], d, src, tiles(self.w, self.h));
            }
            FillMode::Linear | FillMode::Radial => {
                let f = |c: Color| {
                    let a = c.a as f32 / 255.0;
                    [c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, c.a as f32].map(F)
                };
                let (w, h) = (self.w as f32, self.h as f32);
                let (s, c) = fill.angle.to_radians().sin_cos();
                let mut set = vec![U(self.w), U(self.h), U((fill.mode == FillMode::Radial) as u32)];
                set.extend(f(c1));
                set.extend(f(c2));
                set.extend([c, s, w * c.abs() + h * s.abs(), (w / 2.0).hypot(h / 2.0)].map(F));
                self.step("grad", &set, d, src, tiles(self.w, self.h));
            }
        }
    }
    fn grade(&mut self, stages: &[(Arc<crate::grade::Table>, Option<(usize, bool)>)], masks: Option<&mut Sheet>) {
        self.flush();
        if self.buf.is_none() || stages.is_empty() {
            return;
        }
        let all: Vec<_> = stages.iter().map(|s| s.0.clone()).collect();
        let Some((tables, spots)) = self.f.gpu.tables(&all) else { return self.lost() };
        self.f.keep(tables.clone());
        // Le pochoir se range à la suite de l'image, dans la même zone de mémoire.
        if let Some(m) = masks {
            m.flush();
            let Some(both) = self.f.raw(self.bytes() * 2) else { return self.lost() };
            let old = self.buf.take().unwrap();
            let size = (self.w * self.h).div_ceil(256);
            let rows = (size.min(1024), size.div_ceil(1024));
            self.step("join", &[U(self.w * self.h), U(0), U(0)], &both, &old, rows);
            let empty = m.buf.is_none();
            self.step("join", &[U(self.w * self.h), U(self.w * self.h), U(empty as u32)], &both, m.buf.as_ref().unwrap_or(&old), rows);
            self.f.give(old);
            self.buf = Some(both);
        }
        let mut set = vec![U(self.w), U(self.h), U(stages.len() as u32)];
        for ((_, zone), spot) in stages.iter().zip(spots) {
            set.extend([U(spot), U(zone.map_or(4, |z| z.0 as u32)), U(zone.is_some_and(|z| z.1) as u32)]);
        }
        self.step("cook", &set, self.buf.as_ref().unwrap(), &tables, tiles(self.w, self.h));
    }
    fn sharpen(&mut self, soft: &mut Sheet, k: f32) {
        self.flush();
        soft.flush();
        if let (Some(d), Some(s)) = (&self.buf, &soft.buf) {
            self.step("sharpen", &[U(self.w), U(self.h), F(k)], d, s, tiles(self.w, self.h));
        }
    }
    fn speckle(&mut self, amount: f32, cell: f32, seed: u32) {
        self.flush();
        if let Some(d) = &self.buf {
            let set = [U(self.w), U(self.h), F(amount), F(cell), U(seed.wrapping_mul(7919) & 0xFFFFF), U(seed.wrapping_mul(104729) & 0xFFFFF)];
            self.step("speckle", &set, d, d_none(&self.f).as_ref().unwrap_or(d), tiles(self.w, self.h));
        }
    }
    fn stencil(&mut self, lane: usize, src: Option<&mut Sheet>, at: (i32, i32), how: How) {
        self.own();
        let mut set = vec![U(self.w), U(self.h), U(lane as u32 * 8), U(how as u32), I(at.0), I(at.1)];
        let s = src.and_then(|s| {
            s.flush();
            Some((s.w, s.h, s.buf.as_ref()?))
        });
        let none = d_none(&self.f);
        let (Some(d), Some(none)) = (&self.buf, &none) else { return self.lost() };
        // Une image vide ne cache rien : taille nulle.
        let (w, h, b) = s.unwrap_or((0, 0, none));
        set.extend([U(w), U(h)]);
        self.step("mark", &set, d, b, tiles(self.w, self.h));
    }
    fn cpu(&mut self, f: &mut dyn FnMut(&mut Pixmap)) {
        self.flush();
        let pm = match &self.buf {
            None => Pixmap::new(self.w, self.h),
            Some(b) => self.f.read(b, self.w, self.h),
        };
        // Perdue en route : l'image sera refaite par le processeur, inutile de continuer.
        let Some(mut pm) = pm else { return };
        f(&mut pm);
        self.load(&pm);
    }
}

/// Une zone qu'un geste ne lit pas : il en faut une quand même.
fn d_none(f: &Rc<Frame>) -> Option<Block> {
    f.gpu.block(4, false)
}

/// Dessine sur la carte, puis rapporte le résultat dans `dst`. Rend `false`, sans rien toucher, si elle n'y arrive pas.
pub(super) fn paint(gpu: &Arc<Gpu>, dst: &mut Pixmap, draw: impl FnOnce(&mut Sheet)) -> bool {
    let _lane = gpu.lane();
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let f = Rc::new(Frame::new(gpu)?);
        let mut s = Sheet::new(f.clone(), dst.width(), dst.height());
        s.load(dst);
        draw(&mut s);
        s.flush();
        let pm = match &s.buf {
            _ if f.is_lost() => None,
            None => Pixmap::new(s.w, s.h),
            Some(b) => f.read(b, s.w, s.h),
        };
        pm.filter(|_| !f.is_lost())
    }));
    match made {
        Ok(Some(pm)) => {
            *dst = pm;
            true
        }
        Ok(None) => false,
        Err(_) => {
            gpu.fail("Elle n'a pas pu finir une image.".into());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::tests::any;

    const W: u32 = 300;
    const H: u32 = 220;

    /// Un motif avec des bords nets, des transparences et des couleurs.
    fn motif<S: Surface>(s: &mut S, shift: f32) {
        let colors = [Color::hex(0xE8503A), Color::hex(0x2B6CB0).alpha(170), Color::hex(0xF6E05E).alpha(90), Color::WHITE];
        for (i, c) in colors.into_iter().enumerate() {
            let x = 20.0 + shift + i as f32 * 55.3;
            let p = tiny_skia::PathBuilder::from_circle(x + 40.0, 60.0 + i as f32 * 31.7, 42.5).unwrap();
            s.path(p, Shader::SolidColor(sk(c, 1.0)), FillRule::Winding);
        }
    }

    fn photo_asset() -> Arc<Asset> {
        let mut pm = Pixmap::new(640, 420).unwrap();
        for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 640, i / 640);
            let a = if (x / 90 + y / 70) % 4 == 0 { 120 } else { 255 };
            let k = |v: usize| (v as u32 * a / 255) as u8;
            c.copy_from_slice(&[k(x * 255 / 640), k(y * 255 / 420), k((x * y / 97) % 256), a as u8]);
        }
        Arc::new(Asset::plain(pm))
    }

    /// Le même travail des deux façons.
    fn both(name: &str, most: u8, work: impl Fn(&mut dyn FnMut(&mut Pixmap)) + Copy, card: impl Fn(&mut Sheet)) {
        let Some(g) = any() else { return };
        let mut a = Pixmap::new(W, H).unwrap();
        assert!(paint(&g, &mut a, card), "{name} : {}", g.why());
        let mut b = Pixmap::new(W, H).unwrap();
        work(&mut |f| std::mem::swap(f, &mut b));
        let d = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(d <= most, "{name} : écart {d}");
        assert!(b.data().iter().any(|v| *v != 0), "{name} : rien n'est dessiné");
    }

    macro_rules! same {
        ($name:expr, $most:expr, |$s:ident| $body:block) => {{
            fn run<S: Surface>($s: &mut S) $body
            both(
                $name,
                $most,
                |give| {
                    let mut pm = Pixmap::new(W, H).unwrap();
                    run(&mut pm);
                    give(&mut pm);
                },
                |s| run(s),
            )
        }};
    }

    #[test]
    fn every_gesture_gives_the_same_pixels() {
        same!("formes", 1, |s| { motif(s, 0.0) });
        same!("petit flou", 1, |s| {
            motif(s, 0.0);
            s.blur(6.0)
        });
        same!("grand flou", 2, |s| {
            motif(s, 0.0);
            s.blur(31.0)
        });
        same!("flou d'une bande fine", 2, |s| {
            let mut one = s.blank(280, 9).unwrap();
            motif(&mut one, 0.0);
            one.back(&Fill::solid(Color::hex(0x2B6CB0)), 0.0);
            one.blur(44.0);
            s.over(3, 3, &mut one, 1.0, BlendMode::SourceOver)
        });
        same!("traînée", 1, |s| {
            motif(s, 0.0);
            s.streak((23.4, -11.7))
        });
        same!("vers le blanc", 1, |s| {
            motif(s, 0.0);
            s.flash(0.6)
        });
        same!("teinte", 1, |s| {
            motif(s, 0.0);
            s.tint(Color::hex(0x2B6CB0).alpha(200))
        });
        same!("découpe", 1, |s| {
            motif(s, 0.0);
            s.keep(tiny_skia::PathBuilder::from_circle(130.0, 100.0, 70.3))
        });
        same!("reflet", 2, |s| {
            motif(s, 0.0);
            s.shine(&Shine { color: Color::WHITE.alpha(200), delay: 0.0, sweep: 1.0, every: 3.0, width: 0.3 }, 0.5, 0.0, 300.0, 220.0)
        });
        same!("contour", 1, |s| {
            motif(s, 0.0);
            s.cutout(5.0, Color::WHITE)
        });
        same!("moyenne", 1, |s| { s.mean(5, &mut |i, s| motif(s, i as f32 * 7.0)) });
        same!("grande ombre", 2, |s| {
            let mut one = s.blank(200, 150).unwrap();
            motif(&mut one, 0.0);
            motif(s, 60.0);
            assert!(s.halo(&mut one, 65, (-30, -20), 40.0, Color::BLACK.alpha(140), 0.8));
        });
        same!("agrandir", 1, |s| {
            let mut one = s.blank(80, 60).unwrap();
            motif(&mut one, -30.0);
            s.enlarge(&mut one, (-2, -1), 4, (-5, 3, 290, 200), 0.7);
        });
    }

    #[test]
    fn every_blend_gives_the_same_pixels() {
        fn run<S: Surface>(s: &mut S, mode: BlendMode) {
            motif(s, 0.0);
            let mut one = s.blank(240, 200).unwrap();
            motif(&mut one, 0.0);
            s.over(-17, 25, &mut one, 0.8, mode);
        }
        for mode in [BlendMode::SourceOver, BlendMode::Screen, BlendMode::Plus, BlendMode::Multiply, BlendMode::Overlay] {
            both(
                &format!("{mode:?}"),
                2,
                |give| {
                    let mut pm = Pixmap::new(W, H).unwrap();
                    run(&mut pm, mode);
                    give(&mut pm);
                },
                |s| run(s, mode),
            );
        }
    }

    #[test]
    fn a_photo_keeps_its_colours_in_every_look() {
        let a = photo_asset();
        let m = crate::geom::M3::rotate(24.0, -31.0, 9.0);
        let tilted = Proj::new(&m, 0.0, 900.0, 1.0, 150.0, 110.0);
        let flat = Proj::new(&crate::geom::M3::rotate(0.0, 0.0, 0.0), 0.0, 900.0, 1.0, 150.0, 110.0);
        let hold = Homo([1.02, 0.03, 0.01, -0.02, 0.98, 0.02, 0.05, -0.04, 1.0]);
        for (i, look) in [
            PhotoLook::default(),
            PhotoLook { tone: PhotoTone::Mono, contrast: 0.4, ..Default::default() },
            PhotoLook { tone: PhotoTone::Duo, halftone: 0.8, dot: 9.0, ..Default::default() },
            PhotoLook { fine: 0.5, ..Default::default() },
        ]
        .into_iter()
        .enumerate()
        {
            for (proj, hold) in [(&flat, None), (&tilted, None), (&tilted, Some(&hold))] {
                fn run<S: Surface>(s: &mut S, a: &Arc<Asset>, p: &Proj, h: Option<&Homo>, l: &PhotoLook) {
                    motif(s, 0.0);
                    s.photo(p, a, [0.1, 0.05, 0.9, 1.0], h, Box2::new(-120.0, -80.0, 120.0, 80.0), 22.0, l, None, 0.9);
                }
                both(
                    &format!("photo {i}, tenue {}", hold.is_some()),
                    3,
                    |give| {
                        let mut pm = Pixmap::new(W, H).unwrap();
                        run(&mut pm, &a, proj, hold, &look);
                        give(&mut pm);
                    },
                    |s| run(s, &a, proj, hold, &look),
                );
            }
        }
    }

    #[test]
    fn a_very_long_image_is_done_in_several_goes() {
        let Some(g) = any() else { return };
        let mut a = Pixmap::new(64, 64).unwrap();
        // De quoi remplir plusieurs paquets.
        let done = paint(&g, &mut a, |s| {
            s.back(&Fill::solid(Color::hex(0x101010)), 0.0);
            (0..3_000).for_each(|_| s.flash(0.0));
            motif(s, 0.0);
        });
        assert!(done, "{}", g.why());
        let mut b = Pixmap::new(64, 64).unwrap();
        b.back(&Fill::solid(Color::hex(0x101010)), 0.0);
        motif(&mut b, 0.0);
        assert!(a.data().iter().zip(b.data()).all(|(a, b)| a.abs_diff(*b) <= 1));
    }
}
