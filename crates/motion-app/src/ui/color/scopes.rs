//! Les instruments : ils disent ce que l'œil ne voit plus au bout d'une heure.

use crate::theme::*;
use eframe::egui::*;
use motion_core::grade::color;
use motion_core::grade::scope::{ACROSS, ROUND, Scopes, TALL, chroma, scopes};
use motion_core::tiny_skia::Pixmap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Wave,
    Parade,
    Vector,
    Levels,
}

impl View {
    pub const ALL: [(View, &str); 4] = [(View::Wave, "Onde"), (View::Parade, "Parade"), (View::Vector, "Vecteurs"), (View::Levels, "Histo")];

    fn about(self) -> &'static str {
        match self {
            View::Wave => "La lumière, de gauche à droite de l'image. En bas le noir, en haut le blanc.",
            View::Parade => "Le rouge, le vert et le bleu côte à côte. À la même hauteur, l'image est neutre.",
            View::Vector => "Les couleurs, loin du centre quand elles sont vives. La ligne claire est celle de la peau.",
            View::Levels => "Combien de pixels sombres, moyens et clairs.",
        }
    }
}

/// Mesures de l'image affichée, refaites quand elle change.
#[derive(Default)]
pub struct Meter {
    of: Option<Arc<ColorImage>>,
    pub now: Scopes,
    tex: [Option<TextureHandle>; 3],
}

/// Une copie plus petite, assez pour mesurer.
fn small(img: &ColorImage) -> Option<Pixmap> {
    let [w, h] = img.resolution();
    let k = (w.max(h) / 480).max(1);
    let mut pm = Pixmap::new((w / k) as u32, (h / k) as u32)?;
    let across = pm.width() as usize;
    for (i, o) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        o.copy_from_slice(&img.pixels()[i / across * k * w + i % across * k].to_array());
    }
    Some(pm)
}

impl Meter {
    pub fn read(&mut self, ctx: &Context, img: Option<Arc<ColorImage>>) {
        let Some(img) = img else { return };
        if self.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, &img)) {
            return;
        }
        if let Some(pm) = small(&img) {
            self.now = scopes(&pm);
            self.draw(ctx);
        }
        self.of = Some(img);
    }

    fn draw(&mut self, ctx: &Context) {
        let lit = |v: f32, c: [f32; 3]| {
            let k = v.clamp(0.0, 1.0).powf(0.45);
            Color32::from_rgb((c[0] * k * 255.0) as u8, (c[1] * k * 255.0) as u8, (c[2] * k * 255.0) as u8)
        };
        let s = &self.now;
        let wave = |n: usize, c: [f32; 3]| (0..ACROSS * TALL).map(move |i| (i, n, c));
        let flat = |n: usize, c: [f32; 3]| wave(n, c).map(|(i, n, c)| lit(s.wave[n][i % ACROSS * TALL + TALL - 1 - i / ACROSS], c)).collect::<Vec<_>>();
        let one = ColorImage::new([ACROSS, TALL], flat(0, [0.85, 0.95, 0.85]));
        let three = [flat(1, [1.0, 0.4, 0.36]), flat(2, [0.42, 0.95, 0.5]), flat(3, [0.42, 0.65, 1.0])];
        let rows = (0..TALL).flat_map(|y| three.iter().flat_map(move |t| t[y * ACROSS..(y + 1) * ACROSS].iter().copied())).collect();
        let parade = ColorImage::new([ACROSS * 3, TALL], rows);
        let round = (0..ROUND * ROUND).map(|i| {
            let (x, y) = (i % ROUND, i / ROUND);
            let at = |v: usize| v as f32 / ROUND as f32 * 2.0 - 1.0;
            // La couleur de cet endroit du disque, pour s'y retrouver.
            let (b, r) = (at(x), -at(y));
            let c = [0.55 + r * 0.9, 0.55 - r * 0.45 - b * 0.18, 0.55 + b * 0.9].map(|v: f32| v.clamp(0.12, 1.0));
            // Le rouge est en haut du cadran, et à la fin du tableau.
            lit(s.vector[(ROUND - 1 - y) * ROUND + x], c)
        });
        let vector = ColorImage::new([ROUND, ROUND], round.collect());
        for (i, img) in [one, parade, vector].into_iter().enumerate() {
            match &mut self.tex[i] {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex[i] = Some(ctx.load_texture(format!("mesure-{i}"), img, TextureOptions::LINEAR)),
            }
        }
    }

    pub fn show(&self, ui: &mut Ui, view: View, size: Vec2) {
        let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 8, Color32::BLACK);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let thin = Stroke::new(1.0, Color32::from_white_alpha(28));
        let inner = r.shrink2(vec2(6.0, 8.0));
        let level = |v: f32| inner.bottom() - v * inner.height();
        match view {
            View::Wave | View::Parade => {
                if let Some(t) = &self.tex[(view == View::Parade) as usize] {
                    p.image(t.id(), inner, uv, Color32::WHITE);
                }
                for v in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    p.hline(inner.x_range(), level(v), thin);
                    p.text(pos2(inner.left() + 2.0, level(v) + if v > 0.9 { 1.0 } else { -1.0 }), if v > 0.9 { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM }, format!("{:.0}", v * 100.0), FontId::proportional(9.5), Color32::from_white_alpha(90));
                }
            }
            View::Vector => {
                let side = inner.height().min(inner.width());
                let q = Rect::from_center_size(inner.center(), Vec2::splat(side));
                if let Some(t) = &self.tex[2] {
                    p.image(t.id(), q, uv, Color32::WHITE);
                }
                let (c, half) = (q.center(), side / 2.0);
                p.circle_stroke(c, half, thin);
                p.circle_stroke(c, half / 2.0, thin);
                p.hline(q.x_range(), c.y, thin);
                p.vline(c.x, q.y_range(), thin);
                let spot = |rgb: [f32; 3], k: f32| {
                    let (b, r) = chroma(rgb);
                    c + vec2(b, -r) * 2.0 * half * k
                };
                for (rgb, s) in [([1.0, 0.0, 0.0], "R"), ([1.0, 1.0, 0.0], "J"), ([0.0, 1.0, 0.0], "V"), ([0.0, 1.0, 1.0], "C"), ([0.0, 0.0, 1.0], "B"), ([1.0, 0.0, 1.0], "M")] {
                    let at = spot(rgb, 0.75);
                    p.rect_stroke(Rect::from_center_size(at, Vec2::splat(9.0)), 1, Stroke::new(1.0, Color32::from_white_alpha(90)), StrokeKind::Middle);
                    p.text(at + (at - c).normalized() * 11.0, Align2::CENTER_CENTER, s, FontId::proportional(10.0), WEAK);
                }
                // La peau de tout le monde, claire ou foncée, tombe près de cette ligne.
                let skin = (spot(color::hue(0.055), 1.0) - c).normalized();
                p.line_segment([c, c + skin * half], Stroke::new(1.2, Color32::from_rgb(0xFF, 0xD2, 0xB0)));
            }
            View::Levels => {
                let most = self.now.levels[1..].iter().flatten().fold(1e-6f32, |a, b| a.max(*b));
                for (n, c) in [(1, Color32::from_rgb(0xFF, 0x50, 0x46)), (2, Color32::from_rgb(0x50, 0xE0, 0x68)), (3, Color32::from_rgb(0x50, 0x90, 0xFF))] {
                    let l = &self.now.levels[n];
                    let pts: Vec<Pos2> = l.iter().enumerate().map(|(i, v)| pos2(inner.left() + i as f32 / 255.0 * inner.width(), level((v / most).powf(0.6)))).collect();
                    for q in &pts {
                        p.vline(q.x, q.y..=inner.bottom(), Stroke::new(inner.width() / 255.0 + 0.4, c.gamma_multiply(0.22)));
                    }
                    p.add(Shape::line(pts, Stroke::new(1.3, c)));
                }
            }
        }
        resp.on_hover_text(view.about());
    }
}
