//! Les mots empilés : des lignes serrées, de tailles différentes, à la même largeur. Le mot fort brille dans sa couleur,
//! et chaque mot arrive quand il est dit.

use super::draw::shape;
use super::{Caption, Look, Shown, cut, plain};
use crate::Ease;
use crate::geom::Box2;
use crate::model::*;
use crate::render::blur_pixmap;
use crate::text::{self, LAYOUTS, Layout};
use std::sync::{Arc, Mutex};
use tiny_skia::{FillRule, FilterQuality, GradientStop, LineJoin, LinearGradient, Paint, Pixmap, PixmapPaint, Point, SpreadMode, Transform};

/// Mots montrés ensemble, au plus.
pub(super) const TOGETHER: usize = 5;
/// Taille d'une ligne, en part de la taille choisie : une ligne ordinaire, puis celle du mot fort.
const PLAIN: (f32, f32) = (0.8, 1.3);
const LOUD: (f32, f32) = (1.0, 1.75);
/// Durée d'arrivée d'un mot.
const COME: f64 = 0.28;

/// Les mots à mettre en valeur : ceux que la personne a choisis, sinon le plus parlant.
pub(super) fn marks(words: &[&str], chosen: Option<&Vec<String>>) -> Vec<bool> {
    if let Some(list) = chosen {
        return words.iter().map(|w| list.contains(&plain(w))).collect();
    }
    let weight = |w: &str| {
        let bare = plain(w);
        let long = bare.chars().count();
        let number = if bare.contains(|c: char| c.is_ascii_digit()) { 6 } else { 0 };
        if cut::weak(&bare) { 0 } else { long + number }
    };
    let best = (0..words.len()).filter(|i| !plain(words[*i]).is_empty()).max_by_key(|i| (weight(words[*i]), *i));
    (0..words.len()).map(|i| Some(i) == best).collect()
}

/// Les pages d'un texte : quelques mots à la fois.
fn pages(n: usize) -> Vec<std::ops::Range<usize>> {
    let k = n.div_ceil(TOGETHER).max(1);
    (0..k).map(|i| i * n / k..(i + 1) * n / k).collect()
}

impl Shown {
    /// Pour chaque mot, vrai s'il est mis en valeur.
    pub fn strong_words(&self) -> Vec<bool> {
        let words = text::words(&self.text);
        pages(words.len()).into_iter().flat_map(|r| marks(&words[r], self.strong.as_ref())).collect()
    }
}

impl Project {
    /// Met un mot en valeur, ou le rend ordinaire.
    pub fn toggle_strong(&mut self, id: u64, piece: usize, word: usize) -> bool {
        let Some(s) = self.subtitles().into_iter().find(|s| (s.id, s.piece) == (id, piece)) else { return false };
        let words = text::words(&s.text);
        let Some(target) = words.get(word).map(|w| plain(w)).filter(|w| !w.is_empty()) else { return false };
        let on = s.strong_words();
        let mut list: Vec<String> = words.iter().zip(&on).filter(|(_, on)| **on).map(|(w, _)| plain(w)).collect();
        if on[word] { list.retain(|w| *w != target) } else { list.push(target) }
        list.sort();
        list.dedup();
        let Some(c) = self.captions.as_mut().and_then(|t| t.get_mut(id)) else { return false };
        c.strong = Some(list);
        true
    }

    /// Laisse de nouveau le logiciel choisir le mot fort.
    pub fn free_strong(&mut self, id: u64) {
        if let Some(c) = self.captions.as_mut().and_then(|t| t.get_mut(id)) {
            c.strong = None;
        }
    }
}

impl Caption {
    /// Après une coupure ou une correction, ne garde que les mots forts encore écrits. S'il n'en reste aucun, le
    /// logiciel choisit de nouveau.
    pub(super) fn keep_strong(&mut self) {
        let Some(list) = self.strong.as_mut().filter(|l| !l.is_empty()) else { return };
        let here: Vec<String> = text::words(&self.text).into_iter().map(plain).collect();
        list.retain(|w| here.contains(w));
        if list.is_empty() {
            self.strong = None;
        }
    }
}

struct Row {
    layout: Arc<Layout>,
    at: (f32, f32),
    /// Haut des capitales et ligne de base, dans la mise en page.
    span: (f32, f32),
    em: f32,
    /// Rang de son premier mot dans la page.
    first: usize,
}

pub(super) struct Stack {
    rows: Vec<Row>,
    pub area: Box2,
    strong: Vec<bool>,
    /// Instant où chaque mot arrive.
    come: Vec<f64>,
}

/// Largeur d'encre d'un texte d'une ligne.
fn wide(p: &Project, look: &Look, s: &str) -> f32 {
    LAYOUTS.get(&TextProps { fit: 0.0, ..look.props(p, s.into()) }).area.map_or(0.0, |a| a.w())
}

/// Répartit des mots sur des lignes : le mot fort a la sienne.
fn lines(p: &Project, look: &Look, words: &[String], strong: &[bool], room: f32) -> Vec<usize> {
    let sizes: Vec<f32> = words.iter().map(|w| wide(p, look, w)).collect();
    let gap = look.em(p) * 0.2;
    let len = |r: std::ops::Range<usize>| sizes[r.clone()].iter().sum::<f32>() + gap * r.len().saturating_sub(1) as f32;
    let most = if strong.contains(&true) {
        room / PLAIN.0
    } else {
        // Rien à mettre en valeur : des lignes égales.
        let top = sizes.iter().copied().fold(0.0, f32::max);
        (len(0..words.len()) / look.rows.max(1) as f32 * 1.25).max(top).min(room.max(top))
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let n = strong[i..].iter().take_while(|s| **s == strong[i]).count();
        if strong[i] {
            out.push(n);
        } else {
            out.extend(cut::rows(&words[i..i + n], &sizes[i..i + n], gap, most));
        }
        i += n;
    }
    // Trop de lignes : les deux voisines les plus courtes se réunissent.
    while out.len() > look.rows.max(1) as usize {
        let mut from = 0;
        let mut best = (f32::MAX, 0);
        for k in 0..out.len() - 1 {
            let l = len(from..from + out[k] + out[k + 1]);
            if l < best.0 {
                best = (l, k);
            }
            from += out[k];
        }
        let n = out.remove(best.1 + 1);
        out[best.1] += n;
    }
    out
}

pub(super) fn compose(p: &Project, look: &Look, s: &Shown, t: f64) -> Option<Stack> {
    let all = text::words(&s.text);
    let now = s.said.iter().rposition(|w| w[0] <= t + 1e-6).unwrap_or(0);
    let page = pages(all.len()).into_iter().find(|r| r.contains(&now))?;
    let strong = marks(&all[page.clone()], s.strong.as_ref());
    let words: Vec<String> = all[page.clone()].iter().map(|w| shape(look, w)).collect();
    let room = look.props(p, String::new()).fit;
    let broken: Vec<usize> = s.text.lines().map(|l| text::words(l).len()).filter(|n| *n > 0).collect();
    // Des lignes choisies à la main sont respectées.
    let counts = if broken.len() > 1 && page.len() == all.len() { broken } else { lines(p, look, &words, &strong, room) };

    let mut first = 0;
    let mut parts = Vec::new();
    for n in counts {
        let text = words[first..first + n].join(" ");
        let loud = strong[first..first + n].contains(&true);
        parts.push((first, wide(p, look, &text).max(1.0), if loud { LOUD } else { PLAIN }, text));
        first += n;
    }
    // Toutes les lignes visent la même largeur, sans grossir ni rapetisser trop.
    let aim = room * 0.94;
    let mut scales: Vec<f32> = parts.iter().map(|r| (aim / r.1).clamp(r.2.0, r.2.1)).collect();
    for (k, r) in scales.iter_mut().zip(&parts) {
        *k = k.min(room / r.1);
    }
    // Un long mot fort est réduit pour tenir : les autres restent plus petits que lui.
    let loud = scales.iter().zip(&parts).filter(|(_, r)| r.2 == LOUD).map(|(k, _)| *k).fold(f32::MAX, f32::min);
    for (k, _) in scales.iter_mut().zip(&parts).filter(|(_, r)| r.2 == PLAIN) {
        *k = k.min(loud * 0.94);
    }

    let mut rows: Vec<Row> = Vec::new();
    let mut ink: Option<Box2> = None;
    let mut base = 0.0;
    for ((first, _, _, text), k) in parts.into_iter().zip(scales) {
        let props = |s: String| {
            let q = look.props(p, s);
            TextProps { fit: 0.0, size: q.size * k, ..q }
        };
        let layout = LAYOUTS.get(&props(text));
        let Some(a) = layout.area.filter(|a| a.w() > 0.0) else { continue };
        let cap = LAYOUTS.get(&props("H".into())).area?;
        base += if rows.is_empty() { 0.0 } else { cap.h() * if look.caps { 0.97 } else { 0.86 } };
        let at = (-(a.x0 + a.x1) / 2.0, base - cap.y1);
        let here = Box2::new(a.x0 + at.0, a.y0 + at.1, a.x1 + at.0, a.y1 + at.1);
        ink = Some(ink.map_or(here, |i| Box2::new(i.x0.min(here.x0), i.y0.min(here.y0), i.x1.max(here.x1), i.y1.max(here.y1))));
        rows.push(Row { layout, at, span: (cap.y0, cap.y1), em: look.em(p) * k, first });
    }
    let ink = ink?;
    let (px, py) = look.pad(p);
    let (w, h) = (ink.w() + 2.0 * px, ink.h() + 2.0 * py);
    let (x, y) = look.corner(p, w, h);
    for r in &mut rows {
        r.at = (r.at.0 + x + px - ink.x0, r.at.1 + y + py - ink.y0);
    }
    let come = page.clone().map(|i| if i == 0 { s.start } else { s.said.get(i).map_or(s.start, |w| w[0]) }).collect();
    Some(Stack { rows, area: Box2::new(x, y, x + w, y + h), strong, come })
}

fn tint(c: Color, to: Color, k: f32) -> Color {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    Color { r: m(c.r, to.r), g: m(c.g, to.g), b: m(c.b, to.b), a: c.a }
}

/// Un aplat qui change du haut au bas des lettres.
fn shade(stops: [(f32, Color, f32); 3], (y0, y1): (f32, f32)) -> Option<Paint<'static>> {
    let stops = stops.map(|(at, c, a)| GradientStop::new(at, tiny_skia::Color::from_rgba8(c.r, c.g, c.b, (c.a as f32 * a).round() as u8)));
    let shader = LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1), stops.to_vec(), SpreadMode::Pad, Transform::identity())?;
    Some(Paint { shader, anti_alias: true, ..Default::default() })
}

/// Pose les mots déjà dits. `alpha` : opacité de l'ensemble.
pub(super) fn draw(dst: &mut Pixmap, p: &Project, look: &Look, b: &Stack, t: f64, alpha: f32, k: f32) {
    if look.band > 0.0
        && let Some(path) = crate::scene::rounded(&b.area.corners(), look.em(p) * 0.3)
    {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8(0x0C, 0x0C, 0x10, (look.band * alpha * 255.0) as u8);
        dst.fill_path(&path, &paint, FillRule::Winding, Transform::from_scale(k, k), None);
    }
    let last = b.rows.len() - 1;
    for (n, row) in b.rows.iter().enumerate() {
        let seen: Vec<_> = row.layout.words.iter().enumerate().filter_map(|(i, w)| {
            let at = *b.come.get(row.first + i)?;
            if t + 1e-6 < at {
                return None;
            }
            let strong = b.strong[row.first + i];
            let u = ((t - at) / COME).clamp(0.0, 1.0) as f32;
            let e = Ease::Out.apply(u);
            // Un mot monte en apparaissant ; le mot fort se pose.
            let (rise, zoom) = if strong { (0.0, 1.0 + 0.16 * (1.0 - e)) } else { (0.22 * row.em * (1.0 - e), 1.0) };
            let (cx, cy) = (w.area.center().0 + row.at.0, w.area.center().1 + row.at.1);
            let come = Transform::from_translate(-cx, -cy).post_scale(zoom, zoom).post_translate(cx, cy + rise);
            Some((i, w, strong, come, alpha * (u * 2.2).min(1.0)))
        }).collect();
        // Les ombres d'une ligne passent sous tous ses mots, et sur la ligne du dessus.
        for (i, _, strong, come, a) in &seen {
            if let Some((pm, x, y)) = under(look, row, *i, *strong, k) {
                let paint = PixmapPaint { opacity: *a, quality: FilterQuality::Bilinear, ..Default::default() };
                let place = Transform::from_translate(x as f32, y as f32)
                    .post_scale(1.0 / k, 1.0 / k).post_concat(*come).post_scale(k, k);
                let still = *come == Transform::identity() || (t - b.come[row.first + *i]) >= COME;
                if still {
                    dst.draw_pixmap(x, y, pm.as_ref().as_ref(), &paint, Transform::identity(), None);
                } else {
                    dst.draw_pixmap(0, 0, pm.as_ref().as_ref(), &paint, place, None);
                }
            }
        }
        for (_, w, strong, come, a) in seen {
            let place = Transform::from_translate(row.at.0, row.at.1).post_concat(come).post_scale(k, k);
            let (c, a) = (if strong { look.accent } else { look.color }, a);
            let paint = if strong {
                let (top, low) = (tint(c, Color::WHITE, 0.3), tint(c, Color::hex(0xE07800), 0.16));
                shade([(0.0, top, a), (0.55, c, a), (1.0, low, a)], row.span)
            } else {
                // Une ligne s'éteint vers le bas, là où la suivante se pose dessus.
                shade([(0.0, c, a), (0.42, c, a), (1.0, c, a * if n < last { 0.5 } else { 0.9 })], row.span)
            };
            if let Some(paint) = paint {
                dst.fill_path(&w.path, &paint, FillRule::Winding, place, None);
            }
        }
    }
}

/// L'ombre d'un mot, son contour, et la lueur du mot fort, avec leur place dans l'image. Les flous coûtent cher en 4K :
/// les derniers sont gardés.
fn under(look: &Look, row: &Row, i: usize, strong: bool, k: f32) -> Option<(Arc<Pixmap>, i32, i32)> {
    type Key = (Arc<Layout>, usize, [f32; 6], Option<Color>);
    type Kept = Vec<(Key, (Arc<Pixmap>, i32, i32))>;
    static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
    let glow = strong.then_some(look.accent);
    let key: Key = (row.layout.clone(), i, [look.outline, look.shadow, row.em, k, row.at.0, row.at.1], glow);
    let same = |o: &Key| Arc::ptr_eq(&o.0, &key.0) && (&o.1, &o.2, &o.3) == (&key.1, &key.2, &key.3);
    if let Some((_, v)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|e| same(&e.0)) {
        return Some(v.clone());
    }
    let w = row.layout.words.get(i)?;
    let em = row.em;
    let reach = em * 0.95 + look.outline * em;
    let a = w.area;
    let (x0, y0) = (((a.x0 + row.at.0 - reach) * k).floor(), ((a.y0 + row.at.1 - reach) * k).floor());
    let (x1, y1) = (((a.x1 + row.at.0 + reach) * k).ceil(), ((a.y1 + row.at.1 + reach) * k).ceil());
    let (pw, ph) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut pm = Pixmap::new(pw, ph)?;
    let place = Transform::from_translate(row.at.0, row.at.1).post_scale(k, k).post_translate(-x0, -y0);
    let mut solid = Paint { anti_alias: true, ..Default::default() };
    let mut blurred = |edge: f32, blur: f32, down: f32, c: Color, gain: f32, most: f32| -> Option<()> {
        let mut one = Pixmap::new(pw, ph)?;
        solid.set_color_rgba8(255, 255, 255, 255);
        let at = place.post_translate(0.0, down * em * k);
        one.fill_path(&w.path, &solid, FillRule::Winding, at, None);
        if edge > 0.0 {
            let stroke = tiny_skia::Stroke { width: edge * em * 2.0, line_join: LineJoin::Round, ..Default::default() };
            one.stroke_path(&w.path, &solid, &stroke, at, None);
        }
        if blur > 0.0 {
            blur_pixmap(&mut one, blur * em * k);
        }
        for v in one.data_mut().chunks_exact_mut(4) {
            let a = (v[3] as f32 * gain).min(255.0) * most;
            v.copy_from_slice(&[c.r, c.g, c.b, 255].map(|c| (c as f32 * a / 255.0) as u8));
        }
        pm.draw_pixmap(0, 0, one.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        Some(())
    };
    let black = Color::hex(0x08080B);
    if look.shadow > 0.0 {
        blurred(0.03, 0.2, 0.05, black, 1.2, 0.6 * look.shadow)?;
    }
    if let Some(c) = glow {
        blurred(0.02, 0.22, 0.0, c, 1.0, 0.5)?;
        blurred(0.0, 0.07, 0.0, c, 1.0, 0.4)?;
    }
    // Un liseré sombre, par-dessus la lueur : le mot se lit aussi sur un fond clair.
    if look.shadow > 0.0 {
        blurred(0.015, 0.04, 0.02, black, 1.2, 0.8 * look.shadow)?;
    }
    if look.outline > 0.0 {
        blurred(look.outline, 0.0, 0.0, black, 1.0, 1.0)?;
    }
    let v = (Arc::new(pm), x0 as i32, y0 as i32);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= 16 {
        kept.remove(0);
    }
    kept.push((key, v.clone()));
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::Style;
    use crate::listen::Heard;
    use crate::render::{Options, render};

    fn page(text: &str, aspect: Aspect) -> Project {
        let mut p = Project::blank(aspect);
        p.scenes[0].background = Fill::solid(Color::hex(0x303840));
        let id = p.add_caption(1.0).unwrap();
        p.write_caption(id, 0, text);
        p.restyle(Look::new(Style::Stack, p.width, p.height));
        p
    }

    fn strong(p: &Project) -> Vec<String> {
        let s = &p.subtitles()[0];
        let w = text::words(&s.text);
        w.iter().zip(s.strong_words()).filter(|(_, on)| *on).map(|(w, _)| w.to_string()).collect()
    }

    fn stack(p: &Project, t: f64) -> Stack {
        let s = p.subtitle_at(t).unwrap();
        compose(p, p.look_of(s.id).unwrap(), &s, t).unwrap()
    }

    #[test]
    fn the_telling_word_is_found() {
        for (text, word) in [
            ("dans notre université", "université"),
            ("avec beaucoup de foi", "beaucoup"),
            ("rendez-vous en 2027 !", "2027\u{a0}!"),
            ("make it bold", "bold"),
        ] {
            let p = page(text, Aspect::Tall);
            assert_eq!(strong(&p).iter().map(|w| plain(w)).collect::<Vec<_>>(), [plain(word)], "{text}");
        }
    }

    #[test]
    fn strong_words_are_chosen_by_hand_and_survive_corrections() {
        let mut p = page("une foi qui grandit", Aspect::Tall);
        let id = p.subtitles()[0].id;
        assert_eq!(strong(&p), ["grandit"]);
        assert!(p.toggle_strong(id, 0, 1));
        assert_eq!(strong(&p), ["foi", "grandit"]);
        p.toggle_strong(id, 0, 3);
        assert_eq!(strong(&p), ["foi"]);
        p.write_caption(id, 0, "une vraie foi qui grandit");
        assert_eq!(strong(&p), ["foi"]);
        // Le mot choisi disparaît : le logiciel choisit de nouveau.
        p.write_caption(id, 0, "une vraie joie qui grandit");
        assert_eq!(strong(&p), ["grandit"]);
        // Aucun, c'est aussi un choix, que l'enregistrement garde.
        p.toggle_strong(id, 0, 4);
        assert!(strong(&p).is_empty());
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(strong(&q).is_empty());
        p.free_strong(id);
        assert_eq!(strong(&p), ["grandit"]);
    }

    #[test]
    fn a_choice_follows_its_word_when_blocks_are_cut_joined_or_cut_again() {
        let mut p = Project::blank(Aspect::Tall);
        p.scenes[0].duration = 8.0;
        let id = p.add_caption(0.0).unwrap();
        p.write_caption(id, 0, "une foi qui grandit toujours");
        p.restyle(Look::new(Style::Stack, p.width, p.height));
        p.toggle_strong(id, 0, 1);
        let mid = p.subtitles()[0].said[3][1];
        let new = p.split_caption(id, 0, mid).unwrap();
        let of = |p: &Project, id: u64| p.subtitles().into_iter().find(|s| s.id == id).unwrap().strong;
        assert_eq!(of(&p, id), Some(vec!["foi".into()]));
        assert_eq!(of(&p, new), Some(vec!["toujours".into()]));
        assert!(p.join_caption(id, 0));
        assert_eq!(of(&p, id), Some(vec!["foi".into(), "toujours".into()]));
    }

    #[test]
    fn a_new_cut_keeps_the_chosen_words() {
        let mut p = Project::blank(Aspect::Tall);
        p.scenes[0].duration = 9.0;
        let of = {
            let id = p.add_caption(0.0).unwrap();
            p.captions.as_mut().unwrap().get_mut(id).unwrap().text = "x".into();
            p.drop_caption(id, 0);
            crate::captions::Source::Sound(1)
        };
        let words: Vec<Heard> = "chaque jour une foi nouvelle grandit dans notre belle université"
            .split(' ').enumerate().map(|(i, w)| Heard { text: w.into(), from: i as f64 * 0.4, to: i as f64 * 0.4 + 0.38 }).collect();
        p.restyle(Look::new(Style::Film, p.width, p.height));
        p.caption_words(of, &words);
        let c = p.captions.as_mut().unwrap().items.iter_mut().find(|c| c.text.contains("foi")).unwrap();
        c.strong = Some(vec!["foi".into()]);
        p.restyle(Look::new(Style::Stack, p.width, p.height));
        let items = &p.captions.as_ref().unwrap().items;
        assert!(items.len() > 1 && items.iter().all(|c| text::words(&c.text).len() <= TOGETHER));
        for c in items {
            assert_eq!(c.strong.is_some(), c.text.contains("foi"), "{}", c.text);
        }
    }

    #[test]
    fn lines_share_their_width_and_the_strong_word_is_the_biggest() {
        for aspect in [Aspect::Tall, Aspect::Wide, Aspect::Square] {
            let p = page("ensemble pour une grande université", aspect);
            let b = stack(&p, 2.9);
            assert!(b.rows.len() > 1 && b.rows.len() <= 3, "{}", b.rows.len());
            let loud = b.rows.iter().find(|r| b.strong[r.first]).unwrap();
            assert!(b.rows.iter().all(|r| r.em <= loud.em + 1e-3));
            let w: Vec<f32> = b.rows.iter().map(|r| r.layout.area.unwrap().w()).collect();
            let (lo, hi) = (w.iter().copied().fold(f32::MAX, f32::min), w.iter().copied().fold(0.0, f32::max));
            assert!(lo / hi > 0.5, "{w:?}");
        }
    }

    #[test]
    fn words_come_one_by_one_and_never_move_the_others() {
        let p = page("une grande université", Aspect::Tall);
        let s = p.subtitles().remove(0);
        let o = Options::fit(&p, 480);
        let lit = |t: f64| render(&p, t, &o).pixels().iter().filter(|c| c.red() > 200).count();
        let (a, b, c) = (lit(s.said[1][0] - 0.02), lit(s.said[2][0] - 0.02), lit(2.95 - 0.16));
        assert!(a > 0 && b > a * 3 / 2 && c > b * 3 / 2, "{a} {b} {c}");
        let (x, y) = (stack(&p, 1.1), stack(&p, 2.8));
        assert_eq!(x.area, y.area);
    }

    #[test]
    fn a_long_text_goes_page_by_page() {
        let text = "chaque jour tu avances un peu même quand personne ne regarde tu tombes et tu te relèves";
        let p = page(text, Aspect::Tall);
        let s = &p.subtitles()[0];
        let shown: Vec<usize> = s.said.iter().map(|w| stack(&p, w[0]).come.len()).collect();
        assert!(shown.iter().all(|n| (2..=TOGETHER).contains(n)), "{shown:?}");
    }
}
