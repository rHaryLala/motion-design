//! Le bandeau de nom : qui parle, et sa fonction. Il entre, reste, puis repart tout seul.
//! L'origine du calque est au milieu de son bord gauche, ou de son bord droit s'il est aligné à droite.

use crate::{Ease, Within};
use crate::geom::Box2;
use crate::label::stage;
use crate::model::{Color, Dir, TextProps};
use crate::text::LAYOUTS;
use serde::{Deserialize, Serialize};
use tiny_skia::{Path, PathBuilder, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BannerStyle {
    /// Barre de couleur, nom, fonction dans une boîte.
    Bar,
    /// Deux boîtes décalées.
    Boxes,
    /// Logo, puis bande de couleur.
    Emblem,
    /// Nom sur un filet.
    Line,
    /// Deux carrés, puis le nom.
    Squares,
    /// Information en direct : mention, titre, phrase.
    Live,
    /// Prénom et nom sur deux lignes décalées, qui arrivent en se brouillant.
    Offset,
}

impl BannerStyle {
    pub const ALL: [(BannerStyle, &'static str); 7] = [
        (BannerStyle::Offset, "Décalé"),
        (BannerStyle::Bar, "Barre"),
        (BannerStyle::Boxes, "Deux boîtes"),
        (BannerStyle::Emblem, "Avec logo"),
        (BannerStyle::Line, "Filet"),
        (BannerStyle::Squares, "Carrés"),
        (BannerStyle::Live, "En direct"),
    ];

    /// Police, graisse et majuscules du nom.
    fn face(self) -> (&'static str, u16, bool) {
        match self {
            BannerStyle::Bar => ("Montserrat", 800, true),
            BannerStyle::Boxes | BannerStyle::Emblem => ("Oswald", 600, true),
            BannerStyle::Line => ("Inter", 800, true),
            BannerStyle::Squares => ("Montserrat", 800, false),
            BannerStyle::Live => ("Oswald", 600, false),
            BannerStyle::Offset => ("Archivo Expanded", 900, true),
        }
    }

    /// Mention d'exemple, et temps que met le bandeau à entrer.
    fn starts(self) -> (&'static str, f32) {
        match self {
            BannerStyle::Offset => ("Zurcher", 1.6),
            _ => ("En direct", 0.9),
        }
    }

    /// Vrai si une partie des textes est posée à même l'image : il lui faut une ombre pour se lire.
    pub fn is_bare(self) -> bool {
        !matches!(self, BannerStyle::Boxes | BannerStyle::Live)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BannerProps {
    pub style: BannerStyle,
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// Mention au-dessus d'une information, « EN DIRECT », ou organisation d'une personne, devant son nom.
    #[serde(default)]
    pub tag: String,
    pub font: String,
    pub weight: u16,
    /// Taille du nom. Le reste s'y accorde.
    pub size: f32,
    #[serde(default)]
    pub caps: bool,
    /// Couleur des boîtes claires et des textes posés sur l'image.
    pub paper: Color,
    /// Couleur des textes dans les boîtes claires.
    pub ink: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<u64>,
    /// Aligné à droite : tout est retourné, sauf les lettres.
    #[serde(default)]
    pub right: bool,
    /// Largeur maximale : un nom plus long réduit le bandeau. 0 = sans limite.
    #[serde(default)]
    pub fit: f32,
    /// Temps que met le bandeau à entrer, puis à sortir. 0 = d'un coup.
    pub draw_in: f32,
    pub draw_out: f32,
}

/// Comment un morceau arrive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Act {
    /// Se découvre depuis un côté.
    Wipe(Dir),
    /// Glisse depuis un côté, sans sortir de sa place.
    Slide(Dir),
    /// Grandit d'un coup.
    Pop,
    /// Monte d'une ligne en se brouillant : couleurs séparées et bandes décalées.
    Glitch,
    /// Sort de derrière ce qui est dessiné après lui.
    Behind(f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tone {
    Accent,
    Paper,
    Ink,
    /// Ce qui se lit le mieux sur la couleur principale.
    OnAccent,
    Logo,
}

pub(crate) struct Part {
    pub path: Path,
    /// Sa place dans le bandeau. Pour un texte, la hauteur de ses majuscules.
    pub area: Box2,
    /// Place où il se montre : un texte y laisse ses accents et ses jambages.
    pub room: Box2,
    pub tone: Tone,
    pub act: Act,
    /// Moment de son arrivée, entre 0 et 1.
    pub when: (f32, f32),
}

/// Un bandeau mis en place.
pub(crate) struct Plan {
    pub parts: Vec<Part>,
    pub area: Box2,
}

/// Un texte d'une ligne, mesuré : sa forme, sa largeur, et la hauteur de ses majuscules.
struct Line {
    path: Path,
    ink: Box2,
    cap: (f32, f32),
}

fn line(text: &str, font: &str, weight: u16, size: f32, tracking: f32, caps: bool) -> Option<Line> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let of = |s: &str| {
        let lay = LAYOUTS.get(&TextProps { tracking, caps, ..TextProps::new(s, font, weight, size) });
        let mut b = PathBuilder::new();
        lay.whole.iter().for_each(|p| b.push_path(&p.path));
        b.finish()
    };
    let path = of(&text)?;
    let ink = Box2::of_path(&path);
    let cap = Box2::of_path(&of("H")?);
    Some(Line { path, ink, cap: (cap.y0, cap.y1) })
}

impl Line {
    fn w(&self) -> f32 {
        self.ink.w()
    }

    fn cap(&self) -> f32 {
        self.cap.1 - self.cap.0
    }
}

impl BannerProps {
    /// Un bandeau neuf, pour une image de `w` × `h`.
    pub fn fresh(style: BannerStyle, w: f32, h: f32) -> BannerProps {
        let (font, weight, caps) = style.face();
        let live = style == BannerStyle::Live;
        let (tag, draw_in) = style.starts();
        BannerProps {
            style,
            name: if live { "Titre de l'information" } else { "Prénom Nom" }.into(),
            role: if live { "Une phrase qui explique, sur une ligne" } else { "Fonction, faculté" }.into(),
            tag: tag.into(),
            font: font.into(),
            weight,
            size: w.min(h) * 0.07,
            caps,
            paper: Color::WHITE,
            ink: Color::hex(0x141416),
            logo: None,
            right: false,
            fit: w * 0.88,
            draw_in,
            draw_out: 0.6,
        }
    }

    /// Change de style en gardant les textes, les couleurs et la taille.
    pub fn restyle(&mut self, style: BannerStyle) {
        let (font, weight, caps) = style.face();
        // La mention et la durée d'exemple suivent le style ; celles qu'on a choisies restent.
        let (old, new) = (self.style.starts(), style.starts());
        if self.tag == old.0 {
            self.tag = new.0.into();
        }
        if self.draw_in == old.1 {
            self.draw_in = new.1;
        }
        (self.style, self.font, self.weight, self.caps) = (style, font.into(), weight, caps);
    }

    pub(crate) fn sanitize(&mut self) {
        let sane = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.within(lo, hi) } else { or };
        self.size = sane(self.size, 4.0, 2000.0, 60.0);
        self.fit = sane(self.fit, 0.0, 2e4, 0.0);
        (self.draw_in, self.draw_out) = (sane(self.draw_in, 0.0, 30.0, 0.9), sane(self.draw_out, 0.0, 30.0, 0.6));
    }

    /// Avancement, de 0 à 1, `t` secondes après le début d'un calque qui dure `len`. Un calque trop court pour son
    /// entrée et sa sortie les raccourcit : le nom se lit toujours un instant.
    #[cfg(test)]
    pub(crate) fn drawn(&self, t: f64, len: f64, own_in: bool, own_out: bool) -> f32 {
        let (a, b) = self.phases(t, len, own_in, own_out);
        a.min(b)
    }

    /// Avancement de l'entrée, et ce qui reste avant la fin de la sortie.
    pub(crate) fn phases(&self, t: f64, len: f64, own_in: bool, own_out: bool) -> (f32, f32) {
        let (a, b) = (if own_in { self.draw_in as f64 } else { 0.0 }, if own_out { self.draw_out as f64 } else { 0.0 });
        let k = (len * 0.7 / (a + b).max(1e-6)).min(1.0);
        let part = |x: f64, d: f64| if d > 0.0 { (x / d).clamp(0.0, 1.0) as f32 } else { 1.0 };
        (part(t, a * k), part(len - t, b * k))
    }

    pub(crate) fn plan(&self) -> Plan {
        let p = self.at_size(self.size);
        let w = p.area.w();
        if self.fit > 1.0 && w > self.fit { self.at_size(self.size * self.fit / w) } else { p }
    }

    /// Place qu'il prend dans son calque.
    pub fn area(&self) -> Box2 {
        self.plan().area
    }

    fn at_size(&self, s: f32) -> Plan {
        let mut m = Mason { s, parts: Vec::new() };
        let name = |weight, text: &str| line(text, &self.font, weight, s, 0.0, self.caps);
        let small = |text: &str, font, weight, k: f32, track, caps| line(text, font, weight, s * k, track, caps);
        let (left, up, down) = (Dir::Left, Dir::Up, Dir::Down);
        match self.style {
            BannerStyle::Bar => {
                let (name, role) = (name(self.weight, &self.name), small(&self.role, "Montserrat", 700, 0.52, 0.0, false));
                let h = if name.is_some() && role.is_some() { 2.16 } else { 1.0 };
                let x = 0.7;
                m.fill(0.0, -h / 2.0, 0.32, h / 2.0, Tone::Accent, Act::Wipe(down), (0.0, 0.4));
                if let Some(n) = name {
                    let c = n.cap() / s / 2.0;
                    let y = if role.is_some() { -h / 2.0 + c + 0.04 } else { 0.0 };
                    m.text(n, x, y, Tone::Paper, Act::Slide(left), (0.25, 0.75));
                }
                if let Some(r) = role {
                    let w = r.w() / s + 0.64;
                    m.fill(x, h / 2.0 - 1.0, x + w, h / 2.0, Tone::Paper, Act::Wipe(left), (0.4, 0.8));
                    m.text(r, x + 0.32, h / 2.0 - 0.5, Tone::Ink, Act::Slide(left), (0.55, 1.0));
                }
            }
            BannerStyle::Boxes => {
                let (name, role) = (name(self.weight, &self.name), small(&self.role, "Oswald", 500, 0.48, 40.0, true));
                // Le nom d'abord, dans la boîte du dessus : la seconde sort de derrière elle.
                let y = if role.is_some() { -1.32 } else { -0.86 };
                let base = if name.is_some() { y + 1.72 } else { -0.5 };
                if let Some(r) = role {
                    let (x, w) = (if name.is_some() { 0.6 } else { 0.0 }, r.w() / s + 0.74);
                    let act = if name.is_some() { Act::Behind(0.0, -1.0) } else { Act::Wipe(left) };
                    m.fill(x, base - 0.04, x + w, base + 0.98, Tone::Accent, act, (0.4, 0.8));
                    m.text(r, x + 0.37, base + 0.48, Tone::OnAccent, Act::Slide(up), (0.55, 1.0));
                }
                if let Some(n) = name {
                    let w = n.w() / s + 0.92;
                    m.fill(0.0, y, w, y + 1.72, Tone::Paper, Act::Wipe(left), (0.0, 0.5));
                    m.text(n, 0.46, y + 0.86, Tone::Ink, Act::Slide(down), (0.2, 0.7));
                }
            }
            BannerStyle::Emblem => {
                let (name, role) = (name(self.weight, &self.name), small(&self.role, "Montserrat", 600, 0.52, 0.0, false));
                let (d, x) = (2.3, 2.75);
                let long = name.as_ref().map_or(0.0, |n| n.w() / s).max(4.0) + 1.0;
                m.fill(d / 2.0, -0.86, x + long, 0.86, Tone::Accent, Act::Wipe(left), (0.2, 0.65));
                if let Some(n) = name {
                    m.text(n, x, 0.0, Tone::OnAccent, Act::Slide(left), (0.35, 0.8));
                }
                if let Some(r) = role {
                    let y = 0.86 + 0.34 + r.cap() / s / 2.0;
                    m.text(r, x, y, Tone::Paper, Act::Slide(up), (0.6, 1.0));
                }
                m.fill(0.0, -d / 2.0, d, d / 2.0, Tone::Logo, Act::Pop, (0.0, 0.4));
            }
            BannerStyle::Line => {
                let text = self.name.split_whitespace().collect::<Vec<_>>();
                let (first, last) = text.split_at(text.len().saturating_sub(1));
                // Le prénom en maigre, le nom en gras.
                let thin = name(300.min(self.weight), &first.join(" "));
                let bold = name(self.weight, &last.join(" "));
                let role = small(&self.role, "Montserrat", 600, 0.47, 0.0, false);
                let wide = |t: &Option<Line>| t.as_ref().map_or(0.0, |t| t.w() / s);
                let gap = if thin.is_some() { 0.32 } else { 0.0 };
                let long = (wide(&thin) + gap + wide(&bold)).max(wide(&role)).max(2.0);
                // Retourné ou non, le prénom se lit avant le nom.
                let at = if self.right { (wide(&bold) + gap, 0.0) } else { (0.0, wide(&thin) + gap) };
                for (n, x) in [(thin, at.0), (bold, at.1)] {
                    if let Some(n) = n {
                        let y = -0.34 - n.cap() / s / 2.0;
                        m.text(n, x, y, Tone::Paper, Act::Slide(down), (0.3, 0.8));
                    }
                }
                m.fill(0.0, -0.035, long + 0.3, 0.035, Tone::Paper, Act::Wipe(left), (0.0, 0.5));
                m.fill(0.0, -0.1, 1.55, 0.1, Tone::Accent, Act::Wipe(left), (0.15, 0.5));
                if let Some(r) = role {
                    let y = 0.36 + r.cap() / s / 2.0;
                    m.text(r, 0.0, y, Tone::Paper, Act::Slide(up), (0.5, 1.0));
                }
            }
            BannerStyle::Squares => {
                let (name, role) = (name(self.weight, &self.name), small(&self.role, "Montserrat", 700, 0.38, 180.0, true));
                let (a, x) = (0.78, 1.95);
                m.fill(a, 0.0, a * 2.0, a, Tone::Accent, Act::Behind(-a, -a), (0.2, 0.6));
                m.fill(0.0, -a, a, 0.0, Tone::Paper, Act::Pop, (0.0, 0.35));
                let two = name.is_some() && role.is_some();
                if let Some(n) = name {
                    let y = if two { -a + n.cap() / s / 2.0 + 0.06 } else { 0.0 };
                    m.text(n, x, y, Tone::Paper, Act::Slide(left), (0.35, 0.85));
                }
                if let Some(r) = role {
                    let y = if two { a - r.cap() / s / 2.0 - 0.1 } else { 0.0 };
                    m.text(r, x, y, Tone::Paper, Act::Slide(left), (0.5, 1.0));
                }
            }
            BannerStyle::Live => {
                let (name, role) = (name(self.weight, &self.name), small(&self.role, "Oswald", 500, 0.47, 10.0, false));
                let tag = small(&self.tag, "Oswald", 600, 0.46, 130.0, true);
                let wide = |t: &Option<Line>| t.as_ref().map_or(0.0, |t| t.w() / s);
                let long = wide(&name).max(wide(&role)).max(3.0) + 0.94;
                if let Some(r) = role {
                    m.fill(0.0, 0.82, long, 1.84, Tone::Accent, if name.is_some() { Act::Behind(0.0, -1.0) } else { Act::Wipe(left) }, (0.35, 0.75));
                    m.text(r, 0.47, 1.33, Tone::OnAccent, Act::Slide(left), (0.55, 1.0));
                }
                if let Some(t) = tag {
                    let w = t.w() / s + 0.74;
                    m.fill(0.0, -1.84, w, -0.8, Tone::Ink, Act::Behind(0.0, 1.04), (0.5, 0.85));
                    m.text(t, 0.37, -1.32, Tone::Paper, Act::Slide(down), (0.6, 1.0));
                }
                if let Some(n) = name {
                    m.fill(0.0, -0.84, long, 0.86, Tone::Paper, Act::Wipe(left), (0.0, 0.5));
                    m.text(n, 0.47, 0.01, Tone::Ink, Act::Slide(down), (0.2, 0.7));
                }
            }
            BannerStyle::Offset => self.offset(&mut m),
        }
        let mut parts = m.parts;
        if self.right {
            parts.iter_mut().for_each(Part::flip);
        }
        let area = parts.iter().fold(Box2::EMPTY, |a, p| a.union(&p.area));
        let end = s * if self.right { -2.0 } else { 2.0 };
        let area = if area.is_empty() { Box2::new(end.min(0.0), -s / 2.0, end.max(0.0), s / 2.0) } else { area };
        // Toujours centré sur l'origine, qu'il ait une fonction ou non.
        let lift = -(area.y0 + area.y1) / 2.0;
        for p in &mut parts {
            p.shift(0.0, lift);
        }
        Plan { parts, area: Box2::new(area.x0, area.y0 + lift, area.x1, area.y1 + lift) }
    }
}

impl BannerProps {
    /// Le nom sur deux lignes, la seconde plus à droite. La fonction est au bout de la première, l'organisation
    /// devant la seconde.
    fn offset(&self, m: &mut Mason) {
        let s = m.s;
        let words: Vec<&str> = self.name.split_whitespace().collect();
        let count = |w: &[&str]| w.iter().map(|w| w.chars().count() + 1).sum::<usize>();
        // Les deux lignes ont à peu près la même longueur, même avec plusieurs prénoms.
        let cut = (1..words.len()).min_by_key(|&i| count(&words[..i]).max(count(&words[i..]))).unwrap_or(words.len());
        let big = |w: &[&str]| line(&w.join(" "), &self.font, self.weight, s, -20.0, self.caps);
        let small = |t: &str| line(t, "Archivo Expanded", 500, s * 0.3, 10.0, true);
        let (one, two) = (big(&words[..cut]), big(&words[cut..]));
        let (role, tag) = (small(&self.role), small(&self.tag));
        let wide = |l: &Option<Line>| l.as_ref().map_or(0.0, |l| l.w() / s);
        let tall = |l: &Option<Line>| l.as_ref().map_or(0.0, |l| l.cap() / s);
        let (cap, tiny, gap, air) = (tall(&one).max(0.3), tall(&role).max(tall(&tag)), 0.26, 0.26);
        // Où commence la seconde ligne.
        let indent = if two.is_some() { (wide(&one) * 0.46).max(if tag.is_some() { wide(&tag) + air + 0.15 } else { 0.0 }) } else { 0.0 };
        let (first, below) = (wide(&one), cap + gap);
        // Retourné, chaque ligne se lit toujours de gauche à droite.
        let turn = |x: f32, w: f32, row: f32| if self.right { row - x - w } else { x };
        let (row1, row2) = (first + if role.is_some() && one.is_some() { air + wide(&role) } else { wide(&role) }, indent + wide(&two));
        let at_role = if one.is_some() { first + air } else { 0.0 };
        let w = (wide(&role), wide(&tag), wide(&two));
        if let Some(r) = role {
            m.text(r, turn(at_role, w.0, row1), cap - tiny / 2.0, Tone::Paper, Act::Glitch, (0.5, 1.0));
        }
        if let Some(t) = tag {
            let x = if two.is_some() { indent - air - w.1 } else { 0.0 };
            m.text(t, turn(x, w.1, row2.max(w.1)), below + tiny / 2.0, Tone::Paper, Act::Glitch, (0.55, 1.0));
        }
        if let Some(l) = two {
            m.text(l, turn(indent, w.2, row2), below + cap / 2.0, Tone::Paper, Act::Glitch, (0.14, 0.95));
        }
        if let Some(l) = one {
            m.text(l, turn(0.0, first, row1), cap / 2.0, Tone::Paper, Act::Glitch, (0.0, 0.88));
        }
    }
}

/// Pose les morceaux, en comptant en tailles de nom.
struct Mason {
    s: f32,
    parts: Vec<Part>,
}

impl Mason {
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, tone: Tone, act: Act, when: (f32, f32)) {
        let s = self.s;
        let area = Box2::new(x0 * s, y0 * s, x1 * s, y1 * s);
        let Some(path) = crate::geom::polygon(&area.corners()) else { return };
        let act = if let Act::Behind(x, y) = act { Act::Behind(x * s, y * s) } else { act };
        self.parts.push(Part { path, area, room: area, tone, act, when });
    }

    /// Texte dont le bord gauche est à `x` et le milieu des majuscules à `y`.
    fn text(&mut self, l: Line, x: f32, y: f32, tone: Tone, act: Act, when: (f32, f32)) {
        let s = self.s;
        let (dx, dy) = (x * s - l.ink.x0, y * s - (l.cap.0 + l.cap.1) / 2.0);
        let Some(path) = l.path.clone().transform(Transform::from_translate(dx, dy)) else { return };
        let ink = Box2::of_path(&path);
        let (top, low, m) = (l.cap.0 + dy, l.cap.1 + dy, l.cap() * 0.42);
        // Un accent ou un jambage ne déplace pas le bandeau : seules les majuscules comptent.
        let area = Box2::new(ink.x0, top, ink.x1, low);
        let room = ink.union(&Box2::new(area.x0 - s * 0.05, top - m, area.x1 + s * 0.05, low + m));
        self.parts.push(Part { path, area, room, tone, act, when });
    }
}

impl Part {
    fn shift(&mut self, dx: f32, dy: f32) {
        let mv = |b: Box2| Box2::new(b.x0 + dx, b.y0 + dy, b.x1 + dx, b.y1 + dy);
        (self.area, self.room) = (mv(self.area), mv(self.room));
        if let Some(p) = self.path.clone().transform(Transform::from_translate(dx, dy)) {
            self.path = p;
        }
    }

    /// De l'autre côté de l'origine. Les lettres ne se retournent pas.
    fn flip(&mut self) {
        self.shift(-self.area.x0 - self.area.x1, 0.0);
        let turn = |d: Dir| match d {
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
            d => d,
        };
        self.act = match self.act {
            Act::Wipe(d) => Act::Wipe(turn(d)),
            Act::Slide(d) => Act::Slide(turn(d)),
            Act::Behind(x, y) => Act::Behind(-x, y),
            Act::Pop => Act::Pop,
            Act::Glitch => Act::Glitch,
        };
    }

    /// Où il en est quand le bandeau en est à `done`.
    pub fn shown(&self, done: f32) -> f32 {
        stage(done, self.when.0, self.when.1)
    }

    /// Un texte brouillé, quand il en est à `k` : ses copies de couleur, puis ses bandes, du dessous vers le dessus.
    pub fn glitched(&self, done: f32) -> Vec<Shard> {
        let k = ((done - self.when.0) / (self.when.1 - self.when.0)).clamp(0.0, 1.0);
        if k <= 0.0 {
            return Vec::new();
        }
        let whole = Shard { path: self.path.clone(), room: None, ink: None, alpha: 1.0 };
        if k >= 1.0 {
            return vec![whole];
        }
        // Il naît d'un trait, penché, puis se redresse. Les couleurs se rejoignent, s'écartent à peine une seconde
        // fois, comme une vague qui revient, et se posent : tout est continu, rien ne saute.
        let (tall, straight) = (Ease::Glide.apply((k / 0.6).min(1.0)).max(0.04), Ease::Glide.apply((k / 0.8).min(1.0)));
        let wave = ((k - 0.4) / 0.6).clamp(0.0, 1.0);
        let second = (wave * std::f32::consts::PI).sin().powi(2) * 0.45;
        let first = 1.0 - Ease::Glide.apply((k / 0.75).min(1.0));
        let force = first + second;
        let h = self.area.h();
        let (cx, cy) = self.area.center();
        let lean = -0.55 * (1.0 - straight);
        let shape = Transform::from_translate(-cx, -cy).post_concat(Transform::from_row(1.0, 0.0, lean, tall, 0.0, 0.0)).post_translate(cx, cy);
        let Some(path) = self.path.clone().transform(shape) else { return Vec::new() };
        let mut out = Vec::new();
        if force > 0.01 {
            for (way, ink) in [(-1.0, FRINGES[0]), (0.45, FRINGES[1]), (1.0, FRINGES[2])] {
                let mv = Transform::from_translate(way * force * h * 0.3, 0.0);
                if let Some(path) = path.clone().transform(mv) {
                    out.push(Shard { path, room: None, ink: Some(ink), alpha: (k / 0.06).min(1.0) });
                }
            }
        }
        // La lumière blanche arrive après les couleurs.
        let alpha = ((k - 0.1) / 0.2).clamp(0.0, 1.0);
        const STRIPS: u32 = 6;
        let (top, step) = (self.room.y0, self.room.h() / STRIPS as f32);
        for i in 0..STRIPS {
            // Chaque bande glisse de son côté et rejoint sa place.
            let dx = noise(i * 31 + 3) * h * 0.55 * (first + second * 0.35);
            let Some(path) = path.clone().transform(Transform::from_translate(dx, 0.0)) else { continue };
            let y = top + step * i as f32;
            let room = Box2::new(self.room.x0 - h * 2.0, y, self.room.x1 + h * 2.0, y + step);
            out.push(Shard { path, room: Some(room), ink: None, alpha });
        }
        out
    }
}

/// Rouge, vert et bleu, séparés comme sur un écran mal réglé.
const FRINGES: [Color; 3] = [Color::hex(0xFF1F3D), Color::hex(0x18E07A), Color::hex(0x1E4BFF)];

/// Un morceau de texte brouillé.
pub(crate) struct Shard {
    pub path: Path,
    /// La bande où il se montre, ou rien s'il est entier.
    pub room: Option<Box2>,
    /// Sa couleur, ou rien pour celle du texte.
    pub ink: Option<Color>,
    pub alpha: f32,
}

/// Toujours le même hasard, entre -1 et 1.
fn noise(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x5F35_6495;
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    ((x ^ (x >> 15)) >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(style: BannerStyle) -> BannerProps {
        BannerProps::fresh(style, 1920.0, 1080.0)
    }

    #[test]
    fn it_starts_at_its_origin_and_mirrors_on_the_right() {
        for (style, name) in BannerStyle::ALL {
            let mut b = of(style);
            let (a, n) = (b.plan().area, b.plan().parts.len());
            assert!(a.x0.abs() < 2.0 && a.x1 > 200.0 && (a.y0 + a.y1).abs() < 1.0, "{name} {a:?}");
            assert!(a.h() > 60.0 && a.h() < 330.0, "{name} {a:?}");
            b.right = true;
            let p = b.plan();
            assert!((p.area.x0 + a.x1).abs() < 1.0 && (p.area.x1 + a.x0).abs() < 1.0, "{name} {:?} {a:?}", p.area);
            assert_eq!(p.parts.len(), n);
        }
    }

    #[test]
    fn the_frame_follows_the_name_and_a_long_one_stays_in_the_picture() {
        for (style, name) in BannerStyle::ALL {
            let mut b = of(style);
            let short = b.area().w();
            b.name = "Marie-Antoinette Rakotomalala".into();
            assert!(b.area().w() > short * 1.2, "{name}");
            b.name = "Un nom vraiment beaucoup trop long ".repeat(6);
            let a = b.area();
            assert!(a.w() <= b.fit * 1.01 && a.w() > b.fit * 0.9, "{name} {a:?}");
        }
    }

    #[test]
    fn an_empty_text_takes_its_box_with_it() {
        for (style, name) in BannerStyle::ALL {
            let whole = of(style).plan().parts.len();
            let bare = BannerProps { role: "  ".into(), ..of(style) }.plan();
            assert!(bare.parts.len() < whole && bare.area.h() < of(style).area().h() + 1.0, "{name}");
            let none = BannerProps { name: String::new(), role: String::new(), tag: String::new(), ..of(style) };
            let a = none.area();
            assert!(a.w() > 20.0 && a.h() > 10.0, "{name} {a:?}");
        }
    }

    #[test]
    fn accents_do_not_move_the_line() {
        for (style, name) in BannerStyle::ALL {
            let room = |n: &str| {
                let p = BannerProps { name: n.into(), ..of(style) }.plan();
                let t = p.parts.iter().filter(|p| matches!(p.act, Act::Slide(_))).map(|p| p.room.h()).fold(0.0, f32::max);
                (p.area.y0, t)
            };
            let (a, b) = (room("Anna Rabe"), room("Éléa Çoigny"));
            assert!((a.0 - b.0).abs() < 8.0 && (a.1 - b.1).abs() < 8.0, "{name} {a:?} {b:?}");
        }
    }

    #[test]
    fn it_comes_and_goes_even_when_it_is_too_short() {
        let b = of(BannerStyle::Bar);
        assert_eq!([0.0, 0.45, 0.9, 4.3, 5.0].map(|t| b.drawn(t, 5.0, true, true)), [0.0, 0.5, 1.0, 1.0, 0.0]);
        // Une seconde : l'entrée et la sortie se partagent sept dixièmes, le nom reste le temps qui reste.
        let short: Vec<f32> = (0..=20).map(|i| b.drawn(i as f64 / 20.0, 1.0, true, true)).collect();
        assert!(short.iter().filter(|v| **v > 0.999).count() >= 5, "{short:?}");
        assert_eq!(b.drawn(0.0, 5.0, false, true), 1.0);
    }
}
