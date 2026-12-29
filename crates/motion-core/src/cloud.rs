//! La traversée : la caméra d'une scène avance, et ses calques en profondeur grossissent, se troublent puis sortent.

use crate::Within;
use crate::camera::{Camera, Eye};
use crate::geom::Proj;
use crate::model::*;

/// Part de la scène où la caméra s'arrête, pour laisser lire ce qui reste.
const STOP: f64 = 0.88;
/// Elle ralentit en arrivant.
const SLOW: f64 = 1.7;
/// Distances, en regards, où un calque se trouble, s'efface, et n'est plus là.
const SOFT: f32 = 0.6;
const FADE: f32 = 0.22;
const GONE: f32 = 0.12;
/// Chemins possibles de la caméra.
pub const TRAVELS: std::ops::RangeInclusive<f32> = 0.0..=12.0;

/// Ce que la caméra fait d'un calque à un instant donné.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// Grossissement autour du centre de l'image.
    pub zoom: f32,
    /// Flou, en pixels du projet.
    pub blur: f32,
    pub alpha: f32,
    /// Vue de la caméra libre, qui tourne et se déplace. Rien : elle ne fait que grossir.
    pub eye: Option<Eye>,
}

impl Lens {
    pub const FLAT: Lens = Lens { zoom: 1.0, blur: 0.0, alpha: 1.0, eye: None };

    /// À quelle distance s'est arrêté le regard. Rien : le calque est passé.
    fn at(distance: f32, blur: f32) -> Option<Lens> {
        (distance > GONE).then(|| Lens {
            zoom: 1.0 / distance,
            blur: blur * (SOFT / distance - 1.0).clamp(0.0, 1.5),
            alpha: ((distance - GONE) / (FADE - GONE)).min(1.0),
            eye: None,
        })
    }

    /// La même, tout grossi de `z` autour du centre de l'image.
    fn grown(mut self, z: f32) -> Lens {
        self.zoom *= z;
        if let Some(e) = &mut self.eye {
            e.zoom *= z;
            e.mag *= z;
        }
        self
    }

    /// Du projet à l'image, dont le centre est `c`, pour ce qui est dans le plan du calque.
    pub fn plane(self, c: (f32, f32)) -> Proj {
        match self.eye {
            Some(e) => e.plane(c),
            None => Proj([self.zoom, 0.0, c.0 * (1.0 - self.zoom), 0.0, self.zoom, c.1 * (1.0 - self.zoom), 0.0, 0.0, 1.0]),
        }
    }

    /// Point du projet montré à l'endroit `at` de l'image, dont le centre est `c`.
    pub fn under(self, at: (f32, f32), c: (f32, f32)) -> (f32, f32) {
        if let Some(e) = self.eye {
            return e.plane(c).inverse().map_or(at, |i| Proj::unmap(&i, at.0, at.1));
        }
        ((at.0 - c.0) / self.zoom + c.0, (at.1 - c.1) / self.zoom + c.1)
    }

    /// L'inverse : où se montre un point du projet.
    pub fn over(self, p: (f32, f32), c: (f32, f32)) -> (f32, f32) {
        if let Some(e) = self.eye {
            return e.plane(c).map(p.0, p.1);
        }
        ((p.0 - c.0) * self.zoom + c.0, (p.1 - c.1) * self.zoom + c.1)
    }
}

impl Layer {
    /// Change la caméra qui montre le calque, sans que rien ne bouge à l'écran.
    pub fn view_from(&mut self, old: Lens, new: Lens, c: (f32, f32)) {
        let k = old.zoom / new.zoom;
        if k == 1.0 && old.eye == new.eye {
            return;
        }
        self.pos.map(|p| {
            let (x, y) = new.under(old.over((p.x, p.y), c), c);
            *p = vec2(x, y);
        });
        self.scale.map(|s| *s = vec2(s.x * k, s.y * k));
    }
}

impl Project {
    pub fn center(&self) -> (f32, f32) {
        (self.width as f32 / 2.0, self.height as f32 / 2.0)
    }

    /// Comment la caméra de la scène montre un calque. Rien : il est derrière elle.
    pub fn lens(&self, s: &Scene, l: &Layer, lt: f64) -> Option<Lens> {
        s.lens(l, lt, self.width as f32, self.height as f32)
    }
}

/// Ce qui filme à un instant : la caméra, et le passage qu'elle couvre.
#[derive(Clone, Copy, Debug)]
pub struct Filming<'a> {
    pub camera: Option<&'a Camera>,
    pub drift: f32,
    pub travel: f32,
    pub start: f64,
    pub long: f64,
}

impl<'a> Filming<'a> {
    /// La caméra libre. Une traversée a déjà la sienne.
    pub fn eye(&self) -> Option<&'a Camera> {
        self.camera.filter(|_| self.travel <= 0.0)
    }

    /// Grossissement de son avancée lente.
    pub fn slow(&self, lt: f64) -> f32 {
        1.0 + self.drift * ((lt - self.start) / self.long.max(0.01)) as f32
    }

    /// Part du chemin parcourue par la caméra à l'instant `lt`.
    pub fn advance(&self, lt: f64) -> f32 {
        let u = ((lt - self.start) / (self.long * STOP).max(0.01)).clamp(0.0, 1.0);
        (1.0 - (1.0 - u).powf(SLOW)) as f32
    }

    /// L'inverse : quand la caméra atteint un calque de cette profondeur.
    pub fn reached(&self, depth: f32) -> f64 {
        self.start + (1.0 - (1.0 - depth.clamp(0.0, 1.0) as f64).powf(1.0 / SLOW)) * self.long * STOP
    }

    /// Instant où la caméra laisse derrière elle un calque de cette profondeur, si cela arrive.
    pub fn passed(&self, depth: f32) -> Option<f64> {
        let d = depth + (1.0 - GONE) / self.travel.max(1e-3);
        (d < 1.0 + 1e-4).then(|| self.reached(d))
    }
}

impl Layer {
    /// Ce que filme un calque de caméra.
    pub fn filming(&self) -> Option<Filming<'_>> {
        let Kind::Camera(r) = &self.kind else { return None };
        Some(Filming { camera: r.camera.as_ref(), drift: r.drift, travel: r.travel, start: self.start, long: self.len() })
    }
}

impl Scene {
    /// Ce qui filme un calque à l'instant `lt` : la première caméra au-dessus de lui, ou celle de la scène.
    pub fn filming(&self, l: &Layer, lt: f64) -> Filming<'_> {
        self.shot_by(l, lt).unwrap_or(Filming { camera: self.camera.as_ref(), drift: 0.0, travel: self.travel, start: 0.0, long: self.duration })
    }

    /// Le calque de caméra qui filme celui-ci à l'instant `lt`.
    pub fn shot_by(&self, l: &Layer, lt: f64) -> Option<Filming<'_>> {
        self.camera_over(l, lt).and_then(Layer::filming)
    }

    pub fn camera_over(&self, l: &Layer, lt: f64) -> Option<&Layer> {
        let by = |l: &Layer| l.held.and_then(|h| h.by);
        let is = |c: &&Layer| matches!(c.kind, Kind::Camera(_));
        if !self.layers.iter().any(|c| is(&c)) {
            return None;
        }
        // Ce qui suit un objet est filmé avec lui.
        let l = l.follow.as_ref().and_then(|f| self.layer(f.on)).unwrap_or(l);
        self.layers.iter().skip_while(|c| c.id != l.id).skip(1).filter(is).find(|c| by(c) == by(l) && c.active_at(lt))
    }

    /// Le calque de caméra qui filme à l'instant `lt`, quel que soit ce qu'il filme.
    pub fn camera_at(&self, lt: f64) -> Option<&Layer> {
        self.layers.iter().rev().find(|c| matches!(c.kind, Kind::Camera(_)) && c.active_at(lt))
    }

    /// Profondeur d'un calque. Celui qui suit un objet est avec l'image qui porte cet objet.
    pub fn depth_of(&self, l: &Layer) -> Option<f32> {
        match &l.follow {
            Some(f) => self.layer(f.on).and_then(|on| on.depth),
            None => l.depth,
        }
    }

    /// Comment la caméra montre un calque, `lt` secondes après le début de la scène. Rien : il est derrière elle.
    pub fn lens(&self, l: &Layer, lt: f64, w: f32, h: f32) -> Option<Lens> {
        if l.low {
            // Il traverse les scènes : ni leur caméra ni leur zoom lent ne le touchent.
            return Some(Lens { zoom: 1.0 / (1.0 + self.drift * (lt / self.duration.max(0.01)) as f32), ..Lens::FLAT });
        }
        if l.is_whole() {
            return Some(Lens::FLAT);
        }
        let f = self.filming(l, lt);
        let z = if l.still { 1.0 } else { f.slow(lt) };
        let lens = if f.eye().is_some() {
            self.seen(&f, l, lt, w, h)
        } else {
            match self.depth_of(l) {
                Some(d) if f.travel > 0.0 => Lens::at(1.0 + f.travel * (d - f.advance(lt)), w.min(h) * 0.022),
                _ => Some(Lens::FLAT),
            }
        };
        lens.map(|l| if z == 1.0 { l } else { l.grown(z) })
    }

    /// Ordre du dessin. Les calques en profondeur prennent les places qu'ils occupent, du plus loin au plus proche.
    pub fn order(&self, lt: f64) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.layers.len()).collect();
        let far = |l: &Layer, f: &Filming| if f.travel > 0.0 { self.depth_of(l) } else { self.away_of(l, f) };
        let mut sort = |deep: Vec<(usize, f32)>| {
            let mut far = deep.clone();
            far.sort_by(|a, b| b.1.total_cmp(&a.1));
            for ((place, _), (i, _)) in deep.iter().zip(far) {
                all[*place] = i;
            }
        };
        if self.layers.iter().any(|l| matches!(l.kind, Kind::Camera(_))) {
            // Chaque caméra range ce qu'elle filme.
            for c in self.layers.iter().filter(|c| matches!(c.kind, Kind::Camera(_)) && c.active_at(lt)) {
                let f = c.filming().unwrap();
                let mine = |l: &Layer| !l.is_whole() && l.active_at(lt) && self.camera_over(l, lt).is_some_and(|x| x.id == c.id);
                sort(self.layers.iter().enumerate().filter(|(_, l)| mine(l)).filter_map(|(i, l)| Some((i, far(l, &f)?))).collect());
            }
        } else if self.travel > 0.0 || self.camera.is_some() {
            sort(self.layers.iter().enumerate().filter_map(|(i, l)| Some((i, far(l, &self.filming(l, lt))?))).collect());
        }
        all
    }
}

/// Place d'une carte : là où la caméra l'atteint, à sa vraie taille.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub pos: Vec2,
    pub size: Vec2,
    pub depth: f32,
}

/// Demi-côtés de ce que les cartes laissent libre au milieu de l'image, où se lit un titre.
pub fn hole(w: f32, h: f32) -> Vec2 {
    vec2(w.min(h) * 0.2, w.min(h) * 0.08)
}

/// Arrondi des coins d'une carte.
pub fn round(size: Vec2) -> f32 {
    (size.x.min(size.y) * 0.07).round()
}

/// Profondeurs de la première et de la dernière carte : l'une déjà proche au début, l'autre sortie avant la fin.
pub fn span(travel: f32) -> (f32, f32) {
    (-0.35 / travel, 1.0 - 0.9 / travel)
}

/// Longueur du chemin et places de cartes dont on donne les proportions, de la plus proche à la plus lointaine.
pub fn seats(ratios: &[f32], w: f32, h: f32) -> (f32, Vec<Seat>) {
    let travel = (1.5 + 0.27 * ratios.len() as f32).clamp(2.0, 9.0);
    let n = ratios.len().max(2) - 1;
    let (first, last) = span(travel);
    let one = |(i, r): (usize, &f32)| {
        let (pos, size) = seat(i, *r, w, h);
        Seat { pos, size, depth: first + (last - first) * i as f32 / n as f32 }
    };
    (travel, ratios.iter().enumerate().map(one).collect())
}

/// Place et taille de la carte numéro `i`. Deux cartes qui se suivent partent dans des directions différentes.
pub fn seat(i: usize, ratio: f32, w: f32, h: f32) -> (Vec2, Vec2) {
    let part = |k: f32| (i as f32 * k).fract();
    let r = ratio.clamp(0.6, 1.9);
    let side = (w * h).sqrt() * (0.27 + 0.14 * part(0.618_034));
    let mut size = vec2(side * r.sqrt(), side / r.sqrt());
    let k = (w * 0.56 / size.x).min(h * 0.5 / size.y).min(1.0);
    size = vec2((size.x * k).round(), (size.y * k).round());

    let a = 0.6 + i as f32 * 2.399_963;
    let far = 0.30 + 0.14 * part(0.754_878);
    let (x, y) = (a.cos() * w * far, a.sin() * h * far);
    // La carte s'écarte jusqu'à laisser voir le milieu : grossie, elle l'évitera encore.
    let free = vec2(size.x / 2.0 + hole(w, h).x, size.y / 2.0 + hole(w, h).y);
    let push = (free.x / x.abs().max(1.0)).min(free.y / y.abs().max(1.0)).max(1.0);
    let keep = |v: f32, push: f32, most: f32| (v * push).within(-most, most).round();
    (vec2(w / 2.0 + keep(x, push, w / 2.0), h / 2.0 + keep(y, push, h / 2.0)), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(s: &Scene) -> Filming<'_> {
        Filming { camera: s.camera.as_ref(), drift: s.drift, travel: s.travel, start: 0.0, long: s.duration }
    }

    fn scene(travel: f32, depths: &[Option<f32>]) -> Scene {
        let mut s = Scene::new(1, "", 10.0, Fill::none());
        s.travel = travel;
        for (i, d) in depths.iter().enumerate() {
            let k = Kind::Shape(ShapeProps::new(ShapeKind::Rect, 100.0, 60.0));
            s.layers.push(Layer { depth: *d, ..Layer::new(i as u64 + 2, "", k, 0.0, 10.0) });
        }
        s
    }

    #[test]
    fn a_card_has_its_own_size_when_the_camera_reaches_it() {
        let s = scene(6.0, &[Some(0.4)]);
        let at = |t: f64| s.lens(&s.layers[0], t, 1920.0, 1080.0);
        let t = film(&s).reached(0.4);
        assert!(t > 1.0 && (at(t).unwrap().zoom - 1.0).abs() < 1e-3);
        assert!((film(&s).advance(t) - 0.4).abs() < 1e-4);
        assert!(at(t).unwrap().blur == 0.0 && at(t).unwrap().alpha == 1.0);
        // Elle ne fait que grossir, se trouble tout près, puis disparaît pour de bon.
        let all: Vec<_> = (0..200).map(|i| at(i as f64 * 0.05)).collect();
        let shown: Vec<Lens> = all.iter().map_while(|l| *l).collect();
        assert!(shown.windows(2).all(|w| w[1].zoom >= w[0].zoom));
        assert!(shown.last().unwrap().blur > 15.0 && shown.last().unwrap().alpha < 0.7);
        assert!((film(&s).passed(0.4).unwrap() - shown.len() as f64 * 0.05).abs() < 0.06 && film(&s).passed(1.0).is_none());
        assert!(shown.len() < 200 && all[shown.len()..].iter().all(|l| l.is_none()));
    }

    #[test]
    fn without_a_journey_nothing_changes() {
        let s = scene(0.0, &[Some(0.9), None, Some(0.1)]);
        assert!(s.layers.iter().all(|l| s.lens(l, 5.0, 1920.0, 1080.0) == Some(Lens::FLAT)));
        assert_eq!(s.order(0.0), [0, 1, 2]);
        let s = scene(5.0, &[None]);
        assert_eq!(s.lens(&s.layers[0], 5.0, 1920.0, 1080.0), Some(Lens::FLAT));
    }

    #[test]
    fn the_nearest_is_drawn_last() {
        let s = scene(5.0, &[None, Some(0.1), Some(0.9), None, Some(0.5)]);
        assert_eq!(s.order(0.0), [0, 2, 4, 3, 1]);
    }

    #[test]
    fn the_camera_stops_before_the_end() {
        let s = scene(5.0, &[Some(1.0)]);
        assert_eq!((film(&s).advance(-1.0), film(&s).advance(0.0), film(&s).advance(8.8), film(&s).advance(10.0)), (0.0, 0.0, 1.0, 1.0));
        assert_eq!(s.lens(&s.layers[0], 9.5, 1920.0, 1080.0), Some(Lens::FLAT));
        assert!((s.lens(&s.layers[0], 0.0, 1920.0, 1080.0).unwrap().zoom - 1.0 / 6.0).abs() < 1e-3);
    }

    #[test]
    fn cards_find_their_own_place() {
        for (w, h) in [(1080.0, 1920.0), (1920.0, 1080.0), (1080.0, 1080.0)] {
            for n in [1usize, 2, 5, 15, 60] {
                let ratios: Vec<f32> = (0..n).map(|i| [1.5, 0.75, 1.0, 1.78, 0.3, 4.0][i % 6]).collect();
                let (travel, all) = seats(&ratios, w, h);
                assert!(all.len() == n && TRAVELS.contains(&travel));
                let gone = |s: &Seat| 1.0 + travel * (s.depth - 1.0) <= GONE;
                assert!(all.iter().all(gone), "une carte reste à la fin");
                assert!(all.windows(2).all(|p| p[1].depth > p[0].depth));
                for (s, r) in all.iter().zip(&ratios) {
                    let off = vec2((s.pos.x - w / 2.0).abs(), (s.pos.y - h / 2.0).abs());
                    let (free, half) = (hole(w, h), vec2(s.size.x / 2.0, s.size.y / 2.0));
                    let clear = off.x >= half.x + free.x - 2.0 || off.y >= half.y + free.y - 2.0;
                    assert!(clear, "{w}×{h}, {n} : {s:?} couvre le milieu");
                    assert!(off.x <= w / 2.0 && off.y <= h / 2.0, "{s:?} hors de l'image");
                    assert!(s.size.x.max(s.size.y) > w.min(h) * 0.2 && s.size.x < w * 0.6);
                    assert!((s.size.x / s.size.y - r.clamp(0.6, 1.9)).abs() < 0.03);
                }
                let turn = |s: &Seat| (s.pos.y - h / 2.0).atan2(s.pos.x - w / 2.0);
                assert!(all.windows(2).all(|p| (turn(&p[0]) - turn(&p[1])).abs() > 0.5));
                let wide = |f: fn(f32, f32) -> f32, z: f32| all.iter().map(|s| s.size.x * s.size.y).fold(z, f);
                assert!(n < 15 || wide(f32::max, 0.0) > 1.4 * wide(f32::min, f32::MAX), "toutes de la même taille");
            }
        }
    }

    /// Largeur et milieu de ce qui est clair dans l'image.
    fn lit(p: &Project, t: f64) -> Option<(f32, f32, f32)> {
        let pm = crate::render::render(p, t, &crate::render::Options::fit(p, 480));
        let on = |i: usize| pm.pixels()[i].red() > 90;
        let xs: Vec<(usize, usize)> = (0..480 * pm.height() as usize).filter(|i| on(*i)).map(|i| (i % 480, i / 480)).collect();
        let span = |f: fn(&(usize, usize)) -> usize| {
            let (a, b) = (xs.iter().map(f).min()? as f32, xs.iter().map(f).max()? as f32);
            Some((b - a + 1.0, (a + b) / 2.0))
        };
        Some((span(|p| p.0)?.0, span(|p| p.0)?.1, span(|p| p.1)?.1))
    }

    #[test]
    fn the_picture_shows_the_journey() {
        let mut p = Project::blank(Aspect::Wide);
        let mut s = scene(5.0, &[Some(0.5)]);
        s.background = Fill::solid(Color::BLACK);
        s.layers[0].fill = Fill::solid(Color::WHITE);
        s.layers[0].pos = vec2(960.0 + 200.0, 540.0).into();
        p.scenes = vec![s];
        // À un quart du projet : 25 pixels de large, à 50 du milieu.
        let (w, x, y) = lit(&p, film(&p.scenes[0]).reached(0.5)).unwrap();
        assert!((w - 25.0).abs() < 2.0 && (x - 290.0).abs() < 1.0 && (y - 135.0).abs() < 1.0, "{w} {x} {y}");
        let (w0, x0, _) = lit(&p, 0.0).unwrap();
        let z = p.scenes[0].lens(&p.scenes[0].layers[0], 0.0, 1920.0, 1080.0).unwrap().zoom;
        assert!((w0 - 25.0 * z).abs() < 2.0 && (x0 - 240.0 - 50.0 * z).abs() < 1.0, "{w0} {x0} {z}");
        assert!(lit(&p, 9.5).is_none(), "passée derrière la caméra");
        // Sans avancée, l'image est exactement celle d'un calque ordinaire.
        p.scenes[0].travel = 0.0;
        let one = |p: &Project| crate::render::render(p, 3.0, &crate::render::Options::fit(p, 480)).data().to_vec();
        let deep = one(&p);
        p.scenes[0].layers[0].depth = None;
        assert!(deep == one(&p));
    }

    #[test]
    fn a_year_turns_into_the_next() {
        let year = |s: &str, next: Option<Next>| {
            let mut p = Project::blank(Aspect::Wide);
            p.scenes[0].background = Fill::solid(Color::BLACK);
            let t = TextProps { next, ..TextProps::new(s, "Zilla Slab", 700, 300.0) };
            p.scenes[0].layers = vec![Layer::new(9, s, Kind::Text(t), 0.0, 5.0)];
            p.scenes[0].layers[0].pos = vec2(960.0, 540.0).into();
            p.scenes[0].layers[0].fill = Fill::solid(Color::WHITE);
            p
        };
        let turn = Next::after("2026", 1.0);
        assert_eq!((turn.text.as_str(), Next::after("99", 0.0).text.as_str()), ("2027", "100"));
        assert_eq!((Next::after("Promo 09", 0.0).text.as_str(), Next::after("Fin", 0.0).text.as_str()), ("Promo 10", "Fin"));
        let shot = |p: &Project, t: f64| crate::render::render(p, t, &crate::render::Options::fit(p, 480));
        let (a, b, both) = (year("2026", None), year("2027", None), year("2026", Some(turn)));
        assert!(shot(&both, 0.9).data() == shot(&a, 0.9).data());
        assert!(shot(&both, 2.3).data() == shot(&b, 2.3).data());
        // Au milieu du tour, « 202 » n'a pas bougé, et le dernier chiffre est à deux endroits.
        let (mid, still) = (shot(&both, 1.6), shot(&a, 0.0));
        let lit = |pm: &tiny_skia::Pixmap, x: std::ops::Range<usize>| -> Vec<usize> {
            (0..270).filter(|y| x.clone().any(|x| pm.pixels()[y * 480 + x].red() > 60)).collect()
        };
        // Le « 7 » est plus étroit que le « 6 » : le début glisse un peu pour rester centré, sans changer de hauteur.
        let edge = |pm: &tiny_skia::Pixmap| (0..480).find(|x| !lit(pm, *x..x + 1).is_empty()).unwrap() as i32;
        let (from, to) = (edge(&still), edge(&shot(&b, 0.0)));
        assert!((from - to).abs() < 6 && (from.min(to)..=from.max(to)).contains(&edge(&mid)), "{from} {to} {}", edge(&mid));
        assert_eq!(lit(&mid, 150..250), lit(&still, 150..250));
        assert!(lit(&mid, 285..330).len() > lit(&still, 285..330).len() + 20);
        // D'un chiffre à deux : rien ne saute.
        let p = year("9", Some(Next::after("9", 1.0)));
        assert!((0..20).all(|i| shot(&p, 1.0 + i as f64 * 0.06).data().iter().any(|v| *v > 0)));
    }
}
