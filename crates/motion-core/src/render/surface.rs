//! Ce sur quoi on dessine un calque : la mémoire de l'ordinateur, ou celle de la carte graphique. Le dessin décide
//! de la même façon dans les deux cas ; seuls changent les gestes de base, réunis ici.

use super::*;

/// Comment une image change un pochoir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// Tout prendre.
    Fill,
    /// L'inverse.
    Flip,
    Add,
    Cut,
    Keep,
}

pub(super) trait Surface: Sized {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    /// Une autre surface de même nature, vide.
    fn blank(&self, w: u32, h: u32) -> Option<Self>;
    /// Remplit une forme déjà mise en place.
    fn path(&mut self, path: tiny_skia::Path, shader: Shader<'static>, rule: FillRule);
    #[allow(clippy::too_many_arguments)]
    fn photo(&mut self, proj: &Proj, asset: &Arc<Asset>, part: [f32; 4], hold: Option<&Homo>, area: Box2, radius: f32, look: &PhotoLook, relief: Option<&Lit>, alpha: f32);
    /// Pose une surface sur celle-ci.
    fn over(&mut self, x: i32, y: i32, src: &mut Self, opacity: f32, mode: BlendMode);
    fn blur(&mut self, radius: f32);
    fn streak(&mut self, v: (f32, f32));
    /// Tire les couleurs vers le blanc.
    fn flash(&mut self, k: f32);
    /// Ne garde que l'intérieur d'une forme. Aucune forme : rien ne reste.
    fn keep(&mut self, path: Option<tiny_skia::Path>);
    fn shine(&mut self, s: &Shine, t: f32, x0: f32, x1: f32, h: f32);
    fn cutout(&mut self, width: f32, c: Color);
    fn tint(&mut self, c: Color);
    /// Remplace le contenu par la moyenne de `n` dessins.
    fn mean(&mut self, n: usize, draw: &mut dyn FnMut(usize, &mut Self));
    fn halo(&mut self, pm: &mut Self, margin: usize, at: (i32, i32), radius: f32, color: Color, alpha: f32) -> bool;
    fn enlarge(&mut self, small: &mut Self, from: (i32, i32), f: usize, place: (i32, i32, u32, u32), opacity: f32);
    /// Un fond, qui remplace tout.
    fn back(&mut self, f: &Fill, t: f64);
    /// Passe les couleurs par des tables, chacune partout ou dans une des quatre zones d'un pochoir (vrai : hors d'elle).
    fn grade(&mut self, stages: &[(Arc<crate::grade::Table>, Option<(usize, bool)>)], masks: Option<&mut Self>);
    /// Éloigne la lumière de celle d'une copie floue, ou l'en rapproche.
    fn sharpen(&mut self, soft: &mut Self, k: f32);
    fn speckle(&mut self, amount: f32, cell: f32, seed: u32);
    /// Change une des quatre zones de ce pochoir selon l'opacité d'une image posée en `at`.
    fn stencil(&mut self, lane: usize, src: Option<&mut Self>, at: (i32, i32), how: How);
    /// Un geste que seul le processeur sait faire.
    fn cpu(&mut self, f: &mut dyn FnMut(&mut Pixmap));
}

impl Surface for Pixmap {
    fn width(&self) -> u32 {
        Pixmap::width(self)
    }
    fn height(&self) -> u32 {
        Pixmap::height(self)
    }
    fn blank(&self, w: u32, h: u32) -> Option<Pixmap> {
        Pixmap::new(w, h)
    }
    fn path(&mut self, path: tiny_skia::Path, shader: Shader<'static>, rule: FillRule) {
        let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
        self.fill_path(&path, &paint, rule, Transform::identity(), None);
    }
    fn photo(&mut self, proj: &Proj, asset: &Arc<Asset>, part: [f32; 4], hold: Option<&Homo>, area: Box2, radius: f32, look: &PhotoLook, relief: Option<&Lit>, alpha: f32) {
        photo(self, proj, asset, part, hold, area, radius, look, relief, alpha)
    }
    fn over(&mut self, x: i32, y: i32, src: &mut Pixmap, opacity: f32, blend_mode: BlendMode) {
        let paint = PixmapPaint { opacity, blend_mode, ..Default::default() };
        self.draw_pixmap(x, y, src.as_ref(), &paint, Transform::identity(), None);
    }
    fn blur(&mut self, radius: f32) {
        blur_pixmap(self, radius)
    }
    fn streak(&mut self, v: (f32, f32)) {
        streak(self, v)
    }
    fn flash(&mut self, k: f32) {
        for c in self.data_mut().chunks_exact_mut(4) {
            let a = c[3] as f32;
            c[..3].iter_mut().for_each(|v| *v = (*v as f32 + (a - *v as f32) * k).round() as u8);
        }
    }
    fn keep(&mut self, path: Option<tiny_skia::Path>) {
        let Some(mut m) = Mask::new(Pixmap::width(self), Pixmap::height(self)) else { return };
        if let Some(path) = path {
            m.fill_path(&path, FillRule::Winding, true, Transform::identity());
        }
        self.apply_mask(&m);
    }
    fn shine(&mut self, s: &Shine, t: f32, x0: f32, x1: f32, h: f32) {
        shine(self, s, t, x0, x1, h)
    }
    fn cutout(&mut self, width: f32, c: Color) {
        cutout(self, width, c)
    }
    fn tint(&mut self, c: Color) {
        tint(self, c)
    }
    fn mean(&mut self, n: usize, draw: &mut dyn FnMut(usize, &mut Pixmap)) {
        let (w, h) = (Pixmap::width(self), Pixmap::height(self));
        let mut acc = Accum::new(w, h);
        for i in 0..n {
            let mut b = Pixmap::new(w, h).unwrap();
            draw(i, &mut b);
            acc.add(&b);
        }
        *self = acc.finish();
    }
    fn halo(&mut self, pm: &mut Pixmap, margin: usize, at: (i32, i32), radius: f32, color: Color, alpha: f32) -> bool {
        wide_halo(self, pm, margin, at, radius, color, alpha)
    }
    fn enlarge(&mut self, small: &mut Pixmap, from: (i32, i32), f: usize, place: (i32, i32, u32, u32), opacity: f32) {
        enlarge(self, small, from, f, place, opacity)
    }
    fn back(&mut self, f: &Fill, t: f64) {
        background(self, f, t)
    }
    fn grade(&mut self, stages: &[(Arc<crate::grade::Table>, Option<(usize, bool)>)], masks: Option<&mut Pixmap>) {
        grading::dye(self, stages, masks.as_deref())
    }
    fn sharpen(&mut self, soft: &mut Pixmap, k: f32) {
        grading::sharpen(self, soft, k)
    }
    fn speckle(&mut self, amount: f32, cell: f32, seed: u32) {
        grading::speckle(self, amount, cell, seed)
    }
    fn stencil(&mut self, lane: usize, src: Option<&mut Pixmap>, at: (i32, i32), how: How) {
        grading::mark(self, lane, src.as_deref(), at, how)
    }
    fn cpu(&mut self, f: &mut dyn FnMut(&mut Pixmap)) {
        f(self)
    }
}
