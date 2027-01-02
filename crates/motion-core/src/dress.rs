//! L'habillage d'un short : un grand titre sur la vidéo en plein écran, un trait qui monte et devient un bandeau, puis
//! une fin avec le logo. Ce sont de vrais calques : tout se retouche ensuite.

use crate::anim::{Anim, Ease, Key};
use crate::captions::Source;
use crate::captions::cut::ends;
use crate::geom::Box2;
use crate::model::*;
use crate::paper::{Mount, MountStyle};
use crate::presets::{Motion, Preset, Unit};
use crate::text::LAYOUTS;
use std::sync::Arc;

/// Ce qu'on règle une fois pour tous les shorts.
#[derive(Clone)]
pub struct Dress {
    pub color: Color,
    pub logo: Option<Arc<Asset>>,
    /// L'université, l'église, la chaîne.
    pub house: String,
    /// Qui parle. Il prend la place du nom de la maison.
    pub speaker: String,
    /// La phrase de la fin.
    pub ending: String,
    /// La chaîne YouTube où voir la vidéo entière.
    pub channel: String,
    /// L'adresse de la vidéo entière, pour le texte à publier.
    pub link: String,
}

impl Dress {
    pub fn zurcher() -> Dress {
        Dress {
            color: Color::hex(0x2246D2),
            logo: Some(crate::templates::logo()),
            house: "Université Adventiste Zurcher".into(),
            speaker: String::new(),
            ending: ENDING.into(),
            channel: String::new(),
            link: String::new(),
        }
    }

    /// Ce qui se lit le mieux sur le bandeau.
    fn ink(&self) -> Color {
        let c = self.color;
        let l = 0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32;
        if l > 165.0 { Color::hex(0x141416) } else { Color::WHITE }
    }
}

pub const ENDING: &str = "La vidéo intégrale\nest sur YouTube";

const FONT: &str = "Inter Tight";
const LINE: f32 = 1.14;
const W: f32 = 1080.0;
const H: f32 = 1920.0;
/// Ce que l'image prend d'une couverture.
const COVER: f32 = 1120.0;
/// Hauteur du bandeau, avec et sans titre.
const BAND: f32 = 600.0;
const SLIM: f32 = 330.0;
/// Bord gauche de ce qui est dans le bandeau.
const LEFT: f32 = 72.0;
/// Temps que met le bandeau à descendre, au début puis à la fin.
const FALL: f64 = 0.95;
/// Ce que dure la fin, une fois la dernière phrase dite.
const CARD: f64 = 3.6;
/// Ce que la vidéo montre de plus, sans son, pendant que le bandeau descend.
const TAIL: f64 = 0.8;

/// Un passage plus court que cela n'a pas le temps d'un grand titre.
const SHORT: f64 = 7.0;

/// Le texte coupé en lignes bien réparties, et sa taille : la plus grande qui tient dans `w` × `h`, jusqu'à `most`.
fn lay(text: &str, weight: u16, most: f32, w: f32, h: f32) -> (String, f32) {
    let wide = |s: &str| LAYOUTS.get(&TextProps { tracking: -18.0, ..TextProps::new(s, FONT, weight, 100.0) }).area.map_or(0.0, |a| a.w()) / 100.0;
    let given: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let size = |rows: &[String]| {
        let long = rows.iter().map(|r| wide(r)).fold(0.01, f32::max);
        most.min(w / long).min(h / (rows.len().max(1) as f32 * LINE))
    };
    if given.len() > 1 {
        let rows: Vec<String> = given.iter().map(|s| s.to_string()).collect();
        return (rows.join("\n"), size(&rows));
    }
    // « ? » et « : » ne commencent pas une ligne.
    let mut words: Vec<String> = Vec::new();
    for p in text.split_whitespace() {
        match words.last_mut() {
            Some(l) if !p.chars().any(char::is_alphanumeric) => *l += &format!("\u{a0}{p}"),
            _ => words.push(p.into()),
        }
    }
    let n = words.len();
    if n == 0 {
        return (String::new(), most);
    }
    let sizes: Vec<f32> = words.iter().map(|w| wide(w)).collect();
    let gap = wide("n n") - wide("nn");
    let row = |a: usize, b: usize| sizes[a..b].iter().sum::<f32>() + gap * (b - a - 1) as f32;
    // best[k][j] : la ligne la plus longue, au mieux, des `j` premiers mots en `k` lignes ; et où commence la dernière.
    let mut best = vec![vec![(f32::MAX, 0usize); n + 1]; 6.min(n) + 1];
    best[0][0] = (0.0, 0);
    let mut out: Option<(Vec<String>, f32)> = None;
    for k in 1..best.len() {
        for j in k..=n {
            best[k][j] = (k - 1..j).map(|i| (best[k - 1][i].0.max(row(i, j)), i)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        }
        let (mut rows, mut j) = (Vec::new(), n);
        for k in (1..=k).rev() {
            let i = best[k][j].1;
            rows.insert(0, words[i..j].join(" "));
            j = i;
        }
        let s = size(&rows);
        if out.as_ref().is_none_or(|o| s > o.1 * 1.04) {
            out = Some((rows, s));
        }
    }
    let (rows, s) = out.expect("au moins une ligne");
    (rows.join("\n"), s)
}

/// Un titre tiré de la première phrase, quand elle est trop longue pour en être un.
pub fn title_of(hook: &str) -> String {
    const LONG: usize = 62;
    let hook = hook.split_whitespace().collect::<Vec<_>>().join(" ");
    if hook.chars().count() <= LONG {
        return hook.trim_end_matches(['.', ',', ';', ':']).into();
    }
    let mut out = String::new();
    for w in hook.split(' ') {
        if out.chars().count() + w.chars().count() > LONG - 4 {
            break;
        }
        out += if out.is_empty() { "" } else { " " };
        out += w;
        // Une virgule assez loin fait une bonne fin.
        if w.ends_with([',', ';', ':']) && out.chars().count() > 24 {
            return out.trim_end_matches([',', ';', ':']).into();
        }
    }
    if out.is_empty() {
        out = hook.chars().take(LONG - 4).collect();
    }
    format!("{}…", out.trim_end_matches(|c: char| !c.is_alphanumeric()))
}

fn key<T>(t: f64, v: T) -> Key<T> {
    Key { t, v, ease: Ease::Glide }
}

fn rise(d: f32, delay: f64) -> Option<Motion> {
    Some(Motion::new(Preset::Reveal, d).by(Unit::Line, 0.12).delay(delay as f32).smooth())
}

fn leave(d: f32) -> Option<Motion> {
    Some(Motion::new(Preset::Reveal, d).by(Unit::Line, 0.1).smooth())
}

/// Pose les calques, du dessous vers le dessus.
struct Put<'a> {
    p: &'a mut Project,
}

impl Put<'_> {
    fn add(&mut self, name: &str, kind: Kind, at: (f32, f32), when: (f64, f64)) -> &mut Layer {
        let id = self.p.new_id();
        let mut l = Layer::new(id, name, kind, when.0, when.1);
        l.pos = vec2(at.0, at.1).into();
        self.p.scenes[0].layers.push(l);
        self.p.scenes[0].layers.last_mut().unwrap()
    }

    fn rect(&mut self, name: &str, c: Color, w: f32, h: f32, at: (f32, f32), when: (f64, f64)) -> &mut Layer {
        let l = self.add(name, Kind::Shape(ShapeProps::new(ShapeKind::Rect, w, h)), at, when);
        l.fill = Fill::solid(c);
        l
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, name: &str, (s, size): (String, f32), weight: u16, c: Color, align: Align, fit: f32, at: (f32, f32), when: (f64, f64)) -> &mut Layer {
        let t = TextProps { tracking: -18.0, line_height: LINE, align, fit, ..TextProps::new(&s, FONT, weight, size) };
        let l = self.add(name, Kind::Text(t), at, when);
        l.fill = Fill::solid(c);
        l
    }
}

impl Put<'_> {
    /// Le nom de la chaîne, derrière un bouton de lecture.
    fn channel(&mut self, d: &Dress, y: f32, when: (f64, f64)) {
        let name = d.channel.trim();
        if name.is_empty() {
            return;
        }
        let (ink, pad) = (d.ink(), 92.0 + 24.0);
        let (s, size) = lay(&name.replace(' ', "\u{a0}"), 500, 50.0, 900.0 - pad, 90.0);
        let wide = LAYOUTS.get(&TextProps { tracking: -18.0, ..TextProps::new(&s, FONT, 500, size) }).area.map_or(0.0, |a| a.w());
        let x = (W - wide - pad) / 2.0;
        let fade = || Some(Motion::new(Preset::Fade, 0.6).smooth());
        let l = self.rect("Bouton", ink, 92.0, 64.0, (x + 46.0, y), when);
        if let Kind::Shape(s) = &mut l.kind {
            s.radius = 18.0;
        }
        l.enter = fade();
        let l = self.add("Lecture", Kind::Shape(ShapeProps::new(ShapeKind::Triangle, 26.0, 24.0)), (x + 48.0, y), when);
        (l.fill, l.rot, l.enter) = (Fill::solid(d.color), 90.0.into(), fade());
        let l = self.text("Chaîne", (s, size), 500, ink, Align::Left, 900.0 - pad, (x + pad, y), when);
        l.enter = rise(0.8, 0.0);
    }

    /// Le logo et un nom, côte à côte.
    fn sign(&mut self, d: &Dress, y: f32, when: (f64, f64)) {
        let mut x = LEFT;
        if let Some(a) = &d.logo {
            let (w, h) = (a.image.width() as f32, a.image.height() as f32);
            let k = 120.0 / w.max(h);
            let asset = self.p.keep_asset(a.clone());
            self.add("Logo", Kind::Image(ImageProps::new(asset, vec2(w * k, h * k))), (x + w * k / 2.0, y), when);
            x += w * k + 28.0;
        }
        let names: Vec<&str> = [&d.speaker, &d.house].into_iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        let n = names.len() as f32;
        for (i, name) in names.iter().enumerate() {
            let room = W - LEFT - x;
            let (most, weight) = if i == 0 { (50.0, 600) } else { (40.0, 500) };
            let size = lay(&name.replace(' ', "\u{a0}"), weight, most, room, 90.0).1;
            let at = y + (i as f32 - (n - 1.0) / 2.0) * 58.0;
            self.text("Nom", (name.to_string(), size), weight, d.ink(), Align::Left, room, (x, at), when);
        }
    }
}

/// Les images clés d'une valeur qui va de `a` à `b` entre deux instants, pour un calque posé à `start`.
fn slide(a: Vec2, b: Vec2, from: f64, start: f64, end: f64) -> Anim<Vec2> {
    let (x, y) = (from - start, from + FALL - start);
    if y <= 0.0 {
        return b.into();
    }
    if start + 1e-6 >= from + FALL || end <= from {
        return a.into();
    }
    let whole = Anim { v: a, keys: vec![key(x, a), key(y, b)] };
    if x >= 0.0 {
        return whole;
    }
    // Un morceau qui commence en plein mouvement le reprend là où il en est.
    let n = (y * 60.0).ceil().max(1.0) as usize;
    let step = |i: usize| y * i as f64 / n as f64;
    Anim { v: a, keys: (0..=n).map(|i| Key { t: step(i), v: whole.at(step(i)), ease: Ease::Linear }).collect() }
}

impl Project {
    /// La couverture de ce short : son image à l'instant `t`, et le titre en grand sur la couleur de la maison. Une
    /// image fixe, à prendre à l'instant 0. Ce qui compte tient au milieu : les grilles des réseaux coupent le haut
    /// et le bas.
    pub fn cover(&self, d: &Dress, title: &str, t: f64) -> Project {
        const LONG: f64 = 1.0;
        let when = (0.0, LONG);
        let mut p = self.clone();
        (p.captions, p.name) = (None, format!("{} - couverture", self.name));
        p.sounds.clear();
        p.scripts.clear();
        let from = (t.max(0.0), t.max(0.0) + 1e-6);
        let mut film = p.scenes[0].layers.iter().filter(|l| l.take().is_some()).find(|l| l.start <= from.1 && l.end > from.0).cloned();
        if let Some(l) = &mut film
            && let Kind::Image(i) = &mut l.kind
            && let Some(take) = &mut i.video
        {
            let long = self.videos.get(&i.asset).map_or(f64::MAX, |v| v.duration);
            take.from = take.source(t - l.start, long);
            (take.muted, take.volume) = (true, 1.0.into());
            // Un peu de vidéo sous le bord de la couleur : pas de liseré.
            let high = COVER + 4.0;
            i.mount = Some(Mount::new(MountStyle::Full));
            i.size = vec2(W, high).into();
            (l.start, l.end, l.pos, l.scale) = (0.0, LONG, vec2(W / 2.0, high / 2.0).into(), vec2(1.0, 1.0).into());
        }
        let shown = film.is_some();
        p.scenes[0].layers = film.into_iter().collect();
        let mut b = Put { p: &mut p };
        let top = if shown { COVER } else { 0.0 };
        b.rect("Couleur", d.color, W, H - top, (W / 2.0, (top + H) / 2.0), when);
        let (a, z) = if shown { (COVER + 52.0, 1500.0) } else { (420.0, 1400.0) };
        if !title.trim().is_empty() {
            let set = lay(title, 700, if shown { 124.0 } else { 150.0 }, W - 2.0 * LEFT, z - a);
            b.text("Titre", set, 700, d.ink(), Align::Left, W - 2.0 * LEFT, (LEFT, (a + z) / 2.0), when);
        }
        b.sign(d, 1592.0, when);
        p.fit_length();
        p
    }

    /// Ce short, habillé. Sans titre, le bandeau ne porte que le logo et le nom.
    pub fn dressed(&self, d: &Dress, title: &str) -> Project {
        let mut p = self.clone();
        let of = p.voices().first().copied();
        let said = p.scenes[0].layers.iter().map(|l| l.end).chain(p.sounds.iter().map(|s| s.end())).fold(0.0, f64::max);
        let title = title.trim();
        let big = !title.is_empty() && said >= SHORT;
        let band = if title.is_empty() { SLIM } else { BAND };
        // Le temps de lire le grand titre, puis le bandeau descend.
        let out = if big { (1.5 + 0.1 * title.split_whitespace().count() as f64).clamp(1.9, 3.0) } else { 0.0 };
        let fall = out + if big { 0.3 } else { 0.1 };
        let end = p.stretch(said);
        let card = (end - FALL + 0.1).max(fall + FALL);
        let last = card + CARD;
        let film = matches!(of, Some(Source::Video(_)));
        p.frame_films(fall, band);

        let ink = d.ink();
        let mut b = Put { p: &mut p };
        if big {
            let (x, y) = (140.0, if film { 1240.0 } else { 960.0 });
            let when = (0.0, out + 0.55);
            let l = b.rect("Ombre", Color::BLACK, W, 1200.0, (W / 2.0, H - 600.0), (0.0, fall + FALL));
            l.fill = Fill::linear(Color::BLACK.alpha(0), Color::BLACK.alpha(215), 90.0);
            l.enter = Some(Motion::new(Preset::Fade, 0.6));
            l.exit = Some(Motion::new(Preset::Fade, 0.8));
            let set = lay(title, 700, 116.0, 840.0, 460.0);
            let tall = set.0.lines().count() as f32 * LINE * set.1;
            // Le trait se dessine, attend, puis file vers le haut en s'étirant.
            let l = b.rect("Trait", d.color, 16.0, tall, (88.0, y), (0.0, out + 0.75));
            let z = |h: f32| vec2(16.0, h);
            l.pos = Anim { v: vec2(88.0, y), keys: vec![key(0.2, vec2(88.0, y - tall / 2.0)), key(0.9, vec2(88.0, y)), key(out, vec2(88.0, y)), key(out + 0.75, vec2(88.0, -tall))] };
            if let Kind::Shape(s) = &mut l.kind {
                s.size = Anim { v: z(tall), keys: vec![key(0.2, z(1.0)), key(0.9, z(tall)), key(out, z(tall)), key(out + 0.35, z(tall * 2.2)), key(out + 0.75, z(tall))] };
            }
            let l = b.text("Titre du début", set, 700, Color::WHITE, Align::Left, 860.0, (x, y), when);
            l.enter = rise(1.1, 0.3);
            l.exit = leave(0.6);
            l.shadow = Some(Shadow { color: Color::BLACK.alpha(110), offset: vec2(0.0, 4.0), blur: 24.0 });
        }

        let l = b.rect("Bandeau", d.color, W, band, (W / 2.0, band / 2.0), (fall, last));
        let (f, c) = (FALL, card - fall);
        let at = |h: f32| vec2(W / 2.0, h / 2.0);
        l.pos = Anim { v: at(band), keys: vec![key(0.0, at(0.0)), key(f, at(band)), key(c, at(band)), key(c + f, at(H))] };
        if let Kind::Shape(s) = &mut l.kind {
            let z = |h: f32| vec2(W, h);
            s.size = Anim { v: z(band), keys: vec![key(0.0, z(0.0)), key(f, z(band)), key(c, z(band)), key(c + f, z(H))] };
        }

        let (inside, gone) = (fall + 0.45, card + 0.3);
        if !title.is_empty() {
            let set = lay(title, 700, 100.0, W - 2.0 * LEFT, 262.0);
            let l = b.text("Titre", set, 700, ink, Align::Left, W - 2.0 * LEFT, (LEFT, 270.0), (inside, gone));
            l.enter = rise(1.0, 0.0);
            l.exit = leave(0.5);
        }
        let row = band - 122.0;
        let mut x = LEFT;
        if let Some(a) = &d.logo {
            let (w, h) = (a.image.width() as f32, a.image.height() as f32);
            let (small, large) = (108.0, 640.0);
            let k = large / w.max(h);
            let asset = b.p.keep_asset(a.clone());
            let wide = w * k * small / large;
            let from = (LEFT + wide / 2.0, row);
            let start = inside + 0.15;
            let l = b.add("Logo", Kind::Image(ImageProps::new(asset, vec2(w * k, h * k))), from, (start, last));
            let (g, z) = (card + 0.1 - start, small / large);
            // Le petit logo du bandeau devient celui de la fin.
            l.scale = Anim { v: vec2(z, z), keys: vec![key(g, vec2(z, z)), key(g + 1.0, vec2(1.0, 1.0))] };
            l.pos = Anim { v: vec2(from.0, from.1), keys: vec![key(g, vec2(from.0, from.1)), key(g + 1.0, vec2(W / 2.0, if d.ending.trim().is_empty() { H / 2.0 } else { 820.0 }))] };
            l.enter = Some(Motion::new(Preset::Pop, 0.7).smooth());
            x += wide + 28.0;
        }
        let names: Vec<&str> = [&d.house, &d.speaker].into_iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        let swap = (inside + 3.2).min((inside + card) / 2.0);
        for (i, n) in names.iter().enumerate() {
            let when = (if i == 0 { inside + 0.2 } else { swap - 0.25 }, if i + 1 < names.len() { swap } else { gone });
            let room = W - LEFT - x;
            let size = lay(&n.replace(' ', "\u{a0}"), 500, 50.0, room, 90.0).1;
            let l = b.text(if *n == d.speaker.trim() { "Nom" } else { "Maison" }, (n.to_string(), size), 500, ink, Align::Left, room, (x, row), when);
            l.enter = rise(0.8, 0.0);
            l.exit = leave(0.45);
        }
        if !d.ending.trim().is_empty() {
            let set = lay(&d.ending, 700, 78.0, 900.0, 420.0);
            let tall = set.0.lines().count() as f32 * LINE * set.1;
            let y = if d.logo.is_some() { 1210.0 + tall / 2.0 } else { H / 2.0 };
            let l = b.text("Phrase de fin", set, 700, ink, Align::Center, 920.0, (W / 2.0, y), (card + 0.7, last));
            l.enter = rise(1.1, 0.0);
            b.channel(d, y + tall / 2.0 + 84.0, (card + 1.0, last));
        }
        p.fit_length();
        if let Some(of) = of {
            p.hold_words(of, if big { out + 0.4 } else { 0.0 }, said, film, band);
        }
        p
    }

    /// Allonge un peu l'image après la dernière phrase, sans le son. Rend l'instant où elle s'arrête.
    fn stretch(&mut self, said: f64) -> f64 {
        let long: std::collections::HashMap<u64, f64> = self.videos.iter().map(|(id, v)| (*id, v.duration)).collect();
        let Some(l) = self.scenes[0].layers.iter_mut().filter(|l| !l.is_tool()).max_by(|a, b| a.end.total_cmp(&b.end)) else { return said };
        let len = l.len();
        let mut more = TAIL;
        if let Kind::Image(ImageProps { asset, video: Some(t), .. }) = &mut l.kind {
            more = (long.get(asset).copied().unwrap_or(0.0) - t.source(len, f64::MAX)).clamp(0.0, TAIL);
            if more > 0.02 && !t.muted {
                let v = t.volume.at(len);
                let (a, b) = ((len - 0.02).max(0.0), len + 0.1);
                t.volume.put_key(a, v);
                t.volume.put_key(b, 0.0);
            }
        }
        l.end += more;
        l.end
    }

    /// La vidéo descend sous le bandeau, et garde le sujet dans ce qui reste.
    fn frame_films(&mut self, fall: f64, band: f32) {
        let whole = Box2::new(0.0, 0.0, W, H);
        // Un peu de vidéo sous le bord du bandeau : pas de liseré entre les deux.
        let under = Box2::new(0.0, band - 4.0, W, H);
        let at = |b: Box2| vec2((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
        for l in &mut self.scenes[0].layers {
            let (start, end) = (l.start, l.end);
            let Kind::Image(i) = &mut l.kind else { continue };
            if i.video.is_none() {
                continue;
            }
            i.mount = Some(Mount::new(MountStyle::Full));
            i.size = slide(vec2(whole.w(), whole.h()), vec2(under.w(), under.h()), fall, start, end);
            l.pos = slide(at(whole), at(under), fall, start, end);
            if start < fall + FALL {
                l.scale = vec2(1.0, 1.0).into();
            }
        }
    }

    /// Les sous-titres attendent que le grand titre soit parti, et s'arrêtent avec la voix.
    fn hold_words(&mut self, of: Source, from: f64, to: f64, film: bool, band: f32) {
        let Some(mut look) = self.captions.as_ref().map(|c| c.look.clone()) else { return };
        let Some(s) = self.script_of(of).cloned() else { return };
        let times = self.script_times(of, &s);
        let here = |t: &Option<f64>| t.is_some_and(|t| t >= from - 1e-6 && t < to - 0.05);
        let mut bits: Vec<_> = s.bits.iter().zip(&times).filter(|b| here(b.1)).map(|b| b.0.clone()).collect();
        // Un ou deux mots qui finissent une phrase déjà commencée ne veulent plus rien dire seuls.
        let word = |b: &crate::script::Bit| b.kind == crate::script::Kind::Word;
        let missed = s.bits.iter().zip(&times).filter(|b| word(b.0) && b.1.is_some_and(|t| t < from)).next_back();
        if missed.is_some_and(|b| !ends(&b.0.text))
            && let Some(i) = bits.iter().position(|b| word(b) && ends(&b.text))
            && bits[..=i].iter().filter(|b| word(b)).count() <= 2
            && bits[i + 1..].iter().any(word)
        {
            bits.drain(..=i);
        }
        let keep = crate::script::Script { span: s.span, bits }.words();
        self.caption_words(of, &keep);
        // Un peu plus petits : l'image l'est aussi, et le visage reste dégagé.
        (look.width, look.y) = (0.74, if film { 0.79 } else { (band / H + 1.0) / 2.0 });
        self.restyle(look);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_break_well() {
        let (t, s) = lay("Pourquoi as-tu encore peur ?", 700, 100.0, 936.0, 262.0);
        assert_eq!((t.as_str(), s), ("Pourquoi as-tu\nencore peur\u{a0}?", 100.0));
        assert_eq!(lay("Lève-toi", 700, 100.0, 936.0, 262.0), ("Lève-toi".into(), 100.0));
        assert_eq!(lay("a\nb", 700, 50.0, 900.0, 400.0).0, "a\nb");
        assert_eq!(lay("", 700, 50.0, 900.0, 400.0).0, "");
        let (t, s) = lay("Dieu n'a pas promis une mer calme mais il a promis d'être dans la barque avec toi", 700, 100.0, 936.0, 262.0);
        assert!(s > 40.0 && t.lines().count() as f32 * s * LINE <= 263.0, "{t} {s}");
        let (_, s) = lay("Anticonstitutionnellementextraordinairement", 700, 100.0, 936.0, 262.0);
        assert!(s < 60.0 && s > 10.0);
    }

    #[test]
    fn a_long_sentence_becomes_a_title() {
        assert_eq!(title_of("Tu n'es jamais seul."), "Tu n'es jamais seul");
        assert_eq!(title_of("Pourquoi as-tu encore peur ?"), "Pourquoi as-tu encore peur ?");
        let t = title_of("Dieu n'a pas promis une mer calme, mais il a promis d'être dans la barque avec toi tous les jours.");
        assert_eq!(t, "Dieu n'a pas promis une mer calme");
        let t = title_of("Il y a des jours où tu te demandes si quelqu'un t'écoute encore quand tu pries le soir");
        assert!(t.ends_with('…') && t.chars().count() <= 62, "{t}");
        assert!(title_of(&"a".repeat(300)).chars().count() < 70);
        assert_eq!(title_of(""), "");
    }

    #[test]
    fn a_piece_that_starts_in_the_move_goes_on_with_it() {
        let (a, b) = (vec2(0.0, 0.0), vec2(0.0, 100.0));
        let whole = slide(a, b, 2.0, 0.0, 9.0);
        let late = slide(a, b, 2.0, 2.4, 9.0);
        for t in [2.4, 2.5, 2.71, 2.95, 4.0] {
            assert!((whole.at(t).y - late.at(t - 2.4).y).abs() < 1.5, "{t}");
        }
        assert!(!slide(a, b, 2.0, 0.0, 1.5).animated() && slide(a, b, 2.0, 5.0, 9.0).v == b);
    }
}
