//! Dessiner les sous-titres, à la même place et avec le même aspect à toutes les tailles d'image.

use super::{Look, Shown, Style, cut, stack};
use crate::Ease;
use crate::geom::Box2;
use crate::model::*;
use crate::render::blur_pixmap;
use crate::scene::rounded;
use crate::text::{self, LAYOUTS, Layout};
use std::sync::{Arc, Mutex};
use tiny_skia::{FillRule, LineJoin, Paint, Path, Pixmap, PixmapPaint, Transform};

/// Le texte affiché à un instant, mis en page.
struct Block {
    layout: Arc<Layout>,
    /// Place de la mise en page dans l'image, puis ce que le bloc couvre.
    at: (f32, f32),
    area: Box2,
    em: f32,
    /// Mot dit, et depuis quand.
    now: usize,
    since: f64,
    /// Quand ce texte est arrivé.
    from: f64,
}

/// Un mot tel qu'il s'écrit : sans point ni virgule quand le style n'en veut pas.
pub(super) fn shape(look: &Look, w: &str) -> String {
    let bare = w.trim_end_matches(['.', ',', ';', ':', '…', '\u{a0}']);
    if look.signs || bare.is_empty() { w.into() } else { bare.into() }
}

/// Largeur d'un mot dans ce style.
pub(super) fn width(p: &Project, look: &Look, w: &str) -> f32 {
    let t = TextProps { fit: 0.0, ..look.props(p, shape(look, w)) };
    text::layout(&t).lines.first().map_or(0.0, |l| l.area.w())
}

/// Répartit le texte sur ses lignes : celles que la personne a voulues, coupées si elles sont trop longues.
fn rows(p: &Project, look: &Look, s: &str) -> String {
    let room = look.props(p, String::new()).fit;
    let mut out = Vec::new();
    for line in s.lines() {
        let words: Vec<String> = text::words(line).into_iter().map(|w| shape(look, w)).collect();
        if words.is_empty() {
            continue;
        }
        let whole = LAYOUTS.get(&TextProps { fit: 0.0, ..look.props(p, words.join(" ")) });
        let long: Vec<f32> = whole.words.iter().map(|w| w.area.w()).collect();
        if long.len() != words.len() {
            out.push(words.join(" "));
            continue;
        }
        let gap = whole.words.windows(2).map(|w| w[1].area.x0 - w[0].area.x1).fold(0.0, f32::max);
        let mut rest = &words[..];
        for n in cut::rows(&words, &long, gap, room) {
            let (row, after) = rest.split_at(n);
            out.push(row.join(" "));
            rest = after;
        }
    }
    out.join("\n")
}

/// Les quelques lignes où se trouve le mot dit, et le rang de leur premier mot : un long texte tourne ses pages.
fn turn(all: &str, rows: usize, now: usize) -> (String, usize) {
    let lines: Vec<&str> = all.lines().collect();
    let mut first = 0;
    for page in lines.chunks(rows.max(1)) {
        let n: usize = page.iter().map(|l| text::words(l).len()).sum();
        if now < first + n {
            return (page.join("\n"), first);
        }
        first += n;
    }
    (all.into(), 0)
}

fn compose(p: &Project, look: &Look, s: &Shown, t: f64) -> Option<Block> {
    let now = s.said.iter().rposition(|w| w[0] <= t + 1e-6).unwrap_or(0);
    let since = s.said.get(now).map_or(s.start, |w| w[0]).max(s.start);
    let (text, first) = match look.style {
        Style::Single => (shape(look, text::words(&s.text).get(now)?), now),
        style => {
            let all = rows(p, look, &s.text);
            if style.follows() { turn(&all, look.rows as usize, now) } else { (all, 0) }
        }
    };
    let from = if first == 0 { s.start } else { s.said.get(first).map_or(s.start, |w| w[0]) };
    let layout = LAYOUTS.get(&look.props(p, text));
    let ink = layout.area.filter(|a| a.w() > 0.0)?;
    let (px, py) = look.pad(p);
    let (w, h) = (ink.w() + 2.0 * px, ink.h() + 2.0 * py);
    let (x, y) = look.corner(p, w, h);
    Some(Block {
        layout,
        at: (x + px - ink.x0, y + py - ink.y0),
        area: Box2::new(x, y, x + w, y + h),
        em: look.em(p),
        now: now - first,
        since,
        from,
    })
}

/// Le sous-titre affiché à cet instant et la place qu'il prend, en points du projet.
pub fn area(p: &Project, t: f64) -> Option<(Shown, Box2)> {
    p.captions.as_ref().filter(|c| c.shown)?;
    let s = p.subtitle_at(t)?;
    let look = p.look_of(s.id)?;
    let area = block(p, &super::clear::placed(p, look, &s, t), &s, t)?;
    Some((s, area))
}

/// La place que prend un sous-titre avec cette apparence.
pub(super) fn block(p: &Project, look: &Look, s: &Shown, t: f64) -> Option<Box2> {
    Some(if look.style == Style::Stack { stack::compose(p, look, s, t)?.area } else { compose(p, look, s, t)?.area })
}

fn part(t: f64, from: f64, dur: f64) -> f32 {
    ((t - from) / dur).clamp(0.0, 1.0) as f32
}

/// Pose le sous-titre de l'instant `t` sur l'image finie. `k` : points de l'image par point du projet.
pub(crate) fn draw(dst: &mut Pixmap, p: &Project, t: f64, k: f32) {
    if !p.captions.as_ref().is_some_and(|c| c.shown) {
        return;
    }
    let Some(s) = p.subtitle_at(t) else { return };
    let Some(look) = p.look_of(s.id) else { return };
    let look = &*super::clear::placed(p, look, &s, t);
    if look.style == Style::Stack {
        if let Some(b) = stack::compose(p, look, &s, t) {
            let alpha = if s.joined[1] { 1.0 } else { part(s.end, t, 0.14) };
            stack::draw(dst, p, look, &b, t, alpha, k);
        }
        return;
    }
    let Some(b) = compose(p, look, &s, t) else { return };
    let em = b.em;

    // Un texte calme apparaît en fondu ; un texte qui suit les mots arrive d'un petit bond.
    let (mut alpha, mut zoom) = (1.0f32, 1.0f32);
    if look.style.follows() {
        let from = if look.style == Style::Single { b.since } else { b.from };
        let least = if look.style == Style::Single { 0.8 } else { 0.9 };
        zoom = least + (1.0 - least) * Ease::Out.apply(part(t, from, 0.13));
    } else {
        if !s.joined[0] {
            alpha *= 0.15 + 0.85 * part(t, s.start, 0.14);
        }
        if !s.joined[1] {
            alpha *= part(s.end, t, 0.14);
        }
    }

    // Une image à part, juste assez grande pour le texte, son contour et son ombre.
    let edge = look.outline.max(0.05) * em;
    let reach = edge + if look.shadow > 0.0 { em } else { em * 0.4 };
    let limit = Box2::new(0.0, 0.0, dst.width() as f32, dst.height() as f32);
    let full = b.area.grow(reach);
    let (x0, y0) = ((full.x0 * k).max(limit.x0).floor(), (full.y0 * k).max(limit.y0).floor());
    let (x1, y1) = ((full.x1 * k).min(limit.x1).ceil(), (full.y1 * k).min(limit.y1).ceil());
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let Some(whole) = b.layout.whole.first() else { return };
    let (cx, cy) = b.area.center();
    let zoomed = Transform::from_translate(-cx, -cy).post_scale(zoom, zoom).post_translate(cx, cy);
    let page = zoomed.post_scale(k, k).post_translate(-x0, -y0);
    let place = Transform::from_translate(b.at.0, b.at.1).post_concat(page);
    let Some(mut pm) = under(look, &b, (w, h), page, place, k) else { return };
    let framed = look.style == Style::Frame;
    let words = &b.layout.words;
    if framed && let Some(w) = words.get(b.now) {
        // Le cadre glisse d'un mot à l'autre sur une même ligne.
        let mut a = w.area;
        if let Some(prev) = b.now.checked_sub(1).map(|i| &words[i]).filter(|q| q.line == w.line) {
            let e = Ease::Out.apply(part(t, b.since, 0.12));
            let mix = |x: f32, y: f32| x + (y - x) * e;
            a = Box2::new(mix(prev.area.x0, a.x0), a.y0, mix(prev.area.x1, a.x1), a.y1);
        }
        let a = Box2::new(a.x0 - em * 0.22, a.y0 - em * 0.27, a.x1 + em * 0.22, a.y1 + em * 0.27);
        if let Some(path) = rounded(&a.corners(), em * 0.2) {
            fill(&mut pm, &path, look.accent, place);
        }
    }
    if look.style == Style::Color && words.len() > 1 {
        for (i, w) in words.iter().enumerate() {
            fill(&mut pm, &w.path, if i == b.now { look.accent } else { look.color }, place);
        }
    } else {
        fill(&mut pm, &whole.path, look.color, place);
    }
    let paint = PixmapPaint { opacity: alpha, ..Default::default() };
    dst.draw_pixmap(x0 as i32, y0 as i32, pm.as_ref(), &paint, Transform::identity(), None);
}

/// Ce qui reste le même sous un texte tant qu'il ne change pas : bande, ombre et contour. Le flou coûte cher en 4K :
/// les derniers sont gardés d'une image à l'autre.
fn under(look: &Look, b: &Block, (w, h): (u32, u32), page: Transform, place: Transform, k: f32) -> Option<Pixmap> {
    type Key = (Arc<Layout>, [f32; 4], (u32, u32), Transform, Transform);
    static KEPT: Mutex<Vec<(Key, Pixmap)>> = Mutex::new(Vec::new());
    let key: Key = (b.layout.clone(), [look.outline, look.shadow, look.band, b.em * k], (w, h), page, place);
    let same = |o: &Key| Arc::ptr_eq(&o.0, &key.0) && (&o.1, &o.2, &o.3, &o.4) == (&key.1, &key.2, &key.3, &key.4);
    if let Some((_, pm)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|e| same(&e.0)) {
        return Some(pm.clone());
    }
    let (em, whole) = (b.em, b.layout.whole.first()?);
    let edge = look.outline.max(0.05) * em;
    let mut pm = Pixmap::new(w, h)?;
    if look.band > 0.0
        && let Some(path) = rounded(&b.area.corners(), em * 0.38)
    {
        fill(&mut pm, &path, Color::hex(0x0C0C10).alpha((look.band * 255.0) as u8), page);
    }
    if look.shadow > 0.0 {
        for (blur, gain, most) in [(0.30, 1.25, 0.62), (0.05, 1.0, 0.8)] {
            let mut dark = Pixmap::new(w, h)?;
            line(&mut dark, &whole.path, edge, place);
            blur_pixmap(&mut dark, blur * em * k);
            // Du noir pur : il n'y a que son opacité à régler.
            for c in dark.data_mut().chunks_exact_mut(4) {
                c.copy_from_slice(&[0, 0, 0, ((c[3] as f32 * gain).min(255.0) * most * look.shadow) as u8]);
            }
            pm.draw_pixmap(0, 0, dark.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }
    if look.outline > 0.0 {
        line(&mut pm, &whole.path, edge, place);
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= 8 {
        kept.remove(0);
    }
    kept.push((key, pm.clone()));
    Some(pm)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p
}

fn fill(pm: &mut Pixmap, path: &Path, c: Color, t: Transform) {
    pm.fill_path(path, &paint(c), FillRule::Winding, t, None);
}

/// La silhouette noire du texte, élargie de `edge`.
fn line(pm: &mut Pixmap, path: &Path, edge: f32, t: Transform) {
    let black = Color::hex(0x08080B);
    let stroke = tiny_skia::Stroke { width: edge * 2.0, line_join: LineJoin::Round, ..Default::default() };
    pm.stroke_path(path, &paint(black), &stroke, t, None);
    fill(pm, path, black, t);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Options, render};

    /// Une page unie avec un sous-titre d'une à trois secondes.
    fn page(style: Style, text: &str, back: Color, aspect: Aspect) -> Project {
        let mut p = Project::blank(aspect);
        p.scenes[0].background = Fill::solid(back);
        let id = p.add_caption(1.0).unwrap();
        p.write_caption(id, 0, text);
        p.restyle(Look::new(style, p.width, p.height));
        p
    }

    fn light(c: tiny_skia::PremultipliedColorU8) -> i32 {
        (c.red() as i32 * 3 + c.green() as i32 * 6 + c.blue() as i32) / 10
    }

    #[test]
    fn a_long_text_is_turned_page_by_page_when_words_are_followed() {
        let text = "chaque jour tu avances un peu même quand personne ne regarde tu tombes et tu te relèves";
        for (style, paged) in [(Style::Color, true), (Style::Frame, true), (Style::Film, false)] {
            let p = page(style, text, Color::WHITE, Aspect::Tall);
            let s = &p.subtitles()[0];
            let look = p.look_of(s.id).unwrap();
            let blocks: Vec<Block> = s.said.iter().map(|w| compose(&p, look, s, w[0]).unwrap()).collect();
            let lines = |b: &Block| b.layout.words.iter().map(|w| w.line).max().unwrap() + 1;
            assert!(blocks.iter().all(|b| b.now < b.layout.words.len()));
            assert_eq!(blocks.iter().all(|b| lines(b) <= look.rows as usize), paged, "{style:?}");
            // Chaque mot passe une fois, à son tour.
            let firsts: Vec<&Block> = blocks.iter().filter(|b| b.now == 0).collect();
            assert_eq!(firsts.len() > 1, paged);
            let shown: usize = firsts.iter().map(|b| b.layout.words.len()).sum();
            assert_eq!(shown, s.said.len());
            assert!(blocks.windows(2).all(|w| w[1].now == w[0].now + 1 || w[1].now == 0 && w[1].from > w[0].from));
        }
    }

    #[test]
    fn captions_are_read_on_any_background() {
        for style in Style::ALL {
            for back in [Color::WHITE, Color::BLACK, Color::hex(0x808080)] {
                let p = page(style, "Nous avançons", back, Aspect::Wide);
                let o = Options::fit(&p, 1280);
                let pm = render(&p, 2.0, &o);
                let (_, a) = area(&p, 2.0).unwrap();
                let k = 1280.0 / 1920.0;
                let mut row = [0; 256];
                for y in (a.y0 * k) as u32..(a.y1 * k) as u32 {
                    for x in (a.x0 * k) as u32..(a.x1 * k) as u32 {
                        row[light(pm.pixel(x, y).unwrap()) as usize] += 1;
                    }
                }
                let bright: u32 = row[230..].iter().sum();
                let dark: u32 = row[..130].iter().sum();
                assert!(bright > 100 && dark > 100, "{style:?} {back:?} {bright} {dark}");
            }
        }
    }

    #[test]
    fn a_caption_never_leaves_the_picture() {
        let long = "m".repeat(60);
        for style in Style::ALL {
            for aspect in [Aspect::Tall, Aspect::Wide, Aspect::Square] {
                for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.5, 0.9)] {
                    let mut p = page(style, &long, Color::WHITE, aspect);
                    let l = &mut p.captions.as_mut().unwrap().look;
                    (l.x, l.y) = (x, y);
                    let (_, a) = area(&p, 2.0).unwrap();
                    assert!(a.x0 >= 0.0 && a.y0 >= 0.0 && a.x1 <= p.width as f32 && a.y1 <= p.height as f32, "{style:?} {aspect:?} {a:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_drawn_outside_of_its_time_or_when_hidden() {
        for style in Style::ALL {
            let mut p = page(style, "Bonjour à tous", Color::hex(0x336699), Aspect::Wide);
            let o = Options::fit(&p, 320);
            let empty = render(&Project { captions: None, ..p.clone() }, 2.0, &o);
            assert!(render(&p, 0.99, &o) == empty && render(&p, 3.01, &o) == empty);
            assert!(render(&p, 2.0, &o) != empty);
            p.captions.as_mut().unwrap().shown = false;
            assert!(render(&p, 2.0, &o) == empty && area(&p, 2.0).is_none());
        }
    }

    #[test]
    fn a_caption_looks_the_same_at_any_size() {
        for style in Style::ALL {
            let p = page(style, "Chaque jour tu avances", Color::hex(0x336699), Aspect::Wide);
            let small = render(&p, 1.8, &Options::fit(&p, 480));
            let big = render(&p, 1.8, &Options::fit(&p, 1920));
            let (mut gap, mut all) = (0i64, 0i64);
            for y in 0..small.height() {
                for x in 0..small.width() {
                    let sum: i32 = (0..16).map(|i| light(big.pixel(x * 4 + i % 4, y * 4 + i / 4).unwrap())).sum();
                    let d = (sum / 16 - light(small.pixel(x, y).unwrap())).abs() as i64;
                    (gap, all) = (gap.max(d), all + d);
                }
            }
            // Le lissage d'un bord change un peu avec la taille, jamais l'ensemble.
            let mean = all as f64 / (small.width() * small.height()) as f64;
            assert!(gap < 60 && mean < 0.25, "{style:?} {gap} {mean}");
        }
    }

    #[test]
    fn the_spoken_word_stands_out() {
        let p = page(Style::Color, "un deux", Color::BLACK, Aspect::Wide);
        let yellow = |t: f64| {
            let pm = render(&p, t, &Options::fit(&p, 960));
            let own = pm.pixels().iter().enumerate().filter(|(_, c)| c.red() > 200 && c.blue() < 90);
            let x: Vec<u32> = own.map(|(i, _)| i as u32 % 960).collect();
            x.iter().sum::<u32>() as f32 / x.len() as f32
        };
        assert!(yellow(1.3) < 480.0 && yellow(2.6) > 480.0);
        // Un seul mot à la fois : il change quand le suivant est dit.
        let p = page(Style::Single, "un deux", Color::BLACK, Aspect::Wide);
        let w = |t: f64| area(&p, t).unwrap().1.w();
        assert!(w(2.6) > w(1.3) * 1.3);
    }

    #[test]
    fn dragging_moves_the_block_by_the_same_amount() {
        for aspect in [Aspect::Wide, Aspect::Tall] {
            let mut p = page(Style::Film, "Bonjour à tous", Color::BLACK, aspect);
            let (_, a) = area(&p, 2.0).unwrap();
            let mut look = p.captions.as_ref().unwrap().look.clone();
            look.shift(&p, a, -60.0, -200.0);
            p.captions.as_mut().unwrap().look = look;
            let (_, b) = area(&p, 2.0).unwrap();
            assert!((b.x0 - a.x0 + 60.0).abs() < 0.1 && (b.y0 - a.y0 + 200.0).abs() < 0.1, "{a:?} {b:?}");
        }
    }

    #[test]
    fn line_breaks_and_signs_are_respected() {
        let p = page(Style::Film, "Bonjour,\nà tous.", Color::BLACK, Aspect::Wide);
        let look = p.captions.as_ref().unwrap().look.clone();
        assert_eq!(rows(&p, &look, "Bonjour,\nà tous."), "Bonjour,\nà tous.");
        let bare = Look { signs: false, ..look };
        assert_eq!(rows(&p, &bare, "Bonjour, à tous. Vraiment\u{a0}?"), "Bonjour à tous Vraiment\u{a0}?");
        assert_eq!(rows(&p, &bare, ""), "");
    }
}
