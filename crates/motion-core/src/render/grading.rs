//! L'étalonnage posé sur une image déjà dessinée.

use super::surface::{How, Surface};
use super::*;
use crate::grade::ready::{Drawn, Ready, Stencil, bright};

/// Zones d'un même passage : une par couleur du pochoir.
const LANES: usize = 4;

/// Étalonne `pm`. `proj` : du plan du calque à cette image.
pub(super) fn grade<S: Surface>(pm: &mut S, g: &Ready, proj: &Proj, area: Box2) {
    let (cx, cy) = area.center();
    let tall = g.tall * proj.scale_near(cx, cy);
    let mut from = 0;
    while from < g.stages.len() {
        // Autant d'étapes que possible d'un coup : les couleurs ne sont arrondies qu'à la fin.
        let mut used: Vec<usize> = Vec::new();
        let mut to = from;
        while let Some(s) = g.stages.get(to) {
            if let Some(z) = s.zone.filter(|z| !used.contains(z)) {
                if used.len() == LANES {
                    break;
                }
                used.push(z);
            }
            to += 1;
        }
        let mut masks = None;
        if !used.is_empty() {
            let Some(mut m) = pm.blank(pm.width(), pm.height()) else { return };
            for (lane, z) in used.iter().enumerate() {
                stencil(&mut m, lane, &g.zones[*z], proj, area);
            }
            masks = Some(m);
        }
        let lane = |z: usize| used.iter().position(|u| *u == z).unwrap();
        let stages: Vec<_> = g.stages[from..to].iter().map(|s| (s.table.clone(), s.zone.map(|z| (lane(z), s.flip)))).collect();
        pm.grade(&stages, masks.as_mut());
        from = to;
    }
    let f = &g.finish;
    if f.sharp != 0.0 {
        copy(pm, |pm, soft| {
            soft.blur((tall / 1080.0 * if f.sharp > 0.0 { 2.6 } else { 4.0 }).max(0.8));
            pm.sharpen(soft, if f.sharp > 0.0 { f.sharp * 1.6 } else { f.sharp });
        });
    }
    if f.halo > 0.0 {
        copy(pm, |pm, glow| {
            glow.grade(&[(bright(), None)], None);
            glow.blur((tall * 0.035).max(1.0));
            pm.over(0, 0, glow, f.halo * 0.9, BlendMode::Screen);
        });
    }
    if f.grain > 0.0 {
        pm.speckle(f.grain * 30.0, (tall / 1080.0 * 1.3).max(1.0), g.seed);
    }
}

fn copy<S: Surface>(pm: &mut S, f: impl FnOnce(&mut S, &mut S)) {
    let Some(mut c) = pm.blank(pm.width(), pm.height()) else { return };
    c.over(0, 0, pm, 1.0, BlendMode::SourceOver);
    f(pm, &mut c);
}

/// Dessine une zone dans une des couleurs du pochoir.
fn stencil<S: Surface>(m: &mut S, lane: usize, z: &Stencil, proj: &Proj, area: Box2) {
    // Sans forme, ou si la première retire : tout est pris au départ.
    if z.shapes.first().is_none_or(|s| s.minus) {
        m.stencil(lane, None, (0, 0), How::Fill);
    }
    for s in &z.shapes {
        shape(m, lane, s, proj);
    }
    if z.outside {
        m.stencil(lane, None, (0, 0), How::Flip);
    }
    if let Some((asset, part, hold)) = &z.who {
        let Some(mut one) = m.blank(m.width(), m.height()) else { return };
        one.photo(proj, asset, *part, hold.as_ref(), area, 0.0, &PhotoLook::default(), None, 1.0);
        m.stencil(lane, Some(&mut one), (0, 0), if z.behind { How::Cut } else { How::Keep });
    }
}

fn shape<S: Surface>(m: &mut S, lane: usize, s: &Drawn, proj: &Proj) {
    let how = if s.minus { How::Cut } else { How::Add };
    let b = Box2::of_path(&s.path);
    let (cx, cy) = b.center();
    let soft = s.soft * proj.scale_near(cx, cy);
    let limit = Box2::new(0.0, 0.0, m.width() as f32, m.height() as f32);
    let Some(path) = proj.path(&s.path) else { return };
    let paint = match s.ramp {
        Some((a, b)) => {
            // Une pente douce aux deux bouts.
            let ease = |t: f32| Color::WHITE.alpha((255.0 * s.alpha * (1.0 - smooth(t, 0.0, 1.0))).round() as u8);
            Paint::Linear { a, b, stops: (0..=8).map(|i| (i as f32 / 8.0, ease(i as f32 / 8.0))).collect() }
        }
        None => Paint::Solid(Color::WHITE.alpha((255.0 * s.alpha).round() as u8)),
    };
    let ink = Box2::of_path(&path).grow(1.0 + soft * 1.6);
    if soft < 0.4 {
        let Some((x, y, w, h)) = region(ink, limit) else { return };
        let Some(mut one) = m.blank(w, h) else { return };
        let near = proj.shifted(-x as f32, -y as f32);
        let Some(path) = near.path(&s.path) else { return };
        one.path(path, shader(&paint, &near, 1.0), FillRule::Winding);
        return m.stencil(lane, Some(&mut one), (x, y), how);
    }
    // Un bord flou se dessine en petit : il n'a pas de détail à perdre. Ce qui est hors de l'image y revient un peu.
    let mut f = 1usize;
    while f < 64 && soft / f as f32 > 12.0 {
        f *= 2;
    }
    let Some((x, y, w, h)) = region(ink, limit.grow(soft * 1.6 + f as f32)) else { return };
    let n = f as i32;
    let (x0, y0) = (x.div_euclid(n), y.div_euclid(n));
    let size = |a: i32, long: u32, a0: i32| ((a + long as i32 - a0 * n) as u32).div_ceil(f as u32);
    let Some(mut small) = m.blank(size(x, w, x0), size(y, h, y0)) else { return };
    let near = proj.scaled(1.0 / f as f32).shifted(-x0 as f32, -y0 as f32);
    let Some(path) = near.path(&s.path) else { return };
    small.path(path, shader(&paint, &near, 1.0), FillRule::Winding);
    small.blur(soft / f as f32);
    if f == 1 {
        return m.stencil(lane, Some(&mut small), (x0, y0), how);
    }
    let Some((x, y, w, h)) = region(ink, limit) else { return };
    let Some(mut one) = m.blank(w, h) else { return };
    // Les coordonnées de la grande image commencent ici à son propre coin.
    let (bx, by) = (x.rem_euclid(n), y.rem_euclid(n));
    let from = (x0 - x.div_euclid(n), y0 - y.div_euclid(n));
    if (bx, by) == (0, 0) {
        one.enlarge(&mut small, from, f, (0, 0, w, h), 1.0);
        return m.stencil(lane, Some(&mut one), (x, y), how);
    }
    let Some(mut wide) = m.blank(w + bx as u32, h + by as u32) else { return };
    wide.enlarge(&mut small, from, f, (0, 0, w + bx as u32, h + by as u32), 1.0);
    m.stencil(lane, Some(&mut wide), (x - bx, y - by), how);
}

// ---------------------------------------------------------------- les gestes, sur le processeur

type Stages<'a> = &'a [(Arc<crate::grade::Table>, Option<(usize, bool)>)];

pub(super) fn dye(pm: &mut Pixmap, stages: Stages, masks: Option<&Pixmap>) {
    let none = [0u8; 4];
    let mut last: Option<([u8; 4], [u8; 4], [u8; 4])> = None;
    let w = pm.width() as usize;
    for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        if d[3] == 0 {
            continue;
        }
        let m: &[u8] = masks.map_or(&none, |m| &m.data()[i * 4..][..4]);
        let (d, m): (&mut [u8; 4], [u8; 4]) = (d.try_into().unwrap(), m.try_into().unwrap());
        // Les aplats : la même couleur que le pixel d'avant donne le même résultat.
        if i % w != 0
            && let Some((was, by, out)) = &last
            && was == d
            && *by == m
        {
            *d = *out;
            continue;
        }
        let from = *d;
        let a = d[3] as f32;
        let mut c = [d[0], d[1], d[2]].map(|v| v as f32 / a);
        for (t, zone) in stages {
            let k = match zone {
                None => 1.0,
                Some((lane, flip)) => {
                    let k = m[*lane] as f32 / 255.0;
                    if *flip { 1.0 - k } else { k }
                }
            };
            if k > 0.0 {
                let o = t.at(c);
                c = std::array::from_fn(|n| c[n] + (o[n] - c[n]) * k);
            }
        }
        (0..3).for_each(|n| d[n] = (c[n] * a + 0.5) as u8);
        last = Some((from, m, *d));
    }
}

pub(super) fn sharpen(pm: &mut Pixmap, soft: &Pixmap, k: f32) {
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(soft.data().chunks_exact(4)) {
        if d[3] == 0 || s[3] == 0 {
            continue;
        }
        let light = |p: &[u8]| (p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722) / p[3] as f32;
        let a = d[3] as f32;
        let by = k * (light(d) - light(s)) * a;
        (0..3).for_each(|n| d[n] = (d[n] as f32 + by + 0.5).clamp(0.0, a) as u8);
    }
}

pub(super) fn speckle(pm: &mut Pixmap, amount: f32, cell: f32, seed: u32) {
    let w = pm.width() as usize;
    let (sx, sy) = (seed.wrapping_mul(7919) & 0xFFFFF, seed.wrapping_mul(104729) & 0xFFFFF);
    let cols: Vec<u32> = (0..w).map(|x| (x as f32 / cell) as u32 + sx).collect();
    for (y, row) in pm.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let v = (y as f32 / cell) as u32 + sy;
        for (d, &u) in row.chunks_exact_mut(4).zip(&cols) {
            if d[3] == 0 {
                continue;
            }
            let a = d[3] as f32;
            let l = (d[0] as f32 * 0.2126 + d[1] as f32 * 0.7152 + d[2] as f32 * 0.0722) / a;
            // Une pellicule en montre surtout dans les tons moyens.
            let n = (noise(u, v) + noise(u + 31, v + 17)) * amount * (0.35 + 2.6 * l * (1.0 - l)) * a / 255.0;
            (0..3).for_each(|c| d[c] = (d[c] as f32 + n + 0.5).clamp(0.0, a) as u8);
        }
    }
}

pub(super) fn mark(m: &mut Pixmap, lane: usize, src: Option<&Pixmap>, (x, y): (i32, i32), how: How) {
    let w = m.width() as i32;
    for (i, d) in m.data_mut().chunks_exact_mut(4).enumerate() {
        let d = &mut d[lane];
        let s = || {
            let (u, v) = (i as i32 % w - x, i as i32 / w - y);
            src.filter(|s| u >= 0 && v >= 0 && u < s.width() as i32 && v < s.height() as i32).map_or(0, |s| s.data()[(v as usize * s.width() as usize + u as usize) * 4 + 3]) as u32
        };
        let part = |a: u32, b: u32| ((a * b + 127) / 255) as u8;
        *d = match how {
            How::Fill => 255,
            How::Flip => 255 - *d,
            How::Add => 255 - part(255 - *d as u32, 255 - s()),
            How::Cut => part(*d as u32, 255 - s()),
            How::Keep => part(*d as u32, s()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::Mask as Seen;
    use crate::grade::{self, Finish, Grade, Pick, Step, Tone, looks};
    use crate::grade::{Shape, ShapeKind as Form};

    /// Une photo de 400 × 300, en couleurs.
    fn picture() -> Arc<Asset> {
        let mut pm = Pixmap::new(400, 300).unwrap();
        for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 400, i / 400);
            c.copy_from_slice(&[(40 + x / 2) as u8, (60 + y / 2) as u8, (200 - x / 4) as u8, 255]);
        }
        Arc::new(Asset::plain(pm))
    }

    fn film(g: Option<Grade>) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        (p.width, p.height, p.next_id) = (400, 300, 50);
        p.assets.insert(9, picture());
        let mut i = ImageProps::new(9, vec2(400.0, 300.0));
        i.grade = g.map(Box::new);
        let mut l = Layer::new(1, "photo", Kind::Image(i), 0.0, 5.0);
        l.pos.v = vec2(200.0, 150.0);
        p.scenes[0].background = Fill::solid(Color::BLACK);
        p.scenes[0].layers = vec![l];
        p
    }

    fn at(p: &Pixmap, x: u32, y: u32) -> [i32; 3] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue()].map(|v| v as i32)
    }
    fn draw(p: &Project) -> Pixmap {
        render(p, 1.0, &Options::fit(p, 400))
    }
    fn step(f: impl FnOnce(&mut Step)) -> Grade {
        let mut s = Step::new("");
        s.recipe.tone.sat = -1.0;
        f(&mut s);
        Grade { steps: vec![s], ..Grade::default() }
    }
    fn gray(c: [i32; 3]) -> bool {
        c.iter().max().unwrap() - c.iter().min().unwrap() <= 2
    }

    #[test]
    fn an_idle_grade_leaves_the_picture_alone() {
        let plain = draw(&film(None));
        assert_eq!(plain.data(), draw(&film(Some(Grade::default()))).data());
        let off = Grade { on: false, ..step(|_| {}) };
        assert_eq!(plain.data(), draw(&film(Some(off))).data());
        let idle = Grade { steps: vec![Step::new("rien"); 3], ..Grade::default() };
        assert_eq!(plain.data(), draw(&film(Some(idle))).data());
    }

    #[test]
    fn a_shape_says_where() {
        let round = Shape { size: vec2(0.2, 0.2), soft: 0.0, ..Shape::new(Form::Oval) };
        let one = draw(&film(Some(step(|s| s.zone.shapes = vec![round.clone()]))));
        let was = draw(&film(None));
        assert!(gray(at(&one, 200, 150)) && at(&one, 30, 30) == at(&was, 30, 30));
        let out = draw(&film(Some(step(|s| (s.zone.shapes, s.zone.outside) = (vec![round.clone()], true)))));
        assert!(gray(at(&out, 30, 30)) && at(&out, 200, 150) == at(&was, 200, 150));
        // Une seconde forme retire un morceau de la première.
        let less = Shape { size: vec2(0.05, 0.05), minus: true, ..round.clone() };
        let ring = draw(&film(Some(step(|s| s.zone.shapes = vec![round.clone(), less]))));
        assert!(gray(at(&ring, 145, 150)) && at(&ring, 200, 150) == at(&was, 200, 150));
        // Un bord doux passe par un milieu.
        let soft = draw(&film(Some(step(|s| s.zone.shapes = vec![Shape { soft: 0.3, ..round.clone() }]))));
        let wide = |c: [i32; 3]| c.iter().max().unwrap() - c.iter().min().unwrap();
        let (mid, edge, far) = (wide(at(&soft, 200, 150)), wide(at(&soft, 120, 150)), wide(at(&soft, 10, 150)));
        assert!(mid < edge && edge < far, "{mid} {edge} {far}");
        // Le dégradé prend le haut, pas le bas.
        let ramp = draw(&film(Some(step(|s| s.zone.shapes = vec![Shape::new(Form::Ramp)]))));
        assert!(gray(at(&ramp, 200, 20)) && at(&ramp, 200, 285) == at(&was, 200, 285));
        let free = Shape::free(&[vec2(0.6, 0.1), vec2(0.95, 0.1), vec2(0.95, 0.9), vec2(0.6, 0.9)]);
        let free = draw(&film(Some(step(|s| s.zone.shapes = vec![Shape { soft: 0.0, ..free }]))));
        assert!(gray(at(&free, 310, 150)) && at(&free, 100, 150) == at(&was, 100, 150));
    }

    #[test]
    fn a_zone_can_be_the_subject_or_what_is_behind() {
        let mut p = film(Some(step(|s| s.zone.who = Some(grade::subject()))));
        let mut data = vec![0u8; 100 * 75];
        data.iter_mut().enumerate().filter(|(i, _)| i % 100 < 50).for_each(|(_, v)| *v = 255);
        let known = Asset::plain(picture().image.clone());
        _ = known.set_mask(Seen { w: 100, h: 75, data });
        p.assets.insert(9, Arc::new(known));
        let (was, one) = (draw(&film(None)), draw(&p));
        assert!(gray(at(&one, 50, 150)) && at(&one, 350, 150) == at(&was, 350, 150));
        let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
        i.grade.as_mut().unwrap().steps[0].zone.behind = true;
        let two = draw(&p);
        assert!(gray(at(&two, 350, 150)) && at(&two, 50, 150) == at(&was, 50, 150));
        // Rien de peint : rien ne change.
        let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
        let z = &mut i.grade.as_mut().unwrap().steps[0].zone;
        (z.behind, z.who) = (false, Some(grade::painted()));
        assert_eq!(draw(&p).data(), was.data());
        let Kind::Image(i) = &mut p.scenes[0].layers[0].kind else { unreachable!() };
        let touch = crate::Touch { keep: true, size: 0.2, points: vec![vec2(0.75, 0.5)], when: None };
        i.grade.as_mut().unwrap().steps[0].zone.who.as_mut().unwrap().touches.push(touch);
        let three = draw(&p);
        assert!(gray(at(&three, 300, 150)) && at(&three, 50, 150) == at(&was, 50, 150));
    }

    #[test]
    fn a_grading_layer_changes_what_is_under_it_only() {
        let mut p = film(None);
        let mut top = Layer::new(3, "dessus", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 60.0, 60.0)), 0.0, 5.0);
        (top.pos.v, top.fill) = (vec2(60.0, 60.0), Fill::solid(Color::hex(0xE01010)));
        let l = Layer::new(2, "Étalonnage", Kind::Adjust(Box::new(step(|_| {}))), 0.0, 2.0);
        p.scenes[0].layers.push(l);
        p.scenes[0].layers.push(top);
        let one = draw(&p);
        assert!(gray(at(&one, 300, 150)) && at(&one, 60, 60) == [0xE0, 0x10, 0x10]);
        // À moitié, puis plus du tout.
        p.scenes[0].layers[1].opacity.v = 0.5;
        let (half, was) = (at(&draw(&p), 300, 150), at(&draw(&film(None)), 300, 150));
        let full = at(&one, 300, 150);
        (0..3).for_each(|n| assert!((half[n] - (full[n] + was[n]) / 2).abs() <= 2));
        let late = render(&p, 3.0, &Options::fit(&p, 400));
        assert_eq!(at(&late, 300, 150), was);
        let kept: Layer = serde_json::from_str(&serde_json::to_string(&p.scenes[0].layers[1]).unwrap()).unwrap();
        assert_eq!(kept, p.scenes[0].layers[1]);
    }

    #[test]
    fn a_zone_can_be_shown() {
        let g = step(|s| (s.zone.shapes, s.recipe.pick) = (vec![Shape { soft: 0.0, ..Shape::new(Form::Box) }], Some(Pick { wide: 0.5, sat: [0.0, 1.0], light: [0.0, 1.0], ..Pick::default() })));
        let p = film(Some(g));
        let o = Options { show: Some((1, 0)), ..Options::fit(&p, 400) };
        let (one, was) = (render(&p, 1.0, &o), draw(&film(None)));
        assert_eq!(at(&one, 200, 150), at(&was, 200, 150));
        assert!(gray(at(&one, 20, 20)) && at(&one, 20, 20)[0] < 90);
    }

    #[test]
    fn both_ways_give_the_same_colours() {
        let Some(gpu) = crate::gpu::tests::any() else { return };
        let mut all: Vec<Grade> = looks::LOOKS.iter().map(|l| l.grade()).collect();
        let shapes = [Form::Oval, Form::Box, Form::Ramp].map(|k| Shape { angle: 20.0, soft: 0.2, ..Shape::new(k) });
        let mut many = Grade { finish: Finish { sharp: 0.8, halo: 0.6, grain: 0.7, vignette: 0.6 }, ..Grade::default() };
        for (i, s) in shapes.iter().cycle().take(7).enumerate() {
            let mut one = Step::new("");
            one.recipe.tone = Tone { exposure: 0.2 * i as f32 - 0.6, warmth: 0.2, contrast: 0.1, ..Tone::default() };
            one.zone.shapes = vec![s.clone(), Shape { minus: true, size: vec2(0.05, 0.1), ..s.clone() }];
            one.zone.outside = i % 2 == 1;
            many.steps.push(one);
            many.steps.push(looks::LOOKS[i].grade().steps[0].clone());
        }
        all.push(many);
        for (n, g) in all.into_iter().enumerate() {
            let p = film(Some(g));
            let o = Options::fit(&p, 900);
            let a = crate::gpu::with(None, || render(&p, 1.0, &o));
            let b = crate::gpu::with(Some(gpu.clone()), || render(&p, 1.0, &o));
            let far = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            let off = a.data().iter().zip(b.data()).filter(|(a, b)| a.abs_diff(**b) > 2).count();
            assert!(!gpu.is_dead(), "{}", gpu.why());
            let mean = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.data().len() as f64;
            // Quatorze corrections empilées amplifient le moindre arrondi : une unité de travers dans un pochoir en fait
            // cinq à l'arrivée, sur le processeur seul aussi. Une zone mal posée, elle, se verrait à la moyenne.
            let (most, share) = if n < looks::LOOKS.len() { (6, 1000) } else { (12, 200) };
            assert!(far <= most && off * share < a.data().len() && mean < 0.25, "étalonnage {n} : écart {far}, {off} valeurs, {mean:.3} en moyenne");
        }
    }
}
