//! Le projet et ses calques, tels qu'ils sont enregistrés dans un fichier `.motion`.

use crate::Within;
use crate::anim::{Anim, Lerp};
use crate::audio::{Audio, Sound};
use crate::banner::BannerProps;
use crate::block::{Block, Held};
use crate::camera::Camera;
use crate::captions::{Source, Track};
use crate::center::Center;
use crate::neat::Neat;
use crate::steady::Steady;
use crate::cut::{Brain, Cut, CutMode, Mask, Net, Touch};
use crate::follow::{self, Follow};
use crate::grade::{Cube, Grade};
use crate::label::LabelProps;
use crate::outline::{self, Outline};
use crate::paper::{Mount, MountStyle};
use crate::presets::{LoopMotion, Motion, Preset};
use crate::ramp::{Pace, Ramp};
use crate::relief::{Relief, Slopes};
use crate::sfx::Sfx;
use crate::studio::Care;
use crate::video::{Shot, Video};
use crate::want::{Want, wish};
use crate::wipe::Wipe;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// 6 : fond supprimé. 8 : bruitages attachés. 10 : calques qui suivent un objet. 13 : bandeaux de nom, logos en relief.
pub const FORMAT_VERSION: u32 = 28;

// ---------------------------------------------------------------- couleurs

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Color = Color::hex(0xFFFFFF);
    pub const BLACK: Color = Color::hex(0x000000);
    pub const CLEAR: Color = Color { r: 0, g: 0, b: 0, a: 0 };

    pub const fn hex(rgb: u32) -> Color {
        Color { r: (rgb >> 16) as u8, g: (rgb >> 8) as u8, b: rgb as u8, a: 255 }
    }

    pub const fn alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }

    /// Assombrit (< 1) ou éclaircit (> 1) sans toucher à l'opacité.
    pub fn shade(self, k: f32) -> Color {
        let f = |c: u8| {
            if k <= 1.0 {
                (c as f32 * k) as u8
            } else {
                (c as f32 + (255.0 - c as f32) * (k - 1.0).min(1.0)) as u8
            }
        };
        Color { r: f(self.r), g: f(self.g), b: f(self.b), a: self.a }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn parse(s: &str) -> Option<Color> {
        let s = s.trim().trim_start_matches('#');
        if !s.is_ascii() {
            return None;
        }
        let n = u32::from_str_radix(s, 16).ok()?;
        match s.len() {
            6 => Some(Color::hex(n)),
            8 => Some(Color::hex(n >> 8).alpha(n as u8)),
            _ => None,
        }
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("couleur invalide : {s}")))
    }
}

impl Lerp for Color {
    fn lerp(&self, o: &Color, p: f32) -> Color {
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * p).round().clamp(0.0, 255.0) as u8;
        Color { r: f(self.r, o.r), g: f(self.g, o.g), b: f(self.b, o.b), a: f(self.a, o.a) }
    }
}

// ---------------------------------------------------------------- vecteurs

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Lerp for Vec2 {
    fn lerp(&self, o: &Vec2, p: f32) -> Vec2 {
        vec2(self.x.lerp(&o.x, p), self.y.lerp(&o.y, p))
    }
}

// ---------------------------------------------------------------- apparence

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillMode {
    None,
    Solid,
    Linear,
    Radial,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub mode: FillMode,
    pub c1: Anim<Color>,
    pub c2: Anim<Color>,
    /// Degrés, 0 = de gauche à droite, 90 = de haut en bas.
    pub angle: f32,
}

impl Fill {
    pub fn solid(c: Color) -> Fill {
        Fill { mode: FillMode::Solid, c1: c.into(), c2: c.shade(0.5).into(), angle: 90.0 }
    }
    pub fn linear(a: Color, b: Color, angle: f32) -> Fill {
        Fill { mode: FillMode::Linear, c1: a.into(), c2: b.into(), angle }
    }
    pub fn radial(inner: Color, outer: Color) -> Fill {
        Fill { mode: FillMode::Radial, c1: inner.into(), c2: outer.into(), angle: 0.0 }
    }
    pub fn none() -> Fill {
        Fill { mode: FillMode::None, ..Fill::solid(Color::WHITE) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: Color,
    pub offset: Vec2,
    pub blur: f32,
}

impl Default for Shadow {
    fn default() -> Self {
        Shadow { color: Color::BLACK.alpha(140), offset: vec2(0.0, 12.0), blur: 24.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glow {
    pub color: Color,
    pub radius: f32,
    /// 0..2
    pub strength: f32,
}

impl Default for Glow {
    fn default() -> Self {
        Glow { color: Color::hex(0x4DA3FF), radius: 40.0, strength: 1.0 }
    }
}

/// Reflet lumineux qui traverse le calque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shine {
    pub color: Color,
    /// Premier passage, en secondes depuis le début du calque.
    pub delay: f32,
    /// Durée d'un passage.
    pub sweep: f32,
    /// Temps entre deux passages.
    pub every: f32,
    /// Largeur de la bande, en part de la largeur du calque.
    pub width: f32,
}

impl Default for Shine {
    fn default() -> Self {
        Shine { color: Color::WHITE.alpha(200), delay: 1.0, sweep: 0.8, every: 3.0, width: 0.25 }
    }
}

/// Trait de surligneur derrière un texte, tracé ligne après ligne.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub color: Color,
    /// Départ du trait, en secondes depuis le début du calque.
    pub delay: f32,
    /// Durée pour tout le texte.
    pub dur: f32,
}

impl Default for Marker {
    fn default() -> Self {
        Marker { color: Color::hex(0xFFE04A), delay: 0.6, dur: 0.6 }
    }
}

/// Épaisseur 3D : le calque est extrudé vers l'arrière.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extrude {
    pub depth: f32,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Screen,
    Add,
    Multiply,
    Overlay,
}

impl Blend {
    pub const ALL: [(Blend, &'static str); 5] = [
        (Blend::Normal, "Normal"),
        (Blend::Screen, "Éclaircir"),
        (Blend::Add, "Lumière"),
        (Blend::Multiply, "Assombrir"),
        (Blend::Overlay, "Incruster"),
    ];
}

// ---------------------------------------------------------------- contenus

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextProps {
    pub text: String,
    pub font: String,
    pub weight: u16,
    #[serde(default)]
    pub italic: bool,
    pub size: f32,
    /// Espacement des lettres, en millièmes de la taille.
    #[serde(default)]
    pub tracking: f32,
    pub line_height: f32,
    pub align: Align,
    #[serde(default)]
    pub caps: bool,
    /// Bandeau défilant : pixels par seconde, 0 = texte fixe.
    #[serde(default)]
    pub ticker: f32,
    /// Largeur visible du bandeau.
    #[serde(default)]
    pub ticker_width: f32,
    /// Largeur maximale : un texte plus long est réduit pour tenir dedans. 0 = sans limite.
    #[serde(default)]
    pub fit: f32,
    /// Un curseur qui clignote derrière la dernière lettre écrite.
    #[serde(default, skip_serializing_if = "is_no")]
    pub caret: bool,
    /// Le texte devient un autre texte, en tournant comme un compteur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
    /// Le premier nombre du texte monte depuis zéro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tally: Option<Tally>,
    /// Texte dit par une voix : l'instant de chaque mot, en secondes depuis le début du calque.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spoken: Vec<f32>,
    /// La dernière ligne, mise en valeur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub punch: Option<Punch>,
    /// Le texte répété au-dessus de lui-même, coupé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<Echo>,
}

/// Des copies d'un texte, empilées au-dessus de lui : chacune ne montre que le haut de ses lettres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Echo {
    pub count: u32,
    /// Part visible de la première copie ; la suivante en montre la même part, et ainsi de suite.
    pub cut: f32,
}

impl Echo {
    pub const COUNTS: std::ops::RangeInclusive<u32> = 1..=6;
    pub const CUTS: std::ops::RangeInclusive<f32> = 0.2..=1.0;

    /// Haut et part visible de chaque copie d'un texte haut de `h`, de la plus proche à la plus lointaine :
    /// distances vers le haut, comptées depuis le haut du texte.
    pub(crate) fn rows(&self, h: f32) -> Vec<(f32, f32)> {
        let cut = if self.cut.is_finite() { self.cut.within(*Self::CUTS.start(), *Self::CUTS.end()) } else { 0.68 };
        let (mut up, mut part) = (0.0, 1.0);
        (0..self.count.min(*Self::COUNTS.end()))
            .map(|_| {
                part *= cut;
                up += h * (part + 0.07);
                (up, h * part)
            })
            .collect()
    }
}

/// La dernière ligne d'un texte, plus grande que les autres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Punch {
    /// Sa taille par rapport aux autres lignes.
    pub scale: f32,
    pub weight: u16,
}

/// Un nombre qui monte de zéro jusqu'à sa valeur : « 95 % » passe par 12, 40, 78…
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tally {
    /// Début, en secondes depuis celui du calque.
    pub at: f32,
    pub dur: f32,
}

impl Tally {
    /// Le premier nombre d'un texte : 3, 2 500, 4,5. Un chiffre après une espace le prolonge par groupes de trois.
    fn number(text: &str) -> Option<std::ops::Range<usize>> {
        let from = text.find(|c: char| c.is_ascii_digit())?;
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let mut to = from + digits(&text[from..]);
        while to - from <= 15 {
            let Some(c) = text[to..].chars().next() else { break };
            let rest = &text[to + c.len_utf8()..];
            let n = digits(rest);
            let joined = match c {
                ' ' | '\u{a0}' | '\u{202f}' => n == 3,
                ',' | '.' => n > 0 && !text[from..to].contains([',', '.']),
                _ => false,
            };
            if !joined {
                break;
            }
            to += c.len_utf8() + n;
        }
        Some(from..to)
    }

    /// Vrai si le texte contient un nombre à compter.
    pub fn suits(text: &str) -> bool {
        Self::number(text).is_some()
    }

    /// Le texte `t` secondes après le début du calque. Rien : il est arrivé.
    pub fn text(&self, text: &str, t: f64) -> Option<String> {
        let k = ((t as f32 - self.at) / self.dur.max(0.01)).clamp(0.0, 1.0);
        if k >= 1.0 {
            return None;
        }
        let r = Self::number(text)?;
        let goal = &text[r.clone()];
        let whole: u64 = goal.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()?;
        let now = (whole as f64 * crate::Ease::Out.apply(k) as f64).round() as u64;
        // On remplit les chiffres depuis la fin : les espaces et la virgule gardent leur place.
        let spot = goal.rfind([',', '.']).map_or(0, |i| goal.len() - i - 1);
        let mut left = now;
        let mut back = Vec::new();
        for (n, c) in goal.chars().rev().enumerate() {
            let fixed = n <= spot + usize::from(spot > 0);
            // « 007 » garde ses zéros ; « 95 » ne devient pas « 05 ».
            if left == 0 && n > 0 && !fixed && !goal.starts_with('0') {
                break;
            }
            if c.is_ascii_digit() {
                back.push((b'0' + (left % 10) as u8) as char);
                left /= 10;
            } else {
                back.push(c);
            }
        }
        while back.last().is_some_and(|c| !c.is_ascii_digit()) {
            back.pop();
        }
        Some(format!("{}{}{}", &text[..r.start], back.into_iter().rev().collect::<String>(), &text[r.end..]))
    }
}

/// Ce que devient un texte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Next {
    pub text: String,
    /// Début, en secondes depuis celui du calque.
    pub at: f32,
    pub dur: f32,
}

impl Next {
    /// Ce qui suit un texte : 2027 après 2026, sinon le même.
    pub fn after(text: &str, at: f32) -> Next {
        let digits = text.chars().rev().take_while(char::is_ascii_digit).count();
        let (head, n) = text.split_at(text.len() - digits);
        let up = n.parse::<u64>().ok().and_then(|n| n.checked_add(1));
        let text = up.map_or(text.to_string(), |v| format!("{head}{v:0digits$}"));
        Next { text, at, dur: 1.2 }
    }

    /// De 0, encore l'ancien texte, à 1.
    pub fn progress(&self, t: f64) -> f32 {
        ((t as f32 - self.at) / self.dur.max(0.01)).clamp(0.0, 1.0)
    }
}

fn is_no(v: &bool) -> bool {
    !v
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl TextProps {
    /// Le texte montré `t` secondes après le début du calque.
    pub fn shown(&self, t: f64) -> std::borrow::Cow<'_, TextProps> {
        match self.next.as_ref().filter(|n| n.progress(t) >= 0.5 && self.ticker == 0.0) {
            Some(n) => std::borrow::Cow::Owned(TextProps { text: n.text.clone(), next: None, ..self.clone() }),
            None => match self.tally.filter(|_| self.ticker == 0.0).and_then(|c| c.text(&self.text, t)) {
                Some(text) => std::borrow::Cow::Owned(TextProps { text, ..self.clone() }),
                None => std::borrow::Cow::Borrowed(self),
            },
        }
    }

    pub fn new(text: &str, font: &str, weight: u16, size: f32) -> TextProps {
        TextProps {
            text: text.into(),
            font: font.into(),
            weight,
            italic: false,
            size,
            tracking: 0.0,
            line_height: 1.1,
            align: Align::Center,
            caps: false,
            ticker: 0.0,
            ticker_width: 1200.0,
            fit: 0.0,
            caret: false,
            next: None,
            tally: None,
            spoken: Vec::new(),
            punch: None,
            echo: None,
        }
    }

    /// Instant du mot `i`. Un mot ajouté après coup vient à la suite des autres.
    pub fn said(&self, i: usize) -> f32 {
        match (self.spoken.get(i), self.spoken.last()) {
            (Some(t), _) => *t,
            (None, Some(last)) => last + (i + 1 - self.spoken.len()) as f32 * SPOKEN_GAP,
            _ => 0.0,
        }
    }

    /// Déplace le mot `i`, sans qu'il croise ses voisins.
    pub fn say(&mut self, i: usize, t: f32) {
        let n = crate::text::words(&self.text).len();
        let all: Vec<f32> = (0..n).map(|k| self.said(k)).collect();
        if i >= n {
            return;
        }
        let lo = if i > 0 { all[i - 1] + SPOKEN_APART } else { 0.0 };
        let hi = all.get(i + 1).map_or(f32::MAX, |t| t - SPOKEN_APART);
        self.spoken = all;
        self.spoken[i] = t.min(hi).max(lo);
    }
}

/// Deux mots ne tombent jamais ensemble.
pub const SPOKEN_APART: f32 = 0.04;
/// Entre deux mots dont on ne connaît pas l'instant.
pub const SPOKEN_GAP: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Triangle,
    Polygon,
    Star,
    Ring,
    Arrow,
    /// Flèche en coin, vers le bas à droite.
    Corner,
    Line,
    Cross,
    Paper,
    Tape,
    Barcode,
    Dotted,
    Corners,
    Handles,
    Scribble,
    /// Bulle de bande dessinée. Biseau : où pointe sa queue, de -1, à gauche, à 1.
    Bubble,
}

impl ShapeKind {
    pub const ALL: [(ShapeKind, &'static str); 18] = [
        (ShapeKind::Rect, "Rectangle"),
        (ShapeKind::Ellipse, "Cercle"),
        (ShapeKind::Triangle, "Triangle"),
        (ShapeKind::Polygon, "Polygone"),
        (ShapeKind::Star, "Étoile"),
        (ShapeKind::Ring, "Anneau"),
        (ShapeKind::Arrow, "Flèche"),
        (ShapeKind::Corner, "Flèche d'angle"),
        (ShapeKind::Line, "Ligne"),
        (ShapeKind::Cross, "Croix"),
        (ShapeKind::Paper, "Papier déchiré"),
        (ShapeKind::Tape, "Scotch"),
        (ShapeKind::Barcode, "Code-barres"),
        (ShapeKind::Dotted, "Cercle pointillé"),
        (ShapeKind::Corners, "Coins"),
        (ShapeKind::Handles, "Cadre à poignées"),
        (ShapeKind::Scribble, "Gribouillis"),
        (ShapeKind::Bubble, "Bulle"),
    ];

    /// Un petit signe d'affiche, qui se dessine morceau par morceau.
    pub fn is_detail(self) -> bool {
        matches!(self, ShapeKind::Barcode | ShapeKind::Dotted | ShapeKind::Corners | ShapeKind::Handles | ShapeKind::Scribble)
    }
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(k, _)| *k == self).unwrap().1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeProps {
    pub shape: ShapeKind,
    pub size: Anim<Vec2>,
    /// Rayon des coins (rectangle).
    #[serde(default)]
    pub radius: f32,
    /// Biseau horizontal en pixels (rectangle) : les bords penchés des habillages news.
    #[serde(default)]
    pub slant: f32,
    /// Nombre de côtés ou de branches. Papier : numéro de la déchirure. Code-barres, gribouillis : son numéro.
    #[serde(default = "five")]
    pub sides: u32,
    /// Étoile et anneau : taille intérieure, 0..1. Papier : profondeur de la déchirure. Détails d'affiche : épaisseur.
    #[serde(default = "half")]
    pub inner: f32,
    /// Anneau : portion dessinée, 0..1.
    #[serde(default = "full")]
    pub sweep: Anim<f32>,
}

fn five() -> u32 {
    5
}
fn half() -> f32 {
    0.5
}
fn full() -> Anim<f32> {
    1.0.into()
}

impl ShapeProps {
    pub fn new(shape: ShapeKind, w: f32, h: f32) -> ShapeProps {
        ShapeProps {
            shape,
            size: vec2(w, h).into(),
            radius: 0.0,
            slant: 0.0,
            sides: 5,
            inner: 0.5,
            sweep: 1.0.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageProps {
    pub asset: u64,
    pub size: Anim<Vec2>,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub look: PhotoLook,
    /// Présent si `asset` désigne une vidéo du projet au lieu d'une image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<Take>,
    /// Ce qui en est retiré.
    #[serde(default, skip_serializing_if = "Cut::is_default")]
    pub cut: Cut,
    /// Sans cadre, l'image entière prend la taille du calque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<Mount>,
    /// Éclairée comme un objet en relief. Son épaisseur est celle du calque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
    /// Ses parties sombres passent en blanc, pour un logo posé sur un fond sombre.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub light: bool,
    /// Décor rebouché d'une photo, qui se montre derrière son sujet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_of: Option<BackOf>,
    /// Ce qui en est effacé au pinceau, et remplacé par le décor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wipe: Option<Wipe>,
    /// Son sujet reste au milieu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Center>,
    /// La caméra ne tremble plus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steady: Option<Steady>,
    /// Son grain est retiré.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neat: Option<Neat>,
    /// Son étalonnage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Box<Grade>>,
    /// Elle s'illumine d'un coup, en blanc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flash: Option<Flash>,
    /// Partie montrée, une fois le sujet ramené au milieu. Calculée à chaque image.
    #[serde(skip)]
    pub view: Option<[f32; 4]>,
}

/// Le calque du sujet, et la photo dont ce décor a été tiré.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackOf {
    pub layer: u64,
    pub asset: u64,
}

/// Ce qui s'illumine dans une image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlashOn {
    /// Le sujet d'une photo, les personnes d'une vidéo.
    #[default]
    Subject,
    /// Tout ce qui se découpe sur le ciel.
    Scenery,
    All,
}

/// Un éclair : l'image, ou une partie, devient blanche d'un coup, puis revient.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flash {
    pub on: FlashOn,
    /// Le premier, en secondes depuis le début du calque.
    pub at: f32,
    /// Temps entre deux éclairs. 0 : un seul.
    #[serde(default)]
    pub every: f32,
    /// Temps qu'il met à s'éteindre.
    pub dur: f32,
    /// Il passe d'une tranche à l'autre, de gauche à droite.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slices: bool,
}

impl Default for Flash {
    fn default() -> Flash {
        Flash { on: FlashOn::Subject, at: 0.4, every: 0.0, dur: 0.35, slices: false }
    }
}

impl Flash {
    /// Tranches d'un éclair qui balaie l'image.
    pub const SLICES: usize = 6;
    const RISE: f32 = 0.03;
    const HOLD: f32 = 0.07;
    /// Retard d'une tranche sur la précédente.
    const LATE: f32 = 0.045;

    /// Force de l'éclair à cet instant, de 0 à 1, dans chaque tranche.
    pub fn levels(&self, t: f32) -> [f32; Flash::SLICES] {
        std::array::from_fn(|i| self.level(t - if self.slices { i as f32 * Flash::LATE } else { 0.0 }))
    }

    fn level(&self, t: f32) -> f32 {
        let since = t - self.at;
        if since < 0.0 {
            return 0.0;
        }
        let x = if self.every > 0.05 { since % self.every } else { since };
        let down = ((x - Flash::RISE - Flash::HOLD) / self.dur.max(0.02)).clamp(0.0, 1.0);
        (x / Flash::RISE).min(1.0) * (1.0 - down * down * (3.0 - 2.0 * down))
    }

    pub fn lit(&self, t: f32) -> bool {
        self.levels(t).iter().any(|l| *l > 0.004)
    }

    /// Ce qu'il faut découper dans l'image pour ne garder que ce qui s'illumine.
    pub fn cut(&self) -> Option<Cut> {
        let mode = match self.on {
            FlashOn::Subject => CutMode::Auto,
            FlashOn::Scenery => CutMode::Sky,
            FlashOn::All => return None,
        };
        Some(Cut { mode, ..Cut::default() })
    }
}

/// Ce qui passe devant un calque glissé dans une image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tuck {
    /// Tout ce qui se découpe sur le ciel : il est au fond, derrière les immeubles et les arbres.
    #[default]
    Sky,
    /// Le sujet d'une photo, les personnes d'une vidéo.
    Subject,
}

impl Tuck {
    pub fn cut(self) -> Cut {
        let mode = if self == Tuck::Sky { CutMode::Sky } else { CutMode::Auto };
        Cut { mode, ..Cut::default() }
    }
}

impl ImageProps {
    /// Vrai s'il faut reconnaître un sujet pour la montrer à l'instant `t` du calque.
    pub fn seeks(&self, t: f64) -> bool {
        self.cuts().any(|c| c.mode == CutMode::Auto) || self.cut.is_none() && self.flash.is_some_and(|f| f.on == FlashOn::Subject && f.lit(t as f32))
    }

    /// Tout ce qui y est découpé : la photo elle-même, et les zones de son étalonnage.
    pub fn cuts(&self) -> impl Iterator<Item = &Cut> {
        std::iter::once(&self.cut).chain(self.grade.iter().flat_map(|g| g.cuts()))
    }

    /// Une image entière, sans traitement.
    pub fn new(asset: u64, size: impl Into<Anim<Vec2>>) -> ImageProps {
        ImageProps { asset, size: size.into(), radius: 0.0, look: PhotoLook::default(), video: None, cut: Cut::default(), mount: None, relief: None, light: false, back_of: None, wipe: None, center: None, steady: None, neat: None, grade: None, flash: None, view: None }
    }
}

/// Vitesses possibles d'une vidéo.
pub const SPEEDS: std::ops::RangeInclusive<f64> = 0.1..=10.0;

/// Passage d'une vidéo montré par un calque, sa vitesse et son volume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    /// Début du passage dans le fichier.
    pub from: f64,
    /// Avance dans le passage au début du calque : durée à l'écran, multipliée par `speed`.
    /// Sert à une boucle dont on a coupé le début.
    #[serde(default)]
    pub skip: f64,
    #[serde(default)]
    pub looped: bool,
    /// Secondes du fichier montrées à chaque seconde.
    #[serde(default = "one")]
    pub speed: f64,
    /// Variation de la vitesse pendant la lecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp: Option<Ramp>,
    /// 1 : volume d'origine. Ses images clés comptent depuis le début du calque.
    #[serde(with = "crate::anim::level")]
    pub volume: Anim<f32>,
    #[serde(default)]
    pub muted: bool,
    /// Fond les images entre elles quand un ralenti en manque.
    #[serde(default = "yes")]
    pub smooth: bool,
}

fn one() -> f64 {
    1.0
}

impl Default for Take {
    fn default() -> Take {
        Take { from: 0.0, skip: 0.0, looped: false, speed: 1.0, ramp: None, volume: 1.0.into(), muted: false, smooth: true }
    }
}

impl Take {
    pub fn pace(&self) -> Pace {
        Pace { speed: self.speed, ramp: self.ramp }
    }

    /// Instant du fichier montré `x` secondes après le début du calque. Passé la fin,
    /// la vidéo reprend au début du passage, ou reste sur sa dernière image.
    pub fn source(&self, x: f64, total: f64) -> f64 {
        let span = total - self.from;
        let looped = self.looped && span > 0.05;
        if self.ramp.is_none() {
            let x = self.skip + x * self.speed;
            return if looped { self.from + x.rem_euclid(span) } else { (self.from + x).min(total) };
        }
        let c = self.pace().course();
        let (start, x) = (c.screen(self.from), self.skip / self.speed + x);
        if looped {
            c.file(start + x.rem_euclid(c.screen(total) - start)).within(self.from, total)
        } else {
            c.file(start + x).min(total)
        }
    }

    /// Image à montrer `x` secondes après le début du calque.
    pub fn shot(&self, x: f64, total: f64) -> Shot {
        let t = self.source(x, total);
        let speed = if self.ramp.is_none() { self.speed } else { self.pace().course().speed(t) };
        Shot { t, soft: (self.smooth && speed < 1.0).then_some(speed) }
    }

    /// Durée à l'écran entre deux instants du fichier.
    pub fn between(&self, a: f64, b: f64) -> f64 {
        if self.ramp.is_none() {
            return (b - a) / self.speed;
        }
        let c = self.pace().course();
        c.screen(b) - c.screen(a)
    }

    /// Durée à l'écran de ce qui reste à montrer, sans boucle ni image fixe.
    pub fn left(&self, total: f64) -> f64 {
        self.between(self.source(0.0, total), total).max(0.0)
    }

    /// Passage du fichier montré par un calque qui dure `len`.
    pub fn passage(&self, len: f64, total: f64) -> (f64, f64) {
        let end = if self.looped { total } else { self.source(len, total) };
        (if self.looped { self.from } else { self.source(0.0, total) }, end)
    }

    /// Montre un autre passage. Le mouvement le suit ; dans une boucle, qui va toujours jusqu'à la fin de la
    /// vidéo, il garde sa place relative.
    pub fn move_to(&mut self, from: f64, total: f64) {
        if let Some(r) = &mut self.ramp {
            let span = total - self.from;
            r.at = match self.looped && span > 0.05 {
                true => total - (total - r.at) * (total - from) / span,
                false => r.at + from - self.from,
            };
        }
        (self.from, self.skip) = (from, 0.0);
    }

    /// Temps écoulé depuis le début du calque quand l'instant `u` du fichier passe à l'écran.
    pub fn when(&self, u: f64, total: f64) -> f64 {
        let x = self.between(self.source(0.0, total), u);
        if self.looped && total - self.from > 0.05 { x.rem_euclid(self.between(self.from, total)) } else { x }
    }

    /// Vitesse moyenne sur toute la vidéo.
    pub fn mean(&self, total: f64) -> f64 {
        if self.ramp.is_none() || total <= 0.0 { self.speed } else { total / self.between(0.0, total) }
    }

    /// Change la fin de vidéo sans changer l'image du début.
    pub fn set_loop(&mut self, on: bool, total: f64) {
        self.from = self.source(0.0, total).within(0.0, total);
        (self.skip, self.looped) = (0.0, on);
    }

    /// Avance de `dt` secondes à l'écran.
    fn advance(&mut self, dt: f64) {
        if self.looped {
            self.skip += dt * self.speed;
        } else {
            (self.from, self.skip) = (self.source(dt, f64::MAX).max(0.0), 0.0);
        }
    }

    fn sanitize(&mut self) {
        let ok = |v: f64| if v.is_finite() { v.clamp(-36_000.0, 36_000.0) } else { 0.0 };
        (self.from, self.skip) = (ok(self.from).max(0.0), ok(self.skip));
        self.speed = if self.speed.is_nan() { 1.0 } else { self.speed.within(*SPEEDS.start(), *SPEEDS.end()) };
        self.ramp.iter_mut().for_each(Ramp::sanitize);
        self.volume.sane_level();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PhotoTone {
    #[default]
    Original,
    Mono,
    Duo,
}

/// Traitement d'image façon affiche imprimée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhotoLook {
    pub tone: PhotoTone,
    /// Couleur des ombres et des lumières (deux tons).
    pub dark: Color,
    pub light: Color,
    /// 0 = inchangé, 1 = très contrasté.
    pub contrast: f32,
    /// Force de la trame de points, 0..1.
    pub halftone: f32,
    /// Écart entre deux points de trame, en pixels.
    pub dot: f32,
    /// Agrandie en gardant des contours nets : force de cette netteté. 0 : agrandie simplement.
    #[serde(default, skip_serializing_if = "none")]
    pub fine: f32,
}

fn none(v: &f32) -> bool {
    *v == 0.0
}

impl Default for PhotoLook {
    fn default() -> Self {
        PhotoLook {
            tone: PhotoTone::Original,
            dark: Color::hex(0x141210),
            light: Color::hex(0xF3E6C8),
            contrast: 0.0,
            halftone: 0.0,
            dot: 7.0,
            fine: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlobeStyle {
    Dots,
    Solid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlobeProps {
    pub style: GlobeStyle,
    pub radius: f32,
    /// Degrés par seconde.
    pub speed: f32,
    /// Longitude face à nous au début.
    pub longitude: f32,
    /// Inclinaison vers nous, en degrés.
    pub latitude: f32,
    pub ocean: Color,
    pub grid: Color,
    /// Taille des points, 1 = normal.
    pub dot: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DecorStyle {
    Particles,
    Streaks,
    Stripes,
    Grid,
    Rays,
    Blobs,
    Confetti,
    Tiles,
    Hatch,
    Dots,
    Diamonds,
    Wall,
    Plaster,
    Campus,
    Classroom,
    Church,
    Village,
    Street,
}

impl DecorStyle {
    pub const ALL: [(DecorStyle, &'static str); 18] = [
        (DecorStyle::Blobs, "Dégradé vivant"),
        (DecorStyle::Particles, "Particules"),
        (DecorStyle::Confetti, "Confettis"),
        (DecorStyle::Streaks, "Faisceaux"),
        (DecorStyle::Stripes, "Bandes"),
        (DecorStyle::Grid, "Grille"),
        (DecorStyle::Rays, "Rayons"),
        (DecorStyle::Tiles, "Carreaux de lumière"),
        (DecorStyle::Hatch, "Hachures"),
        (DecorStyle::Dots, "Points"),
        (DecorStyle::Diamonds, "Losanges"),
        (DecorStyle::Wall, "Mur usé"),
        (DecorStyle::Plaster, "Plâtre"),
        (DecorStyle::Campus, "Campus"),
        (DecorStyle::Classroom, "Salle de classe"),
        (DecorStyle::Church, "Église"),
        (DecorStyle::Village, "Village"),
        (DecorStyle::Street, "Rue"),
    ];

    /// Une matière qui remplit son cadre, plutôt qu'un nombre d'éléments.
    /// Vrai pour un lieu dessiné, qui remplit l'image et n'a pas de réglage.
    pub fn is_place(self) -> bool {
        matches!(self, DecorStyle::Campus | DecorStyle::Classroom | DecorStyle::Church | DecorStyle::Village | DecorStyle::Street)
    }

    pub fn is_matter(self) -> bool {
        matches!(self, DecorStyle::Wall | DecorStyle::Plaster)
    }

    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(k, _)| *k == self).unwrap().1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecorProps {
    pub style: DecorStyle,
    pub size: Vec2,
    pub count: u32,
    /// Taille de chaque élément, 1 = normal.
    pub scale: f32,
    /// Vitesse, 1 = normal, 0 = immobile.
    pub speed: f32,
    /// Inclinaison en degrés.
    pub angle: f32,
    pub seed: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Text(TextProps),
    Shape(ShapeProps),
    Image(ImageProps),
    Globe(GlobeProps),
    Decor(DecorProps),
    Label(LabelProps),
    Banner(BannerProps),
    /// Personnage dessiné. Son `fill` est la couleur de son haut.
    Toon(Box<crate::toon::ToonProps>),
    /// Calque de transition : il mélange ce qu'il y a sous lui avant et après son milieu. Sa durée est celle du calque.
    Pass(Transition),
    /// Fond qui remplit toute l'image : son `fill`. Aucune caméra ne le fait bouger.
    Ground,
    /// Caméra : pendant qu'elle dure, elle filme tout ce qui est sous elle.
    Camera(Rig),
    /// Calque d'étalonnage : il change les couleurs de tout ce qui est sous lui.
    Adjust(Box<Grade>),
    /// Plusieurs calques fusionnés en un seul.
    Block(Block),
}

/// Ce que fait un calque de caméra. Ses temps se comptent depuis son début.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    /// Avancée lente sur toute sa durée : 0.05 = 5 % plus grand à la fin.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drift: f32,
    /// Chemin à travers les calques en profondeur, en distances de regard. 0 : elle ne le parcourt pas.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub travel: f32,
}

// ---------------------------------------------------------------- calque

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    pub start: f64,
    pub end: f64,
    /// Objet que suit le calque. `pos` est alors comptée depuis lui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<Follow>,
    /// Part du chemin de la caméra où elle atteint le calque, alors à sa vraie taille. Rien : il reste devant elle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f32>,
    /// Profondeur sous la caméra, en distances de regard : 0 sur l'image, plus loin au-delà, devant en dessous.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub away: f32,
    /// Collé à l'écran : la caméra ne le fait pas bouger.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
    /// Piste de la timeline où on l'a posé, depuis le bas. Rien : la plus basse où il y a de la place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<u8>,
    /// Pour un calque de tout le film : il passe sous ceux des scènes qui sont sur une piste plus haute.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub low: bool,
    /// Glissé dans l'image qui est dessous : une partie de celle-ci repasse devant lui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuck: Option<Tuck>,

    pub pos: Anim<Vec2>,
    /// 1 = 100 %.
    pub scale: Anim<Vec2>,
    pub rot: Anim<f32>,
    /// Inclinaison 3D autour de l'axe horizontal, en degrés.
    pub tilt_x: Anim<f32>,
    /// Inclinaison 3D autour de l'axe vertical, en degrés.
    pub tilt_y: Anim<f32>,
    pub opacity: Anim<f32>,
    pub blur: Anim<f32>,

    pub fill: Fill,
    #[serde(default)]
    pub stroke: Option<Stroke>,
    #[serde(default)]
    pub extrude: Option<Extrude>,
    /// Contour façon papier découpé, autour de la silhouette entière.
    #[serde(default)]
    pub cutout: Option<Stroke>,
    #[serde(default)]
    pub shadow: Option<Shadow>,
    #[serde(default)]
    pub glow: Option<Glow>,
    #[serde(default)]
    pub shine: Option<Shine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<Marker>,
    #[serde(default)]
    pub blend: Blend,

    #[serde(default)]
    pub enter: Option<Motion>,
    #[serde(default)]
    pub repeat: Option<LoopMotion>,
    #[serde(default)]
    pub exit: Option<Motion>,
    #[serde(default)]
    pub motion_blur: bool,
    /// Sa place dans les autres formats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forms: Option<Box<crate::forms::Forms>>,
    /// Pour un calque sorti d'un bloc le temps du dessin : ce qu'on en voit.
    #[serde(skip)]
    pub held: Option<Held>,
}

fn yes() -> bool {
    true
}

/// Les propriétés animables, pour les parcourir sans connaître leur type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    Pos,
    Scale,
    Rot,
    TiltX,
    TiltY,
    Opacity,
    Blur,
    Color1,
    Color2,
    Size,
    Sweep,
    Light,
    Volume,
}

impl Prop {
    pub const ALL: [Prop; 13] = [
        Prop::Pos,
        Prop::Size,
        Prop::Scale,
        Prop::Rot,
        Prop::TiltX,
        Prop::TiltY,
        Prop::Opacity,
        Prop::Blur,
        Prop::Color1,
        Prop::Color2,
        Prop::Sweep,
        Prop::Light,
        Prop::Volume,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Prop::Pos => "Position",
            Prop::Scale => "Échelle",
            Prop::Rot => "Rotation",
            Prop::TiltX => "Bascule avant",
            Prop::TiltY => "Bascule côté",
            Prop::Opacity => "Opacité",
            Prop::Blur => "Flou",
            Prop::Color1 => "Couleur",
            Prop::Color2 => "Couleur 2",
            Prop::Size => "Taille",
            Prop::Sweep => "Portion",
            Prop::Light => "Lumière",
            Prop::Volume => "Volume",
        }
    }
}

/// Applique la même opération à l'image clé d'une propriété, quel que soit son type.
macro_rules! with_prop {
    ($layer:expr, $prop:expr, $a:ident => $body:expr, $none:expr) => {
        match $prop {
            Prop::Pos => { let $a = $layer.pos; $body }
            Prop::Scale => { let $a = $layer.scale; $body }
            Prop::Rot => { let $a = $layer.rot; $body }
            Prop::TiltX => { let $a = $layer.tilt_x; $body }
            Prop::TiltY => { let $a = $layer.tilt_y; $body }
            Prop::Opacity => { let $a = $layer.opacity; $body }
            Prop::Blur => { let $a = $layer.blur; $body }
            Prop::Color1 => { let $a = $layer.c1; $body }
            Prop::Color2 => { let $a = $layer.c2; $body }
            Prop::Size => match $layer.size { Some($a) => $body, None => $none },
            Prop::Sweep => match $layer.sweep { Some($a) => $body, None => $none },
            Prop::Light => match $layer.light { Some($a) => $body, None => $none },
            Prop::Volume => match $layer.volume { Some($a) => $body, None => $none },
        }
    };
}

struct PropsRef<'a> {
    pos: &'a Anim<Vec2>,
    scale: &'a Anim<Vec2>,
    rot: &'a Anim<f32>,
    tilt_x: &'a Anim<f32>,
    tilt_y: &'a Anim<f32>,
    opacity: &'a Anim<f32>,
    blur: &'a Anim<f32>,
    c1: &'a Anim<Color>,
    c2: &'a Anim<Color>,
    size: Option<&'a Anim<Vec2>>,
    sweep: Option<&'a Anim<f32>>,
    light: Option<&'a Anim<f32>>,
    volume: Option<&'a Anim<f32>>,
}

struct PropsMut<'a> {
    pos: &'a mut Anim<Vec2>,
    scale: &'a mut Anim<Vec2>,
    rot: &'a mut Anim<f32>,
    tilt_x: &'a mut Anim<f32>,
    tilt_y: &'a mut Anim<f32>,
    opacity: &'a mut Anim<f32>,
    blur: &'a mut Anim<f32>,
    c1: &'a mut Anim<Color>,
    c2: &'a mut Anim<Color>,
    size: Option<&'a mut Anim<Vec2>>,
    sweep: Option<&'a mut Anim<f32>>,
    light: Option<&'a mut Anim<f32>>,
    volume: Option<&'a mut Anim<f32>>,
}

impl Layer {
    pub fn new(id: u64, name: &str, kind: Kind, start: f64, end: f64) -> Layer {
        Layer {
            id,
            name: name.into(),
            kind,
            visible: true,
            locked: false,
            start,
            end,
            follow: None,
            depth: None,
            away: 0.0,
            still: false,
            track: None,
            low: false, tuck: None,
            pos: vec2(0.0, 0.0).into(),
            scale: vec2(1.0, 1.0).into(),
            rot: 0.0.into(),
            tilt_x: 0.0.into(),
            tilt_y: 0.0.into(),
            opacity: 1.0.into(),
            blur: 0.0.into(),
            fill: Fill::solid(Color::WHITE),
            stroke: None,
            extrude: None,
            cutout: None,
            shadow: None,
            glow: None,
            shine: None,
            marker: None,
            blend: Blend::Normal,
            enter: None,
            repeat: None,
            exit: None,
            motion_blur: false,
            forms: None,
            held: None,
        }
    }

    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    /// Vrai pour ce qui agit sur ce qu'il y a dessous, sans rien montrer à lui.
    pub fn is_tool(&self) -> bool {
        matches!(self.kind, Kind::Pass(_) | Kind::Camera(_) | Kind::Adjust(_))
    }

    /// Son étalonnage, s'il en a un.
    pub fn grade(&self) -> Option<&Grade> {
        match &self.kind {
            Kind::Image(i) => i.grade.as_deref(),
            Kind::Adjust(g) => Some(g),
            _ => None,
        }
    }

    /// Son étalonnage, et ceux de ce qu'il contient.
    fn each_grade(&self, f: &mut dyn FnMut(&Grade)) {
        let mut all = Vec::new();
        self.deep(&mut all);
        all.into_iter().filter_map(Layer::grade).for_each(f);
    }

    /// De quoi le régler. Une photo ou une vidéo qui n'en a pas en reçoit un vide.
    pub fn grade_mut(&mut self) -> Option<&mut Grade> {
        match &mut self.kind {
            Kind::Image(i) => Some(i.grade.get_or_insert_default()),
            Kind::Adjust(g) => Some(g),
            _ => None,
        }
    }

    /// Vrai pour ce qui prend toute l'image, sans place à lui : une transition, une caméra, un fond.
    pub fn is_whole(&self) -> bool {
        self.is_tool() || matches!(self.kind, Kind::Ground)
    }

    /// Coupe qu'accompagne un calque de transition.
    pub fn seam(&self) -> f64 {
        match &self.kind {
            Kind::Pass(t) if t.late => self.end,
            _ => (self.start + self.end) / 2.0,
        }
    }

    pub fn active_at(&self, t: f64) -> bool {
        let inside = |a: f64, b: f64| t >= a - 1e-9 && t < b - 1e-9;
        self.visible && inside(self.start, self.end) && self.held.is_none_or(|h| inside(h.from, h.to))
    }

    /// Instant de la scène où l'entrée est finie : le calque y est au repos.
    pub fn rest_time(&self) -> f64 {
        let own = match &self.kind {
            Kind::Label(k) => k.draw_in as f64,
            Kind::Banner(b) => b.draw_in as f64,
            // Une transition se voit surtout un peu avant sa coupe.
            Kind::Pass(_) => return self.start + self.len() * 0.45,
            Kind::Block(b) => b.settled() as f64,
            _ => 0.0,
        };
        let e = self.entrance().map_or(own, |(_, b)| b as f64);
        // Une entrée très longue ne doit pas mener dans la sortie.
        let out = self.len() - self.exit.as_ref().map_or(0.0, |m| m.dur as f64) - 0.05;
        self.start + (e + 0.02).min(out.max(self.len() * 0.6))
    }

    /// Un texte dit par une voix, et la façon dont chacun de ses mots arrive.
    pub fn speech(&self) -> Option<(&TextProps, Motion)> {
        let t = self.text().filter(|t| !t.spoken.is_empty() && t.ticker == 0.0)?;
        Some((t, self.enter.unwrap_or(Motion::new(Preset::Fade, 0.05))))
    }

    /// Début et fin de l'entrée, en secondes après le début du calque.
    pub fn entrance(&self) -> Option<(f32, f32)> {
        if let Some((t, m)) = self.speech() {
            let last = crate::text::words(&t.text).len().max(1) - 1;
            let all = (0..=last).map(|i| t.said(i));
            let (a, b) = all.fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t)));
            let lands = m.lands(1);
            return Some(((a - lands).max(0.0), (b + m.dur - lands).max(0.0)));
        }
        self.enter.as_ref().map(|m| (m.delay, m.delay + m.dur))
    }

    pub fn text(&self) -> Option<&TextProps> {
        match &self.kind {
            Kind::Text(t) => Some(t),
            _ => None,
        }
    }

    fn props(&self) -> PropsRef<'_> {
        let volume = self.take().map(|t| &t.volume);
        let (size, sweep, light) = match &self.kind {
            Kind::Shape(s) => (Some(&s.size), Some(&s.sweep), None),
            Kind::Image(i) => (Some(&i.size), None, i.relief.as_ref().map(|r| &r.angle)),
            _ => (None, None, None),
        };
        PropsRef {
            pos: &self.pos,
            scale: &self.scale,
            rot: &self.rot,
            tilt_x: &self.tilt_x,
            tilt_y: &self.tilt_y,
            opacity: &self.opacity,
            blur: &self.blur,
            c1: &self.fill.c1,
            c2: &self.fill.c2,
            size,
            sweep,
            light,
            volume,
        }
    }

    fn props_mut(&mut self) -> PropsMut<'_> {
        let (size, sweep, light, volume) = match &mut self.kind {
            Kind::Shape(s) => (Some(&mut s.size), Some(&mut s.sweep), None, None),
            Kind::Image(i) => (Some(&mut i.size), None, i.relief.as_mut().map(|r| &mut r.angle), i.video.as_mut().map(|t| &mut t.volume)),
            _ => (None, None, None, None),
        };
        PropsMut {
            pos: &mut self.pos,
            scale: &mut self.scale,
            rot: &mut self.rot,
            tilt_x: &mut self.tilt_x,
            tilt_y: &mut self.tilt_y,
            opacity: &mut self.opacity,
            blur: &mut self.blur,
            c1: &mut self.fill.c1,
            c2: &mut self.fill.c2,
            size,
            sweep,
            light,
            volume,
        }
    }

    /// Instants (relatifs au calque) des images clés d'une propriété.
    pub fn key_times(&self, prop: Prop) -> Vec<f64> {
        let p = self.props();
        with_prop!(p, prop, a => a.keys.iter().map(|k| k.t).collect(), Vec::new())
    }

    pub fn animated_props(&self) -> Vec<Prop> {
        Prop::ALL.into_iter().filter(|p| !self.key_times(*p).is_empty()).collect()
    }

    /// Déplace les images clés choisies d'une même propriété, puis les remet en ordre.
    pub fn move_key(&mut self, prop: Prop, from: f64, to: f64) {
        let p = self.props_mut();
        with_prop!(p, prop, a => {
            if let Some(i) = a.key_index(from) {
                let mut k = a.keys.remove(i);
                if let Some(j) = a.key_index(to) {
                    a.keys.remove(j);
                }
                k.t = to;
                let j = a.keys.partition_point(|o| o.t < to);
                a.keys.insert(j, k);
            }
        }, ())
    }

    pub fn remove_key(&mut self, prop: Prop, t: f64) {
        let p = self.props_mut();
        with_prop!(p, prop, a => {
            if let Some(i) = a.key_index(t) {
                a.remove_key(i);
            }
        }, ())
    }

    pub fn key_ease(&self, prop: Prop, t: f64) -> Option<crate::Ease> {
        let p = self.props();
        with_prop!(p, prop, a => a.key_index(t).map(|i| a.keys[i].ease), None)
    }

    pub fn set_key_ease(&mut self, prop: Prop, t: f64, ease: crate::Ease) {
        let p = self.props_mut();
        with_prop!(p, prop, a => {
            if let Some(i) = a.key_index(t) {
                a.keys[i].ease = ease;
            }
        }, ())
    }

    pub fn shift_keys(&mut self, dt: f64) {
        self.time_keys(&|t| t + dt);
    }

    /// Change l'instant de toutes les images clés. `f` garde leur ordre.
    pub(crate) fn time_keys(&mut self, f: &dyn Fn(f64) -> f64) {
        self.forms.iter_mut().for_each(|m| m.time(f));
        for prop in Prop::ALL {
            let p = self.props_mut();
            with_prop!(p, prop, a => a.time_keys(f), ())
        }
        if let Kind::Text(t) = &mut self.kind {
            t.spoken.iter_mut().for_each(|t| *t = f(*t as f64) as f32);
        }
        if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut self.kind {
            c.path.time_keys(f);
            c.focus.iter_mut().for_each(|k| k.t = f(k.t));
        }
    }

    /// Le calque dure `by` secondes de plus : les images clés posées à sa fin y restent.
    pub(crate) fn late_keys(&mut self, old: f64, by: f64) {
        for prop in Prop::ALL {
            let p = self.props_mut();
            with_prop!(p, prop, a => a.keys.iter_mut().filter(|k| k.t > old - 0.06).for_each(|k| k.t += by), ())
        }
    }

    /// Passage de vidéo montré par ce calque.
    pub fn take(&self) -> Option<&Take> {
        match &self.kind {
            Kind::Image(i) => i.video.as_ref(),
            _ => None,
        }
    }

    pub fn take_mut(&mut self) -> Option<&mut Take> {
        match &mut self.kind {
            Kind::Image(i) => i.video.as_mut(),
            _ => None,
        }
    }

    /// Rogne le début en laissant les images clés, et la vidéo, à la même place dans la scène.
    /// On ne remonte pas avant le début du fichier vidéo.
    pub fn trim_start(&mut self, start: f64) {
        let first = self.take().filter(|t| !t.looped).map_or(0.0, |t| self.start - t.between(0.0, t.from));
        let start = start.max(first.min(self.start));
        let dt = self.start - start;
        if let Some(t) = self.take_mut() {
            t.advance(-dt);
        }
        if let Kind::Block(b) = &mut self.kind {
            b.from -= dt;
        }
        if let Kind::Toon(p) = &mut self.kind {
            p.skip -= dt as f32;
        }
        self.start = start;
        self.shift_keys(dt);
        self.fit_block();
    }

    /// Change sa fin. Le trajet d'une caméra qui allait jusqu'au bout y va toujours.
    pub fn stretch_to(&mut self, end: f64) {
        let old = self.len();
        self.end = end.max(self.start + 0.1);
        let new = self.len();
        if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut self.kind {
            c.stretch(old, new);
        }
    }

    /// Coupe le calque en deux à l'instant `t` de la vidéo ; renvoie la seconde moitié.
    pub fn split(&mut self, t: f64, new_id: u64) -> Option<Layer> {
        // Une transition reste entière : la coupe est toujours en son milieu.
        if matches!(self.kind, Kind::Pass(_)) || t <= self.start + 0.05 || t >= self.end - 0.05 {
            return None;
        }
        if let Kind::Camera(r) = &mut self.kind {
            // Une avancée ne se reprend pas en cours de route.
            if r.drift != 0.0 || r.travel > 0.0 {
                return None;
            }
            let (long, at) = (self.end - self.start, t - self.start);
            let mut b = self.clone();
            (b.id, b.start, b.enter) = (new_id, t, None);
            if let (Kind::Camera(Rig { camera: Some(c), .. }), Kind::Camera(Rig { camera: Some(d), .. })) = (&mut self.kind, &mut b.kind) {
                c.free(long);
                (*c, *d) = (crate::over::part(c, 0.0, at, long), crate::over::part(c, at, long, long));
            }
            self.end = t;
            return Some(b);
        }
        let mut b = self.clone();
        b.id = new_id;
        b.trim_start(t);
        b.enter = None;
        self.end = t;
        self.exit = None;
        // La première moitié d'une liste reste entière jusqu'à la coupe.
        if let Some(b) = self.block_mut()
            && let Some(l) = &mut b.list
        {
            l.out = 0.0;
            b.layers.iter_mut().for_each(|l| l.exit = None);
        }
        // Une étiquette coupée ne se redessine pas au milieu.
        if let (Kind::Label(first), Kind::Label(second)) = (&mut self.kind, &mut b.kind) {
            (first.draw_out, second.draw_in) = (0.0, 0.0);
        }
        if let (Kind::Banner(first), Kind::Banner(second)) = (&mut self.kind, &mut b.kind) {
            (first.draw_out, second.draw_in) = (0.0, 0.0);
        }
        Some(b)
    }

    /// Visite toutes les couleurs visibles du calque.
    pub fn for_each_color(&mut self, f: &mut dyn FnMut(&mut Color)) {
        let has_fill = !matches!(self.kind, Kind::Image(_) | Kind::Pass(_) | Kind::Block(_)) && self.fill.mode != FillMode::None;
        if has_fill {
            self.fill.c1.map(&mut *f);
            if matches!(self.fill.mode, FillMode::Linear | FillMode::Radial) {
                self.fill.c2.map(&mut *f);
            }
        }
        if let Some(s) = &mut self.stroke {
            f(&mut s.color);
        }
        if let Some(e) = &mut self.extrude {
            f(&mut e.color);
        }
        if let Some(c) = &mut self.cutout {
            f(&mut c.color);
        }
        if let Some(g) = &mut self.glow {
            f(&mut g.color);
        }
        if let Some(m) = &mut self.marker {
            f(&mut m.color);
        }
        match &mut self.kind {
            Kind::Label(p) => {
                f(&mut p.ink);
                f(&mut p.line);
            }
            Kind::Banner(b) => {
                f(&mut b.paper);
                f(&mut b.ink);
            }
            Kind::Pass(t) => t.color.iter_mut().for_each(f),
            Kind::Block(b) => {
                if let Some(l) = &mut b.list {
                    f(&mut l.ink);
                    f(&mut l.accent);
                }
                b.layers.iter_mut().for_each(|l| l.for_each_color(f));
            }
            Kind::Globe(g) => {
                f(&mut g.ocean);
                f(&mut g.grid);
            }
            Kind::Image(i) => {
                if i.look.tone == PhotoTone::Duo {
                    f(&mut i.look.dark);
                    f(&mut i.look.light);
                }
                if let Some(r) = &mut i.relief {
                    f(&mut r.light);
                }
                if let Some(m) = i.mount.as_mut().filter(|m| !matches!(m.style, MountStyle::Full | MountStyle::Brush)) {
                    f(&mut m.color);
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- images importées

/// Une image importée, gardée telle quelle dans le projet pour qu'il reste déplaçable.
#[derive(Debug)]
pub struct Asset {
    pub name: String,
    pub bytes: Vec<u8>,
    pub image: tiny_skia::Pixmap,
    /// Versions réduites de moitié en moitié, pour rester net une fois rétréci.
    mips: OnceLock<Vec<tiny_skia::Pixmap>>,
    /// Sujet reconnu, ou pourquoi il ne l'a pas été.
    mask: OnceLock<Result<Mask, String>>,
    seeking: AtomicBool,
    /// Dernières versions nettoyées, par coups de pinceau, ou pourquoi il n'y en a pas.
    wiped: Mutex<Vec<Cleaned>>,
    /// Dernières découpes, par réglage et largeur.
    cuts: Mutex<Vec<(Cut, u32, Arc<Asset>)>>,
    outline: OnceLock<Outline>,
    shape: OnceLock<Option<tiny_skia::Path>>,
    /// Pentes de l'image, par largeur : une par taille affichée.
    slopes: Mutex<BTreeMap<u32, Arc<Slopes>>>,
    bright: OnceLock<Option<Arc<Asset>>>,
}

/// Coups de pinceau, et la photo sans ce qu'ils couvrent, ou pourquoi il n'y en a pas. Rien : c'est en route.
type Cleaned = (Vec<Touch>, Option<Result<Arc<Asset>, String>>);

/// Une découpe de photo occupe plus d'un gigaoctet pendant son calcul : jamais deux à la fois.
static CUTTING: Mutex<()> = Mutex::new(());
/// Découpes gardées par photo.
const CUTS: usize = 3;

const MAX_IMAGE: u32 = 4400;

impl Asset {
    pub fn decode(name: &str, bytes: Vec<u8>) -> Result<Asset, String> {
        let fail = |e: image::ImageError| {
            let why = match e {
                image::ImageError::Unsupported(_) => "ce format n'est pas pris en charge",
                image::ImageError::Limits(_) => "elle est trop grande",
                _ => "le fichier est abîmé",
            };
            format!("Image illisible ({name}) : {why}")
        };
        let mut dec = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| format!("Image illisible ({name}) : {e}"))?
            .into_decoder()
            .map_err(fail)?;
        // Les téléphones enregistrent souvent la photo couchée, avec une consigne de rotation.
        let turn = image::ImageDecoder::orientation(&mut dec)
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut img = image::DynamicImage::from_decoder(dec).map_err(fail)?;
        img.apply_orientation(turn);
        // Au-delà de la 4K, le détail ne se verrait pas et la mémoire en souffrirait.
        if img.width().max(img.height()) > MAX_IMAGE {
            img = img.resize(MAX_IMAGE, MAX_IMAGE, image::imageops::FilterType::Triangle);
        }
        let img = img.into_rgba8();
        let (w, h) = img.dimensions();
        let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("Image vide")?;
        for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(4)) {
            let a = s[3] as u16;
            for c in 0..3 {
                d[c] = ((s[c] as u16 * a + 127) / 255) as u8;
            }
            d[3] = s[3];
        }
        Ok(Asset { name: name.into(), bytes, ..Asset::plain(pm) })
    }

    /// La même photo, réduite à `most` pixels de côté : vingt photos de téléphone pèseraient trop lourd.
    /// Une image à trous garde son fichier.
    pub fn lighter(self, most: u32) -> Asset {
        let (w, h) = (self.image.width(), self.image.height());
        if w.max(h) <= most || self.image.pixels().iter().any(|p| p.alpha() < 255) {
            return self;
        }
        let rgb: Vec<u8> = self.image.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue()]).collect();
        let Some(img) = image::RgbImage::from_raw(w, h, rgb) else { return self };
        let small = image::DynamicImage::from(img).resize(most, most, image::imageops::FilterType::Triangle);
        let mut bytes = Vec::new();
        let jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92);
        match small.write_with_encoder(jpeg).ok().and_then(|_| Asset::decode(&self.name, bytes).ok()) {
            Some(a) => a,
            None => self,
        }
    }

    /// La même image sans son fond clair et uni, ou `None` si elle n'en a pas.
    pub fn freed(&self) -> Option<Asset> {
        /// Un logo n'a pas besoin de plus : il est enregistré avec le projet.
        const MOST: u32 = 2048;
        let (w, h) = (self.image.width(), self.image.height());
        let small = (w.max(h) > MOST).then(|| {
            let k = MOST as f32 / w.max(h) as f32;
            let img = image::RgbaImage::from_raw(w, h, self.image.data().to_vec())?;
            let (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            let img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
            tiny_skia::Pixmap::from_vec(img.into_raw(), tiny_skia::IntSize::from_wh(w, h)?)
        });
        let p = crate::cut::free(small.flatten().as_ref().unwrap_or(&self.image))?;
        let rgba: Vec<u8> = p.pixels().iter().map(|c| c.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect();
        let mut bytes = Vec::new();
        let png = image::codecs::png::PngEncoder::new(&mut bytes);
        image::ImageEncoder::write_image(png, &rgba, p.width(), p.height(), image::ExtendedColorType::Rgba8).ok()?;
        Asset::decode(&self.name, bytes).ok()
    }

    /// Le décor de cette photo, rebouché là où était son sujet. Prend plusieurs secondes.
    pub fn backdrop(&self) -> Result<Asset, String> {
        const LOST: &str = "Je ne trouve pas de sujet qui se détache dans cette photo";
        let m = self.find_mask().ok_or_else(|| self.mask_error().unwrap_or(LOST).to_string())?;
        let part = |least: u8| m.data.iter().filter(|v| **v >= least).count() as f32 / m.data.len().max(1) as f32;
        // Un vrai sujet a un bord net : presque tout ce qui est vu l'est franchement.
        let (sure, maybe) = (part(200), part(40));
        if sure < 0.004 || sure < maybe * 0.5 {
            return Err(LOST.into());
        }
        const FULL: &str = "Le sujet remplit toute la photo : il ne reste pas assez de décor autour";
        let img = crate::cut::behind(&self.image, m).filter(|_| maybe < 0.88).ok_or(FULL)?;
        let rgb: Vec<u8> = img.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue()]).collect();
        let mut bytes = Vec::new();
        let jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92);
        image::ImageEncoder::write_image(jpeg, &rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
        Asset::decode(&format!("Fond de {}", self.name), bytes)
    }

    /// Image calculée, sans fichier derrière elle.
    pub fn plain(image: tiny_skia::Pixmap) -> Asset {
        Asset {
            name: String::new(),
            bytes: Vec::new(),
            image,
            mips: OnceLock::new(),
            mask: OnceLock::new(),
            seeking: AtomicBool::new(false),
            wiped: Mutex::default(),
            cuts: Mutex::default(),
            outline: OnceLock::new(),
            shape: OnceLock::new(),
            slopes: Mutex::default(),
            bright: OnceLock::new(),
        }
    }

    /// Sa silhouette, dans le carré de (0, 0) à (1, 1).
    pub fn silhouette(&self) -> Option<&tiny_skia::Path> {
        let small = || self.level(outline::scale(self.image.width(), self.image.height()));
        self.shape.get_or_init(|| outline::silhouette(small())).as_ref()
    }

    /// Version claire d'un logo détouré, cherchée une seule fois. `None` s'il n'en a pas besoin, ou si c'est une photo.
    pub fn bright(&self) -> Option<&Arc<Asset>> {
        let logo = || self.has_holes() && crate::cut::graphic(&self.image);
        let make = || logo().then(|| crate::cut::bright(&self.image)).flatten().map(|p| Arc::new(Asset::plain(p)));
        self.bright.get_or_init(make).as_ref()
    }

    /// Pentes de `level`, une de ses tailles.
    pub fn slopes(&self, level: &tiny_skia::Pixmap) -> Arc<Slopes> {
        let mut all = self.slopes.lock().unwrap_or_else(|e| e.into_inner());
        all.entry(level.width()).or_insert_with(|| Arc::new(Slopes::of(level))).clone()
    }

    /// Ses traits, pour la dessiner. Cherchés une seule fois.
    pub fn outline(&self) -> &Outline {
        let small = || self.level(outline::scale(self.image.width(), self.image.height()));
        self.outline.get_or_init(|| Outline::of(small()))
    }

    /// Sujet de la photo, s'il est déjà reconnu.
    pub fn mask_ready(&self) -> Option<&Mask> {
        self.mask.get()?.as_ref().ok()
    }

    /// Ce que l'image montre vraiment, de (0, 0) à (1, 1) : gauche, haut, droite, bas. Le contour de son sujet s'il
    /// est reconnu et que `cut` le demande, sinon celui de ses points visibles.
    pub fn bounds(&self, cut: bool) -> Option<[f32; 4]> {
        let find = |w: usize, h: usize, seen: &dyn Fn(usize) -> bool| {
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for i in (0..w * h).filter(|i| seen(*i)) {
                let (x, y) = (i % w, i / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
            (x1 > x0).then(|| [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32])
        };
        if cut {
            let m = self.mask_ready()?;
            return find(m.w, m.h, &|i| m.data[i] > 127);
        }
        let small = self.level(400.0 / self.image.width().max(self.image.height()) as f32);
        find(small.width() as usize, small.height() as usize, &|i| small.pixels()[i].alpha() > 127)
    }

    /// Vrai si l'image a des parties vides : son sujet est déjà détouré.
    pub fn has_holes(&self) -> bool {
        let small = self.level(200.0 / self.image.width().max(self.image.height()) as f32);
        let empty = small.pixels().iter().filter(|p| p.alpha() < 40).count();
        empty * 50 > small.pixels().len()
    }

    /// Reprend le sujet reconnu sur la même image, à une autre taille.
    pub(crate) fn know_mask(&self, o: &Asset) {
        if let Some(m) = o.mask_ready() {
            _ = self.mask.set(Ok(m.clone()));
        }
    }

    #[cfg(test)]
    pub(crate) fn set_mask(&self, m: Mask) -> bool {
        self.mask.set(Ok(m)).is_ok()
    }

    /// Vrai s'il n'y a plus rien à attendre.
    pub fn mask_done(&self) -> bool {
        self.mask.get().is_some()
    }

    /// Pourquoi le sujet n'a pas pu être reconnu.
    pub fn mask_error(&self) -> Option<&str> {
        self.mask.get()?.as_ref().err().map(String::as_str)
    }

    /// Cherche le sujet maintenant s'il ne l'est pas encore : cela prend plusieurs secondes.
    pub fn find_mask(&self) -> Option<&Mask> {
        let seek = || {
            let _one = CUTTING.lock().unwrap_or_else(|e| e.into_inner());
            // Le réseau ne regarde que mille points de côté : une photo déjà réduite va plus vite.
            let small = self.level(1200.0 / self.image.width().min(self.image.height()) as f32);
            let work = || Brain::load(Net::Photo)?.mask(small, None);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err("Le détourage a échoué".into()))
        };
        self.mask.get_or_init(seek).as_ref().ok()
    }

    /// Cherche le sujet en tâche de fond, une seule fois.
    pub fn seek_mask(self: &Arc<Self>) {
        if !self.mask_done() && !self.seeking.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.find_mask());
        }
    }

    /// Photo telle qu'elle se montre. Tant que son sujet n'est pas reconnu, elle reste entière ; tant que ce qu'on en
    /// efface n'est pas prêt, il se voit.
    pub fn shown(self: &Arc<Self>, cut: &Cut, wipe: Option<&Wipe>, scale: f32) -> Arc<Asset> {
        let bare = wipe.filter(|w| !w.is_idle()).map(|w| (w, self.wiped(w)));
        let bare = match bare {
            Some((_, Some(a))) => a,
            Some((w, None)) => {
                if !self.wipe_done(w) {
                    wish(Want::Clean(self.clone(), Box::new(w.clone())));
                }
                self.clone()
            }
            None => self.clone(),
        };
        if cut.is_none() {
            return bare;
        }
        // Le sujet se reconnaît sur la photo d'origine.
        if cut.mode == CutMode::Auto && self.mask_ready().is_none() {
            if !self.mask_done() {
                wish(Want::Mask(self.clone()));
            }
            return bare;
        }
        bare.cut_by(self.mask_ready(), cut, scale)
    }

    fn wipes(&self) -> MutexGuard<'_, Vec<Cleaned>> {
        self.wiped.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// La photo sans ce que `wipe` en efface, si elle est prête.
    pub fn wiped(&self, wipe: &Wipe) -> Option<Arc<Asset>> {
        self.wipes().iter().find(|w| w.0 == wipe.touches)?.1.as_ref()?.as_ref().ok().cloned()
    }

    /// Vrai s'il n'y a plus rien à attendre.
    pub fn wipe_done(&self, wipe: &Wipe) -> bool {
        wipe.is_idle() || self.wipes().iter().any(|w| w.0 == wipe.touches && w.1.is_some())
    }

    /// Pourquoi rien n'a pu être effacé.
    pub fn wipe_error(&self, wipe: &Wipe) -> Option<String> {
        self.wipes().iter().find(|w| w.0 == wipe.touches)?.1.as_ref()?.as_ref().err().cloned()
    }

    /// Nettoie la photo en tâche de fond, une seule fois par réglage.
    pub fn seek_wipe(self: &Arc<Self>, wipe: &Wipe) {
        let mut all = self.wipes();
        if wipe.is_idle() || all.iter().any(|w| w.0 == wipe.touches) {
            return;
        }
        // Une photo nettoyée pèse autant que l'original : on n'en garde que quelques-unes.
        if all.len() >= CUTS
            && let Some(i) = all.iter().position(|w| w.1.is_some())
        {
            all.remove(i);
        }
        all.push((wipe.touches.clone(), None));
        let (me, touches) = (self.clone(), wipe.touches.clone());
        std::thread::spawn(move || {
            let _one = CUTTING.lock().unwrap_or_else(|e| e.into_inner());
            let work = || crate::wipe::clean(&me.image, &touches).map(|p| Arc::new(Asset::plain(p)));
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok().flatten();
            let made = made.ok_or_else(|| "Impossible d'effacer : il ne reste pas assez d'image autour".to_string());
            me.wipes().iter_mut().filter(|w| w.0 == touches).for_each(|w| w.1 = Some(made.clone()));
        });
    }

    /// Photo découpée, à la taille où elle s'affiche. `None` tant que le sujet n'est pas reconnu.
    pub fn cut(&self, cut: &Cut, scale: f32) -> Option<Arc<Asset>> {
        let mask = match cut.mode {
            CutMode::Auto => Some(self.mask_ready()?),
            _ => None,
        };
        Some(self.cut_by(mask, cut, scale))
    }

    fn cut_by(&self, mask: Option<&Mask>, cut: &Cut, scale: f32) -> Arc<Asset> {
        let mask = mask.filter(|_| cut.mode == CutMode::Auto);
        let img = self.level(scale);
        let cuts = || self.cuts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cuts().iter().find(|c| c.1 == img.width() && c.0 == *cut) {
            return c.2.clone();
        }
        let out = Arc::new(Asset::plain(crate::cut::apply(img, mask, cut)));
        let mut cuts = cuts();
        cuts.push((cut.clone(), img.width(), out.clone()));
        if cuts.len() > CUTS {
            cuts.remove(0);
        }
        out
    }

    /// Niveau le plus réduit qui garde au moins un pixel source par pixel affiché.
    /// `scale` : pixels affichés par pixel d'image.
    pub fn level(&self, scale: f32) -> &tiny_skia::Pixmap {
        let n = (1.0 / scale.max(1e-4)).log2().floor() as i32;
        if n <= 0 {
            return &self.image;
        }
        let mips = self.mips.get_or_init(|| {
            let mut out: Vec<tiny_skia::Pixmap> = Vec::new();
            while let Some(m) = halve(out.last().unwrap_or(&self.image)) {
                out.push(m);
            }
            out
        });
        mips.get(n as usize - 1).or(mips.last()).unwrap_or(&self.image)
    }
}

fn halve(p: &tiny_skia::Pixmap) -> Option<tiny_skia::Pixmap> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (nw, nh) = (w / 2, h / 2);
    if nw < 8 || nh < 8 {
        return None;
    }
    let mut out = tiny_skia::Pixmap::new(nw as u32, nh as u32)?;
    let src = p.data();
    for (y, row) in out.data_mut().chunks_exact_mut(nw * 4).enumerate() {
        for x in 0..nw {
            for c in 0..4 {
                let i = (y * 2 * w + x * 2) * 4 + c;
                let s = src[i] as u16 + src[i + 4] as u16;
                let s = s + src[i + w * 4] as u16 + src[i + w * 4 + 4] as u16;
                row[x * 4 + c] = ((s + 2) / 4) as u8;
            }
        }
    }
    Some(out)
}

#[derive(Serialize, Deserialize)]
struct AssetFile {
    name: String,
    data: String,
    /// Sujet déjà reconnu, en PNG gris.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mask: Option<String>,
}

impl AssetFile {
    fn new(name: &str, bytes: &[u8]) -> AssetFile {
        AssetFile { name: name.into(), data: BASE64.encode(bytes), mask: None }
    }
}

fn mask_to_text(m: &Mask) -> Option<String> {
    let mut b = Vec::new();
    let png = image::codecs::png::PngEncoder::new(&mut b);
    let (w, h) = (m.w as u32, m.h as u32);
    image::ImageEncoder::write_image(png, &m.data, w, h, image::ExtendedColorType::L8).ok()?;
    Some(BASE64.encode(b))
}

fn mask_from_text(s: &str) -> Option<Mask> {
    let b = BASE64.decode(s).ok()?;
    let img = image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok()?.into_luma8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    (w > 1 && h > 1).then(|| Mask { w, h, data: img.into_raw() })
}

/// Décode tous les fichiers à la fois : plusieurs photos ou musiques s'ouvrent aussi vite qu'une.
fn load_files<'de, D: Deserializer<'de>, T: Send + Sync>(
    d: D,
    decode: impl Fn(&str, Vec<u8>, Option<String>) -> Result<T, String> + Sync,
) -> Result<BTreeMap<u64, Arc<T>>, D::Error> {
    use serde::de::Error;
    let raw = BTreeMap::<u64, AssetFile>::deserialize(d)?;
    let one = &|a: AssetFile| {
        let bytes = BASE64.decode(&a.data).map_err(|e| e.to_string())?;
        decode(&a.name, bytes, a.mask).map(Arc::new)
    };
    std::thread::scope(|sc| {
        let jobs: Vec<_> = raw.into_iter().map(|(id, a)| (id, sc.spawn(move || one(a)))).collect();
        jobs.into_iter()
            .map(|(id, j)| {
                let r = j.join().unwrap_or_else(|_| Err("fichier abîmé".into()));
                Ok((id, r.map_err(D::Error::custom)?))
            })
            .collect()
    })
}

/// Ce que le projet retient d'une vidéo.
#[derive(Serialize, Deserialize)]
struct VideoFile {
    path: String,
    width: u32,
    height: u32,
    duration: f64,
    /// Où elle commence dans le fichier, quand elle n'en est qu'une partie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<f64>,
}

fn save_videos<S: Serializer>(m: &BTreeMap<u64, Arc<Video>>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(m.iter().map(|(id, v)| {
        let path = v.path.to_string_lossy().into_owned();
        (id, VideoFile { path, width: v.width, height: v.height, duration: v.duration, from: v.from })
    }))
}

fn load_videos<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<u64, Arc<Video>>, D::Error> {
    let raw = BTreeMap::<u64, VideoFile>::deserialize(d)?;
    let one = |v: VideoFile| {
        let mut lost = Video::lost(v.path.into(), v.width, v.height, v.duration);
        lost.from = v.from.filter(|a| a.is_finite() && *a >= 0.0);
        Arc::new(lost)
    };
    Ok(raw.into_iter().map(|(id, v)| (id, one(v))).collect())
}

fn save_assets<S: Serializer>(m: &BTreeMap<u64, Arc<Asset>>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(m.iter().map(|(id, a)| {
        let mask = a.mask_ready().and_then(mask_to_text);
        (id, AssetFile { mask, ..AssetFile::new(&a.name, &a.bytes) })
    }))
}

fn load_assets<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<u64, Arc<Asset>>, D::Error> {
    load_files(d, |name, bytes, mask| {
        let a = Asset::decode(name, bytes)?;
        // Une découpe abîmée se recalcule.
        if let Some(m) = mask.as_deref().and_then(mask_from_text) {
            _ = a.mask.set(Ok(m));
        }
        Ok(a)
    })
}

fn save_audios<S: Serializer>(m: &BTreeMap<u64, Arc<Audio>>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(m.iter().map(|(id, a)| (id, AssetFile::new(&a.name, &a.bytes))))
}

fn load_audios<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<u64, Arc<Audio>>, D::Error> {
    load_files(d, |name, bytes, _| Audio::decode(name, bytes))
}

// ---------------------------------------------------------------- scènes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Dir {
    #[default]
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub const ALL: [(Dir, &'static str); 4] = [
        (Dir::Up, "Haut"),
        (Dir::Down, "Bas"),
        (Dir::Left, "Gauche"),
        (Dir::Right, "Droite"),
    ];
    /// Sens du mouvement, y vers le bas.
    pub fn vec(self) -> Vec2 {
        match self {
            Dir::Up => vec2(0.0, -1.0),
            Dir::Down => vec2(0.0, 1.0),
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Right => vec2(1.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TransitionKind {
    Cut,
    Fade,
    #[default]
    Whip,
    Panel,
    Zoom,
    Mosaic,
    Glide,
    Disc,
    Fire,
    Burn,
    Flash,
    Photo,
    Popup,
    Tear,
    Sheets,
    Unfold,
    Brush,
    Sketch,
    Spin,
    Rush,
    Roll,
    Shake,
    Glitch,
    Slices,
    Pinwheel,
    Bands,
}

impl TransitionKind {
    pub const ALL: [(TransitionKind, &'static str); 26] = [
        (TransitionKind::Whip, "Balayage"),
        (TransitionKind::Glide, "Glissé flou"),
        (TransitionKind::Panel, "Volet"),
        (TransitionKind::Zoom, "Zoom"),
        (TransitionKind::Disc, "Rond"),
        (TransitionKind::Mosaic, "Mosaïque"),
        (TransitionKind::Fade, "Fondu"),
        (TransitionKind::Cut, "Coupe"),
        (TransitionKind::Popup, "Pop-up"),
        (TransitionKind::Photo, "Arrêt photo"),
        (TransitionKind::Fire, "Feu"),
        (TransitionKind::Burn, "Pellicule"),
        (TransitionKind::Flash, "Flash"),
        (TransitionKind::Tear, "Déchirure"),
        (TransitionKind::Unfold, "Dépliage"),
        (TransitionKind::Sheets, "Collage"),
        (TransitionKind::Brush, "Pinceau"),
        (TransitionKind::Sketch, "Croquis"),
        (TransitionKind::Rush, "Zoom fluide"),
        (TransitionKind::Spin, "Rotation"),
        (TransitionKind::Roll, "Défilé"),
        (TransitionKind::Shake, "Secousse"),
        (TransitionKind::Glitch, "Glitch"),
        (TransitionKind::Slices, "Tranches"),
        (TransitionKind::Pinwheel, "Moulinet"),
        (TransitionKind::Bands, "Bandes"),
    ];

    /// Les familles, dans l'ordre où elles se montrent.
    pub const GROUPS: [(&'static str, &'static [TransitionKind]); 5] = [
        ("En vogue", &[TransitionKind::Popup, TransitionKind::Fire, TransitionKind::Photo, TransitionKind::Flash, TransitionKind::Burn]),
        ("Papier et dessin", &[TransitionKind::Tear, TransitionKind::Unfold, TransitionKind::Sheets, TransitionKind::Brush, TransitionKind::Sketch]),
        ("Vitesse", &[TransitionKind::Rush, TransitionKind::Spin, TransitionKind::Roll, TransitionKind::Shake, TransitionKind::Glitch]),
        ("Formes", &[TransitionKind::Slices, TransitionKind::Pinwheel, TransitionKind::Bands]),
        ("Simples", &[
            TransitionKind::Whip,
            TransitionKind::Glide,
            TransitionKind::Panel,
            TransitionKind::Zoom,
            TransitionKind::Disc,
            TransitionKind::Mosaic,
            TransitionKind::Fade,
        ]),
    ];

    pub fn label(self) -> &'static str {
        TransitionKind::ALL.iter().find(|k| k.0 == self).unwrap().1
    }

    /// Peut aussi se poser en calque, sur une coupe à l'intérieur d'une scène.
    pub fn is_pass(self) -> bool {
        use TransitionKind::*;
        !matches!(self, Cut | Fade | Whip | Panel | Zoom | Mosaic | Glide | Disc)
    }

    /// Le sens change ce qu'on voit.
    pub fn has_dir(self) -> bool {
        use TransitionKind::*;
        matches!(self, Whip | Glide | Panel | Mosaic | Burn | Tear | Spin | Rush | Roll | Slices | Pinwheel | Bands)
    }

    pub fn has_color(self) -> bool {
        use TransitionKind::*;
        matches!(self, Sheets | Brush | Pinwheel | Bands)
    }

    /// Où tombe son moment fort, entre son début et sa fin.
    pub fn strike(self) -> f64 {
        match self {
            TransitionKind::Popup => 0.13,
            TransitionKind::Photo => 0.03,
            TransitionKind::Tear => 0.3,
            _ => 0.5,
        }
    }

    /// Le bruitage qui l'accompagne.
    pub fn sound(self) -> Option<Sfx> {
        use TransitionKind::*;
        Some(match self {
            Cut | Fade => return None,
            Popup => Sfx::Pop,
            Photo => Sfx::Shutter,
            Fire => Sfx::Fire,
            Tear => Sfx::Tear,
            Unfold | Sheets => Sfx::Page,
            Flash | Shake => Sfx::Impact,
            Glitch => Sfx::Glitch,
            Whip | Roll | Slices => Sfx::Whip,
            Burn | Mosaic => Sfx::LongWhoosh,
            Glide | Panel | Zoom | Disc | Brush | Sketch | Rush | Spin | Pinwheel | Bands => Sfx::Whoosh,
        })
    }

    /// Durée qui lui va, en secondes.
    pub fn length(self) -> f32 {
        use TransitionKind::*;
        match self {
            Popup | Unfold | Brush => 1.0,
            Fire | Sketch => 1.3,
            Photo => 1.5,
            Burn | Tear | Bands => 0.9,
            Sheets => 1.1,
            Roll | Shake | Slices | Pinwheel => 0.7,
            Flash | Glitch | Spin | Rush => 0.6,
            _ => 0.35,
        }
    }
}

/// Passage à la scène suivante. Il occupe la fin de la scène, sans changer sa durée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    pub dir: Dir,
    pub dur: f32,
    /// Couleur de ses papiers ou de ses formes. Rien : la plus vive de l'image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Posée en calque, elle finit sur la coupe au lieu d'avoir la coupe en son milieu.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
}

/// Durées possibles d'une transition.
pub const PASSAGE: std::ops::RangeInclusive<f32> = 0.1..=3.0;

impl Default for Transition {
    fn default() -> Self {
        Transition { kind: TransitionKind::Whip, dir: Dir::Up, dur: 0.35, color: None, late: false }
    }
}

impl Transition {
    /// Une transition prête à l'emploi, avec le sens et la durée qui lui vont.
    pub fn of(kind: TransitionKind) -> Transition {
        let dir = match kind {
            TransitionKind::Tear => Dir::Down,
            TransitionKind::Burn | TransitionKind::Pinwheel | TransitionKind::Bands => Dir::Right,
            _ => Dir::Up,
        };
        Transition { kind, dir, dur: kind.length(), color: None, late: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: u64,
    pub name: String,
    pub duration: f64,
    pub background: Fill,
    /// Du plus lointain au plus proche. Les temps sont relatifs au début de la scène.
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub transition: Transition,
    /// Avancée lente de la caméra sur toute la scène : 0.05 = 5 % plus grand à la fin.
    #[serde(default)]
    pub drift: f32,
    /// Chemin de la caméra à travers les calques en profondeur, en distances de regard. 0 : elle ne bouge pas.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub travel: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
}

impl Scene {
    /// Vrai si le sujet de cette image passe devant un calque qui s'y est glissé, à cet instant ou un jour.
    pub fn fronts(&self, l: &Layer, at: Option<f64>) -> bool {
        let Some(i) = self.index_of(l.id) else { return false };
        let with = |o: &Layer| at.map_or(o.visible && o.start < l.end && o.end > l.start, |t| o.active_at(t));
        self.layers[i + 1..].iter().any(|o| o.tuck == Some(Tuck::Subject) && with(o))
    }

    pub fn new(id: u64, name: &str, duration: f64, background: Fill) -> Scene {
        Scene {
            id,
            name: name.into(),
            duration,
            background,
            layers: Vec::new(),
            transition: Transition::default(),
            drift: 0.0,
            travel: 0.0,
            camera: None,
        }
    }

    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn layer_mut(&mut self, id: u64) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    /// Change la durée ; les calques qui allaient jusqu'au bout suivent.
    pub fn set_duration(&mut self, d: f64) {
        let old = self.duration;
        self.duration = d.max(MIN_SCENE);
        for l in &mut self.layers {
            if (l.end - old).abs() < 1e-3 && !matches!(l.kind, Kind::Pass(_)) {
                l.stretch_to(self.duration);
            }
        }
        if let Some(c) = &mut self.camera {
            c.stretch(old, self.duration);
        }
    }

    /// Change la vitesse d'une vidéo longue de `total`.
    pub fn set_speed(&mut self, id: u64, speed: f64, total: f64) {
        self.retime(id, total, |t| t.speed = speed.within(*SPEEDS.start(), *SPEEDS.end()));
    }

    /// Fait varier la vitesse d'une vidéo longue de `total`, ou la rend constante.
    pub fn set_ramp(&mut self, id: u64, ramp: Option<Ramp>, total: f64) {
        self.retime(id, total, |t| t.ramp = ramp);
    }

    /// Change l'allure d'une vidéo. Le passage montré reste le même : le calque s'allonge ou se raccourcit,
    /// et les morceaux de la même vidéo collés derrière lui le restent.
    fn retime(&mut self, id: u64, total: f64, change: impl FnOnce(&mut Take)) {
        let after = self.pieces(id);
        let Some(l) = self.layer_mut(id) else { return };
        let (start, len, end) = (l.start, l.len(), l.end);
        let Some(t) = l.take_mut() else { return };
        let (from, to) = (t.source(0.0, total), t.source(len, total));
        let still = (len - t.left(total)).max(0.0);
        change(t);
        if t.looped {
            t.skip = t.between(t.from, from) * t.speed;
            return;
        }
        // Une barre plus courte ne se saisirait plus, et couper changerait le passage. Les vitesses d'un
        // mouvement sont plafonnées : il faut parfois s'y reprendre.
        let least = MIN_BAR.min(len) - still;
        for _ in 0..60 {
            let shown = t.between(from, to);
            if shown <= 0.0 || shown >= least - 1e-6 {
                break;
            }
            t.speed = (t.speed * shown / least).max(*SPEEDS.start());
        }
        l.end = start + l.take().unwrap().between(from, to) + still;
        let dt = l.end - end;
        for l in self.layers.iter_mut().filter(|l| after[1..].contains(&l.id)) {
            (l.start, l.end) = (l.start + dt, l.end + dt);
        }
    }

    /// Une vidéo et ses morceaux suivants, collés l'un derrière l'autre.
    fn pieces(&self, id: u64) -> Vec<u64> {
        let film = |l: &Layer| match &l.kind {
            Kind::Image(i) if i.video.is_some() => Some(i.asset),
            _ => None,
        };
        let mut ids = vec![id];
        let mut at = self.layers.iter().position(|l| l.id == id);
        while let Some(i) = at {
            let l = &self.layers[i];
            let next = |(_, n): &(usize, &Layer)| {
                film(n).is_some() && film(n) == film(l) && !n.locked && (n.start - l.end).abs() < 1e-3 && !ids.contains(&n.id)
            };
            // Couper range la suite juste à côté : elle passe avant une copie posée dessous.
            at = self.layers.iter().enumerate().filter(next).map(|(k, _)| k).min_by_key(|k| k.abs_diff(i));
            ids.extend(at.map(|k| self.layers[k].id));
        }
        ids
    }

    pub fn for_each_color(&mut self, f: &mut dyn FnMut(&mut Color)) {
        if self.background.mode != FillMode::None {
            self.background.c1.map(&mut *f);
            if self.background.mode != FillMode::Solid {
                self.background.c2.map(&mut *f);
            }
        }
        for l in &mut self.layers {
            l.for_each_color(f);
        }
        self.transition.color.iter_mut().for_each(f);
    }
}

pub const MIN_SCENE: f64 = 0.2;
/// Plus courte barre laissée par un changement de vitesse.
const MIN_BAR: f64 = 0.1;

// ---------------------------------------------------------------- projet

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub scenes: Vec<Scene>,
    /// Ce qui passe par-dessus toutes les scènes, compté depuis le début de la vidéo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<Box<Scene>>,
    /// Grain de papier sur toute l'image, 0..1.
    #[serde(default)]
    pub grain: f32,
    /// Styles de couleurs importés.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub luts: BTreeMap<u64, Arc<Cube>>,
    #[serde(default, serialize_with = "save_assets", deserialize_with = "load_assets")]
    pub assets: BTreeMap<u64, Arc<Asset>>,
    /// Sons posés sur toute la vidéo, indépendants des scènes.
    #[serde(default)]
    pub sounds: Vec<Sound>,
    #[serde(default, serialize_with = "save_audios", deserialize_with = "load_audios")]
    pub audios: BTreeMap<u64, Arc<Audio>>,
    /// Vidéos des calques. Le fichier projet n'en garde que l'emplacement.
    #[serde(default, serialize_with = "save_videos", deserialize_with = "load_videos")]
    pub videos: BTreeMap<u64, Arc<Video>>,
    /// Voix améliorées : le réglage de chaque fichier son ou vidéo. Il vaut pour tous ses morceaux.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub care: BTreeMap<u64, Care>,
    /// Ce qui est dit dans chaque fichier son ou vidéo déjà écouté, mot à mot.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scripts: BTreeMap<u64, Arc<crate::script::Script>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captions: Option<Track>,
    /// Couleur donnée au modèle entier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<crate::tint::Tint>,
    /// Clips liés : choisir ou déplacer l'un emporte les autres. Chacun est dans un seul groupe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Vec<u64>>,
    /// Suites d'écrans qui s'allongent toutes seules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<crate::series::Series>,
    /// Remarques d'avant publication qu'on a choisi d'ignorer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waived: Vec<String>,
    pub next_id: u64,
}

impl PartialEq for Project {
    fn eq(&self, o: &Project) -> bool {
        self.same_picture(o)
            && self.name == o.name
            && self.next_id == o.next_id
            && self.tint == o.tint
            && self.links == o.links
            && self.series == o.series
            && self.waived == o.waived
            && self.sounds == o.sounds
            && self.audios.keys().eq(o.audios.keys())
            && self.care == o.care
            && self.scripts == o.scripts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aspect {
    Wide,
    Tall,
    Square,
}

impl Aspect {
    pub const ALL: [(Aspect, &'static str); 3] = [
        (Aspect::Tall, "9:16  Reels, TikTok"),
        (Aspect::Wide, "16:9  YouTube, TV"),
        (Aspect::Square, "1:1  Carré"),
    ];
    pub fn size(self) -> (u32, u32) {
        match self {
            Aspect::Wide => (1920, 1080),
            Aspect::Tall => (1080, 1920),
            Aspect::Square => (1080, 1080),
        }
    }
}

fn sane(v: f32, r: std::ops::RangeInclusive<f32>) -> f32 {
    if v.is_finite() { v.within(*r.start(), *r.end()) } else { 0.0 }
}

/// Remet dans leurs bornes les réglages d'un calque venu d'un fichier.
fn heal(l: &mut Layer) {
    l.take_mut().into_iter().for_each(Take::sanitize);
    l.depth = l.depth.map(|d| sane(d, -1.0..=2.0));
    l.away = sane(l.away, crate::camera::AWAY);
    match &mut l.kind {
        Kind::Label(p) => p.sanitize(),
        Kind::Banner(p) => p.sanitize(),
        Kind::Toon(p) => p.sanitize(),
        Kind::Image(i) => {
            i.center.iter_mut().for_each(Center::sanitize);
            i.steady.iter_mut().for_each(Steady::sanitize);
            i.neat.iter_mut().for_each(Neat::sanitize);
            i.look.fine = sane(i.look.fine, 0.0..=1.0);
            i.wipe.iter_mut().for_each(Wipe::sanitize);
            i.grade.iter_mut().for_each(|g| g.sanitize());
        }
        // Il ne bouge ni avec la caméra, ni avec un objet suivi.
        Kind::Pass(t) => {
            (l.still, l.follow, l.depth) = (true, None, None);
            t.dur = sane(t.dur, PASSAGE);
        }
        Kind::Ground => (l.still, l.follow, l.depth) = (true, None, None),
        Kind::Adjust(g) => {
            (l.still, l.follow, l.depth) = (true, None, None);
            g.sanitize();
        }
        Kind::Camera(r) => {
            (l.still, l.follow, l.depth) = (true, None, None);
            r.camera.iter_mut().for_each(Camera::sanitize);
            (r.drift, r.travel) = (sane(r.drift, -0.9..=5.0), sane(r.travel, crate::cloud::TRAVELS));
        }
        Kind::Text(p) => {
            if let Some(n) = &mut p.next {
                (n.at, n.dur) = (sane(n.at, 0.0..=3600.0), sane(n.dur, 0.05..=60.0).max(0.05));
            }
            if let Some(n) = &mut p.tally {
                (n.at, n.dur) = (sane(n.at, 0.0..=3600.0), sane(n.dur, 0.05..=60.0).max(0.05));
            }
        }
        Kind::Block(b) => b.sanitize(),
        _ => {}
    }
}

/// Adapte un calque à un nouveau format : centré, et entièrement visible.
fn refit(l: &mut Layer, (ow, oh): (f32, f32), (nw, nh): (f32, f32)) {
    let k = (nw / ow).min(nh / oh);
    // Les éléments plein cadre continuent de couvrir tout le cadre.
    let covers = |z: Vec2| z.x >= ow * 0.98 && z.y >= oh * 0.98;
    let full = match &l.kind {
        Kind::Decor(d) => covers(d.size),
        Kind::Shape(s) => covers(s.size.v),
        Kind::Image(i) => covers(i.size.v),
        _ => false,
    };
    // Accroché, un calque est placé par rapport à son objet, qui se recentre avec son image.
    let hooked = l.follow.is_some();
    l.pos.map(|p| {
        *p = if hooked { vec2(p.x * k, p.y * k) } else { vec2((p.x - ow / 2.0) * k + nw / 2.0, (p.y - oh / 2.0) * k + nh / 2.0) }
    });
    if let Kind::Block(b) = &mut l.kind {
        // Chacun de ses calques s'adapte, et le bloc garde sa taille.
        b.layers.iter_mut().for_each(|l| refit(l, (ow, oh), (nw, nh)));
        b.pivot = vec2((b.pivot.x - ow / 2.0) * k + nw / 2.0, (b.pivot.y - oh / 2.0) * k + nh / 2.0);
        b.area = b.area.map(|v| v * k);
        b.list.iter_mut().for_each(|l| l.refit(k, vec2(ow / 2.0, oh / 2.0), vec2(nw / 2.0, nh / 2.0)));
        return;
    }
    if let Kind::Label(LabelProps { pin: Some(p), .. }) = &mut l.kind {
        *p = vec2((p.x - ow / 2.0) * k + nw / 2.0, (p.y - oh / 2.0) * k + nh / 2.0);
    }
    if full {
        let stretch = |z: Vec2| vec2(z.x * nw / ow, z.y * nh / oh);
        match &mut l.kind {
            Kind::Decor(d) => d.size = stretch(d.size),
            Kind::Shape(s) => s.size.map(|z| *z = stretch(*z)),
            Kind::Image(i) => {
                let cover = (nw / ow).max(nh / oh);
                i.size.map(|z| *z = vec2(z.x * cover, z.y * cover));
            }
            _ => {}
        }
    } else {
        l.scale.map(|s| *s = vec2(s.x * k, s.y * k));
    }
}

impl Project {
    /// Un projet vide, sans aucune scène.
    pub fn empty(name: &str, width: u32, height: u32) -> Project {
        Project {
            version: FORMAT_VERSION,
            name: name.into(),
            width,
            height,
            fps: 30,
            scenes: Vec::new(),
            whole: None,
            grain: 0.0,
            luts: BTreeMap::new(),
            assets: BTreeMap::new(),
            sounds: Vec::new(),
            audios: BTreeMap::new(),
            videos: BTreeMap::new(),
            care: BTreeMap::new(),
            scripts: BTreeMap::new(),
            captions: None,
            tint: None,
            links: Vec::new(),
            series: Vec::new(),
            waived: Vec::new(),
            next_id: 1,
        }
    }

    /// Améliorations demandées pour la voix de ce fichier son ou vidéo.
    pub fn care_of(&self, id: u64) -> Option<&Care> {
        self.care.get(&id).filter(|c| !c.is_idle())
    }

    /// Son d'origine de ce fichier son ou vidéo, s'il est lu.
    pub fn sound_of(&self, id: u64) -> Option<&Arc<Audio>> {
        self.audios.get(&id).or_else(|| self.videos.get(&id)?.sound_ready())
    }

    /// Une page blanche prête à l'emploi : une scène de cinq secondes.
    pub fn blank(aspect: Aspect) -> Project {
        let (w, h) = aspect.size();
        let mut p = Project::empty("Sans titre", w, h);
        let id = p.new_id();
        p.scenes.push(Scene::new(id, "Scène 1", 5.0, Fill::solid(Color::hex(0xF1E3C6))));
        p
    }

    /// Parties visibles à l'instant `t` de la scène `i`, chacune avec son propre instant.
    pub(crate) fn shown_at(&self, i: usize, t: f64) -> impl Iterator<Item = (&Scene, f64)> {
        let s = &self.scenes[i];
        // Pendant une transition posée en calque, on voit aussi ce qu'il y a de l'autre côté de sa coupe.
        let pass = s.layers.iter().find(|l| matches!(l.kind, Kind::Pass(_)) && l.active_at(t));
        let across = pass.map(|l| if t < l.seam() { l.seam() } else { (l.seam() - 0.5 / self.fps.max(1) as f64).max(0.0) });
        // Pendant la transition, on voit aussi la première image de la scène suivante.
        let next = self.scenes.get(i + 1).filter(|_| t >= s.duration - s.transition.dur as f64 - 1e-6);
        let over = self.whole.as_deref().map(|w| (w, self.scene_start(i) + t));
        [(s, t)].into_iter().chain(across.map(|t| (s, t))).chain(next.map(|s| (s, 0.0))).chain(over)
    }

    /// Passe en revue les vidéos visibles à ces instants : rang de l'instant, calque, vidéo, image montrée.
    pub fn each_shot<'a>(
        &'a self,
        times: impl Iterator<Item = f64>,
        mut f: impl FnMut(usize, &'a ImageProps, &'a Arc<Video>, Shot),
    ) {
        self.each_film(times, |i, _, _, _, p, v, shot| f(i, p, v, shot))
    }

    /// Comme `each_shot`, avec la scène, l'instant où elle en est, et le calque.
    pub(crate) fn each_film<'a>(
        &'a self,
        times: impl Iterator<Item = f64>,
        mut f: impl FnMut(usize, &'a Scene, f64, &'a Layer, &'a ImageProps, &'a Arc<Video>, Shot),
    ) {
        for (i, t) in times.enumerate() {
            let Some((k, lt)) = self.locate(t) else { return };
            for (s, lt) in self.shown_at(k, lt) {
                for l in s.layers.iter().filter(|l| l.active_at(lt)) {
                    if let Kind::Image(p) = &l.kind
                        && let (Some(take), Some(v)) = (&p.video, self.videos.get(&p.asset))
                    {
                        f(i, s, lt, l, p, v, take.shot(lt - l.start, v.duration));
                    }
                }
            }
        }
    }

    /// Images de chaque vidéo où il faut détourer des personnes pour montrer ces instants.
    pub fn people(&self, times: impl Iterator<Item = f64>) -> BTreeMap<u64, BTreeSet<u32>> {
        let mut out: BTreeMap<u64, BTreeSet<u32>> = self.videos.keys().map(|id| (*id, BTreeSet::new())).collect();
        let times: Vec<f64> = times.collect();
        self.each_film(times.iter().copied(), |_, s, lt, l, p, v, shot| {
            if p.seeks(lt - l.start) || s.fronts(l, Some(lt)) {
                out.entry(p.asset).or_default().extend(v.ranks(shot));
            }
        });
        for (id, ranks) in self.watched(times.iter().copied()) {
            out.entry(id).or_default().extend(ranks);
        }
        self.faces_sought(&times, &mut out);
        out
    }

    /// Passages de chaque vidéo où des coups de pinceau suivent ce qu'ils couvrent, pour montrer ces instants :
    /// de l'image peinte à celles où elle sert, en secondes dans le fichier.
    pub fn brushed(&self, times: impl Iterator<Item = f64>) -> BTreeMap<u64, Vec<(f64, f64)>> {
        let mut out: BTreeMap<u64, Vec<(f64, f64)>> = self.videos.keys().map(|id| (*id, Vec::new())).collect();
        // Chaque calque a ses traits : ce qu'il montre, du premier au dernier instant.
        let mut shown: BTreeMap<*const ImageProps, (f64, f64, &ImageProps)> = BTreeMap::new();
        self.each_shot(times, |_, p, v, shot| {
            if p.cuts().any(|c| c.mode != CutMode::Keep && !c.touches.is_empty()) {
                // Un ralenti peut aussi montrer l'image d'après.
                let end = shot.t + if shot.soft.is_some() { 1.1 / v.rate() } else { 0.0 };
                let s = shown.entry(p).or_insert((shot.t, end, p));
                (s.0, s.1) = (s.0.min(shot.t), s.1.max(end));
            }
        });
        for (from, to, p) in shown.into_values() {
            for w in p.cuts().filter(|c| c.mode != CutMode::Keep).flat_map(|c| &c.touches).filter_map(|t| t.when) {
                let (from, to) = (from.max(w.from.unwrap_or(from)), to.min(w.to.unwrap_or(to)));
                if from <= to {
                    out.entry(p.asset).or_default().push((from.min(w.at), to.max(w.at)));
                }
            }
        }
        out
    }

    /// Ce qu'il faut effacer de chaque vidéo pour montrer ces instants, et de quelle à quelle image.
    pub fn wiped(&self, times: impl Iterator<Item = f64>) -> BTreeMap<u64, Vec<(Wipe, (u32, u32))>> {
        let mut out: BTreeMap<u64, Vec<(Wipe, (u32, u32))>> = self.videos.keys().map(|id| (*id, Vec::new())).collect();
        self.each_shot(times, |_, p, v, shot| {
            let Some(w) = p.wipe.as_ref().filter(|w| !w.is_idle()) else { return };
            let list = out.entry(p.asset).or_default();
            for n in v.ranks(shot) {
                match list.iter_mut().find(|l| l.0 == *w) {
                    Some(l) => l.1 = (l.1.0.min(n), l.1.1.max(n)),
                    None => list.push((w.clone(), (n, n))),
                }
            }
        });
        out
    }

    /// Photos dont il faut effacer quelque chose.
    pub fn smudged(&self) -> Vec<(&Arc<Asset>, &Wipe)> {
        let mut out = Vec::new();
        for l in self.layers().filter(|l| l.visible) {
            if let Kind::Image(i) = &l.kind
                && let (None, Some(w), Some(a)) = (&i.video, i.wipe.as_ref().filter(|w| !w.is_idle()), self.assets.get(&i.asset))
            {
                out.push((a, w));
            }
        }
        out
    }

    /// Photos dont il faut reconnaître le sujet.
    pub fn subjects(&self) -> Vec<&Arc<Asset>> {
        let layers = self.parts().flat_map(|(_, s)| s.layers.iter().map(move |l| (s, l))).filter(|(_, l)| l.visible);
        let lit = |i: &ImageProps| i.cut.is_none() && i.flash.is_some_and(|f| f.on == FlashOn::Subject);
        let ids: BTreeSet<u64> = layers
            .filter_map(|(s, l)| match &l.kind {
                Kind::Image(i) if i.video.is_none() && (i.cuts().any(|c| c.mode == CutMode::Auto) || lit(i) || s.fronts(l, None) || i.center.as_ref().is_some_and(|c| c.marks.is_empty())) => Some(i.asset),
                _ => None,
            })
            .collect();
        ids.iter().filter_map(|id| self.assets.get(id)).collect()
    }

    /// Vrai si les deux projets donnent les mêmes images. Le volume d'un son n'y change rien.
    pub fn same_picture(&self, o: &Project) -> bool {
        (self.width, self.height, self.fps) == (o.width, o.height, o.fps)
            && self.grain == o.grain
            && self.scenes == o.scenes
            && self.whole == o.whole
            && self.assets.keys().eq(o.assets.keys())
            && self.videos == o.videos
            && self.captions == o.captions
            // Les sous-titres d'un enregistrement passent quand on l'entend.
            && (self.sounds == o.sounds || self.captions.is_none() || crate::captions::changes(self, o).is_empty())
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn duration(&self) -> f64 {
        self.scenes.iter().map(|s| s.duration).sum()
    }

    pub fn frame_count(&self, fps: u32) -> u32 {
        ((self.duration() * fps as f64).round() as u32).max(1)
    }

    pub fn scene_start(&self, i: usize) -> f64 {
        self.scenes.get(..i).map_or(0.0, |all| all.iter().map(|s| s.duration).sum())
    }

    /// Scène affichée à l'instant `t` de la vidéo, et temps écoulé dans cette scène.
    pub fn locate(&self, t: f64) -> Option<(usize, f64)> {
        let mut start = 0.0;
        for (i, s) in self.scenes.iter().enumerate() {
            if t < start + s.duration - 1e-9 || i + 1 == self.scenes.len() {
                return Some((i, (t - start).within(0.0, s.duration)));
            }
            start += s.duration;
        }
        None
    }

    /// Copie une scène avec de nouveaux identifiants, prête à être insérée.
    pub fn clone_scene(&mut self, i: usize) -> Scene {
        let mut s = self.scenes[i].clone();
        let old = s.id;
        s.id = self.new_id();
        let mut pairs = vec![(old, s.id)];
        for l in &mut s.layers {
            pairs.extend(l.renumber(&mut || self.new_id()));
        }
        follow::renumber(&mut s, &pairs);
        self.copy_cues(&pairs);
        s
    }

    /// Range une image dans le projet. La même n'y est qu'une fois.
    /// Garde un style de couleurs, et donne son numéro.
    pub fn keep_lut(&mut self, c: Cube) -> u64 {
        let id = c.id();
        self.luts.entry(id).or_insert_with(|| Arc::new(c));
        crate::grade::cube::meet(&self.luts);
        id
    }

    pub fn keep_asset(&mut self, a: Arc<Asset>) -> u64 {
        if let Some((id, _)) = self.assets.iter().find(|(_, x)| Arc::ptr_eq(x, &a)) {
            return *id;
        }
        let id = self.new_id();
        self.assets.insert(id, a);
        id
    }

    /// Range un son dans le projet. Le même n'y est qu'une fois.
    pub fn keep_audio(&mut self, a: Arc<Audio>) -> u64 {
        if let Some((id, _)) = self.audios.iter().find(|(_, x)| Arc::ptr_eq(x, &a)) {
            return *id;
        }
        let id = self.new_id();
        self.audios.insert(id, a);
        id
    }

    /// Range une vidéo dans le projet. Le même fichier n'y est qu'une fois.
    pub fn keep_video(&mut self, v: Arc<Video>) -> u64 {
        if let Some((id, _)) = self.videos.iter().find(|(_, x)| **x == v) {
            return *id;
        }
        let id = self.new_id();
        self.videos.insert(id, v);
        id
    }

    /// Couleurs du projet, sans doublon, de la plus utilisée à la moins utilisée.
    pub fn palette(&self) -> Vec<Color> {
        let mut seen: Vec<(Color, usize)> = Vec::new();
        for (_, s) in self.parts() {
            s.clone().for_each_color(&mut |c| match seen.iter_mut().find(|(o, _)| o == c) {
                Some(e) => e.1 += 1,
                None => seen.push((*c, 1)),
            });
        }
        seen.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        seen.into_iter().map(|(c, _)| c).collect()
    }

    /// Remplace une couleur partout où elle est utilisée. Ses versions translucides la suivent, aussi transparentes.
    pub fn replace_color(&mut self, from: Color, to: Color) {
        for s in self.parts_mut() {
            s.for_each_color(&mut |c| {
                if *c == from {
                    *c = to;
                } else if c.alpha(255) == from {
                    *c = to.alpha(c.a);
                }
            });
        }
    }

    /// Change le format en gardant le contenu centré et entièrement visible.
    pub fn set_size(&mut self, w: u32, h: u32) {
        let (ow, oh) = (self.width as f32, self.height as f32);
        let (nw, nh) = (w as f32, h as f32);
        if (ow, oh) == (nw, nh) {
            return;
        }
        self.parts_mut().flat_map(|s| &mut s.layers).for_each(|l| refit(l, (ow, oh), (nw, nh)));
        let k = (nw / ow).min(nh / oh);
        self.series.iter_mut().for_each(|s| s.refit(k, vec2(ow / 2.0, oh / 2.0), vec2(nw / 2.0, nh / 2.0)));
        let old = (self.width, self.height);
        (self.width, self.height) = (w, h);
        self.fit_captions(old);
    }

    /// Retire les images et les sons qui ne sont plus utilisés nulle part.
    pub fn drop_unused_assets(&mut self) {
        let used: Vec<u64> = self
            .every()
            .into_iter()
            .filter_map(|l| match &l.kind {
                Kind::Image(i) => Some(i.asset),
                Kind::Banner(b) => b.logo,
                _ => None,
            })
            .collect();
        self.assets.retain(|id, _| used.contains(id));
        self.videos.retain(|id, _| used.contains(id));
        let sounds = &self.sounds;
        self.audios.retain(|id, _| sounds.iter().any(|s| s.audio == *id));
        let mut styles = BTreeSet::new();
        self.layers().for_each(|l| l.each_grade(&mut |g| styles.extend(g.luts())));
        crate::grade::cube::meet(&self.luts);
        self.luts.retain(|id, _| styles.contains(id));
        for id in styles {
            if let Some(c) = crate::grade::cube::met(id) {
                self.luts.entry(id).or_insert(c);
            }
        }
        let known = |of: &Source| match of {
            Source::Video(id) => self.videos.contains_key(id),
            Source::Sound(id) => self.audios.contains_key(id),
        };
        if let Some(t) = &mut self.captions {
            t.items.retain(|c| c.of.as_ref().is_none_or(known));
        }
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| e.to_string())
    }

    /// Vidéos montrées quelque part dont le fichier est introuvable.
    pub fn lost_videos(&self) -> Vec<(u64, Arc<Video>)> {
        let all = self.every();
        let used = |id: u64| {
            all.iter().any(|l| l.visible && matches!(&l.kind, Kind::Image(i) if i.video.is_some() && i.asset == id))
        };
        self.videos.iter().filter(|(id, v)| v.is_lost() && used(**id)).map(|(id, v)| (*id, v.clone())).collect()
    }

    /// Cherche les vidéos introuvables là où elles étaient, puis à côté du projet, rangé dans `dir`.
    pub fn find_videos(&mut self, dir: Option<&Path>) {
        let list: Vec<&mut Arc<Video>> = self.videos.values_mut().filter(|v| v.is_lost()).collect();
        std::thread::scope(|sc| {
            for v in list {
                sc.spawn(move || {
                    if let Some(found) = v.find(dir) {
                        *v = Arc::new(found);
                    }
                });
            }
        });
    }

    pub fn from_json(s: &str) -> Result<Project, String> {
        let mut p = Project::parse(s)?;
        p.find_videos(None);
        Ok(p)
    }

    fn parse(s: &str) -> Result<Project, String> {
        #[derive(Deserialize)]
        struct Head {
            version: u32,
        }
        let bad = |e: serde_json::Error| format!("Fichier projet illisible : {e}");
        let version = serde_json::from_str::<Head>(s).map_err(bad)?.version;
        if version > FORMAT_VERSION {
            return Err("Ce projet vient d'une version plus récente du logiciel.".into());
        }
        let mut p: Project = serde_json::from_str(s).map_err(bad)?;
        p.sanitize();
        // Avant, un film était écrit scène par scène.
        if version < 23 {
            p.unroll();
        }
        Ok(p)
    }

    /// Un fichier modifié à la main ou abîmé ne doit jamais faire planter le rendu.
    fn sanitize(&mut self) {
        self.width = self.width.clamp(16, 7680) & !1;
        self.height = self.height.clamp(16, 7680) & !1;
        self.fps = self.fps.clamp(1, 120);
        if self.scenes.is_empty() {
            let id = self.new_id();
            self.scenes.push(Scene::new(id, "Scène 1", 5.0, Fill::solid(Color::WHITE)));
        }
        let size = (self.width as f32, self.height as f32);
        for s in self.parts_mut() {
            s.duration = if s.duration.is_finite() { s.duration.within(MIN_SCENE, 3600.0) } else { 5.0 };
            s.travel = sane(s.travel, crate::cloud::TRAVELS);
            s.camera.iter_mut().for_each(Camera::sanitize);
            s.layers.iter_mut().for_each(|l| l.each_deep(&mut heal));
            follow::sanitize(s, size);
        }
        self.care.retain(|id, _| self.audios.contains_key(id) || self.videos.contains_key(id));
        self.care.values_mut().for_each(Care::sanitize);
        self.scripts.retain(|id, _| self.audios.contains_key(id) || self.videos.contains_key(id));
        self.scripts.values_mut().for_each(|s| Arc::make_mut(s).sanitize());
        self.sounds.retain(|s| self.audios.contains_key(&s.audio));
        self.sounds.iter_mut().for_each(Sound::sanitize);
        self.captions.iter_mut().for_each(Track::sanitize);
        let ids = self.every().into_iter().map(|l| l.id).chain(self.parts().map(|(_, s)| s.id));
        let ids = ids.chain(self.captions.iter().flat_map(|t| t.items.iter().map(|c| c.id)));
        let ids = ids.chain(self.sounds.iter().map(|s| s.id)).chain(self.audios.keys().copied());
        let max = ids.chain(self.assets.keys().chain(self.videos.keys()).copied()).max();
        self.version = FORMAT_VERSION;
        self.next_id = self.next_id.max(max.unwrap_or(0) + 1);
        self.place_whole();
        self.place_cues();
        self.tidy_links();
        self.fit_blocks();
    }

    /// Écrit d'abord à côté puis renomme : une coupure ne détruit jamais l'ancien fichier.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let tmp = path.with_extension("motion.tmp");
        std::fs::write(&tmp, self.to_json()?)
            .and_then(|_| std::fs::rename(&tmp, path))
            .map_err(|e| format!("Enregistrement impossible : {e}"))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let s = std::fs::read_to_string(path).map_err(|e| format!("Ouverture impossible : {e}"))?;
        let mut p = Project::parse(&s)?;
        p.find_videos(path.parent());
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_layer(id: u64) -> Layer {
        let kind = Kind::Text(TextProps::new("Été à Tana", "Inter", 400, 80.0));
        Layer::new(id, "Titre", kind, 1.0, 5.0)
    }

    fn project(layers: Vec<Layer>) -> Project {
        let mut p = Project::blank(Aspect::Wide);
        p.next_id = 100;
        p.scenes[0].layers = layers;
        p
    }

    #[test]
    fn color_hex_round_trip() {
        for c in [Color::hex(0x12AB9F), Color::hex(0xFF0000).alpha(40)] {
            assert_eq!(Color::parse(&c.to_hex()), Some(c));
        }
        assert_eq!(Color::parse("#12"), None);
        assert_eq!(Color::parse("éé"), None);
    }

    #[test]
    fn project_file_round_trip_with_image() {
        let mut l = text_layer(1);
        l.pos.put_key(0.5, vec2(3.0, 4.0));
        let mut p = project(vec![l]);
        let png = tiny_skia::Pixmap::new(3, 2).unwrap().encode_png().unwrap();
        let id = p.new_id();
        p.assets.insert(id, Arc::new(Asset::decode("logo.png", png.clone()).unwrap()));
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert_eq!(p, q);
        assert_eq!(q.assets[&id].bytes, png);
        assert_eq!(q.assets[&id].image.width(), 3);
    }

    #[test]
    fn a_large_photo_is_made_lighter() {
        let mut pm = tiny_skia::Pixmap::new(900, 600).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 40, 30, 255));
        let load = |pm: &tiny_skia::Pixmap| Asset::decode("photo", pm.encode_png().unwrap()).unwrap();
        let a = load(&pm).lighter(300);
        assert_eq!((a.image.width(), a.image.height(), a.name.as_str()), (300, 200, "photo"));
        let c = a.image.pixel(150, 100).unwrap();
        assert!(c.red().abs_diff(200) < 6 && c.green().abs_diff(40) < 6 && c.alpha() == 255);
        // Le fichier gardé dans le projet est bien celui-là.
        assert_eq!(Asset::decode("x", a.bytes.clone()).unwrap().image.width(), 300);
        // Déjà petite, ou à trous : elle reste comme elle est.
        assert_eq!(load(&pm).lighter(900).image.width(), 900);
        pm.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::TRANSPARENT;
        assert_eq!(load(&pm).lighter(300).image.width(), 900);
    }

    #[test]
    fn a_cut_travels_with_the_project() {
        let png = tiny_skia::Pixmap::new(30, 20).unwrap().encode_png().unwrap();
        let a = Asset::decode("logo.png", png).unwrap();
        let mask = Mask { w: 4, h: 3, data: (0..12).map(|i| i * 20).collect() };
        a.mask.set(Ok(mask.clone())).unwrap();
        let mut p = project(vec![]);
        let asset = p.new_id();
        p.assets.insert(asset, Arc::new(a));
        let touches = vec![crate::Touch { keep: false, size: 0.1, points: vec![vec2(0.5, 0.25), vec2(1.0, 1.0)], when: None }];
        let cut = Cut { mode: CutMode::Auto, edge: -0.3, touches, ..Cut::default() };
        let size = vec2(30.0, 20.0);
        let kind = Kind::Image(ImageProps { cut, ..ImageProps::new(asset, size) });
        p.scenes[0].layers.push(Layer::new(9, "photo", kind, 0.0, 1.0));
        let s = p.to_json().unwrap();
        let q = Project::from_json(&s).unwrap();
        assert_eq!(p, q);
        // Le sujet n'est pas à chercher de nouveau.
        assert_eq!(q.assets[&asset].mask_ready(), Some(&mask));
        assert_eq!(q.subjects().len(), 1);
        // Un masque illisible se recalcule, la photo reste.
        let text = mask_to_text(&mask).unwrap();
        let q = Project::from_json(&s.replace(&text, "AAAA")).unwrap();
        assert!(!q.assets[&asset].mask_done());
        // Une photo sans découpe n'écrit rien de plus qu'avant.
        let Kind::Image(i) = &mut p.scenes[0].layers.last_mut().unwrap().kind else { panic!() };
        i.cut = Cut::default();
        assert!(!p.to_json().unwrap().contains("\"cut\""));
    }

    #[test]
    fn a_cut_photo_is_made_at_the_size_it_shows() {
        let mut pm = tiny_skia::Pixmap::new(800, 400).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        let a = Arc::new(Asset::plain(pm));
        let cut = Cut { mode: CutMode::Auto, ..Cut::default() };
        _ = crate::want::wanted();
        // Pas encore reconnue : entière, et attendue.
        assert!(Arc::ptr_eq(&a.shown(&cut, None, 1.0), &a));
        assert_eq!(crate::want::wanted().len(), 1);
        let data = (0..64).map(|i| if i % 8 < 4 { 255 } else { 0 }).collect();
        a.mask.set(Ok(Mask { w: 8, h: 8, data })).unwrap();
        for (scale, w) in [(1.0, 800), (0.6, 800), (0.5, 400), (0.1, 100)] {
            let c = a.shown(&cut, None, scale);
            assert_eq!(c.image.width(), w);
            let at = |x: u32| c.image.pixel(x, w / 4).unwrap().alpha();
            assert_eq!((at(w / 8), at(w * 7 / 8)), (255, 0));
            // La même demande ne refait rien.
            assert!(Arc::ptr_eq(&a.shown(&cut, None, scale), &c));
        }
        assert!(Arc::ptr_eq(&a.shown(&Cut::default(), None, 1.0), &a) && crate::want::wanted().is_empty());
    }

    #[test]
    fn newer_or_broken_files_are_refused_with_a_message() {
        let mut p = project(vec![]);
        p.version = 99;
        assert!(Project::from_json(&p.to_json().unwrap()).unwrap_err().contains("plus récente"));
        assert!(Project::from_json("{").is_err());
    }

    #[test]
    fn locates_the_scene_shown_at_a_given_time() {
        let mut p = project(vec![]);
        p.scenes[0].duration = 2.0;
        let mut second = p.clone_scene(0);
        second.duration = 3.0;
        p.scenes.push(second);
        assert_eq!(p.duration(), 5.0);
        assert_eq!(p.locate(1.0), Some((0, 1.0)));
        assert_eq!(p.locate(2.0), Some((1, 0.0)));
        assert_eq!(p.locate(99.0), Some((1, 3.0)));
    }

    #[test]
    fn cloned_scene_gets_fresh_ids() {
        let mut p = project(vec![text_layer(1)]);
        let s = p.clone_scene(0);
        assert_ne!(s.id, p.scenes[0].id);
        assert_ne!(s.layers[0].id, 1);
    }

    #[test]
    fn lengthening_a_scene_stretches_only_full_length_layers() {
        let mut short = text_layer(1);
        short.end = 3.0;
        let mut p = project(vec![short, text_layer(2)]);
        p.scenes[0].set_duration(8.0);
        assert_eq!(p.scenes[0].layers[0].end, 3.0);
        assert_eq!(p.scenes[0].layers[1].end, 8.0);
    }

    #[test]
    fn a_word_moves_between_its_neighbours() {
        let mut t = TextProps::new("un deux trois", "Inter Tight", 400, 80.0);
        t.spoken = vec![0.2, 0.9];
        t.say(1, 0.5);
        assert_eq!(t.spoken, [0.2, 0.5, 0.9 + SPOKEN_GAP]);
        t.say(1, 9.0);
        assert_eq!(t.spoken[1], 0.9 + SPOKEN_GAP - SPOKEN_APART);
        t.say(1, 0.0);
        assert_eq!(t.spoken[1], 0.2 + SPOKEN_APART);
        t.say(0, -3.0);
        t.say(7, 2.0);
        assert_eq!((t.spoken[0], t.spoken.len()), (0.0, 3));
    }

    #[test]
    fn words_keep_their_moment_when_the_start_is_trimmed() {
        let mut l = text_layer(1);
        l.start = 1.0;
        let Kind::Text(t) = &mut l.kind else { unreachable!() };
        t.spoken = vec![0.5, 2.0];
        l.trim_start(2.0);
        assert_eq!(l.text().unwrap().spoken, [-0.5, 1.0]);
        l.trim_start(1.0);
        assert_eq!(l.text().unwrap().spoken, [0.5, 2.0]);
    }

    #[test]
    fn the_part_of_a_picture_that_shows_is_measured() {
        let mut img = tiny_skia::Pixmap::new(400, 200).unwrap();
        assert_eq!((Asset::plain(img.clone()).bounds(false), Asset::plain(img.clone()).has_holes()), (None, true));
        for (i, p) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 400, i / 400);
            if (100..300).contains(&x) && y >= 50 {
                p.copy_from_slice(&[9, 9, 9, 255]);
            }
        }
        let a = Asset::plain(img.clone());
        let b = a.bounds(false).unwrap();
        for (x, y) in b.iter().zip([0.25, 0.25, 0.75, 1.0]) {
            assert!((x - y).abs() < 0.01, "{b:?}");
        }
        assert!(a.has_holes() && a.bounds(true).is_none());
        img.fill(tiny_skia::Color::WHITE);
        let a = Asset::plain(img);
        assert!(!a.has_holes());
        assert_eq!(a.bounds(false), Some([0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn trimming_the_start_keeps_keys_in_place_in_the_video() {
        let mut l = text_layer(1);
        l.opacity.put_key(2.0, 0.5); // à 3 s dans la scène
        l.trim_start(2.0);
        assert_eq!(l.start + l.key_times(Prop::Opacity)[0], 3.0);
    }

    #[test]
    fn splitting_gives_two_adjacent_halves() {
        let mut l = text_layer(1);
        l.rot.put_key(3.0, 90.0);
        let b = l.split(2.5, 2).unwrap();
        assert_eq!((l.start, l.end, b.start, b.end), (1.0, 2.5, 2.5, 5.0));
        assert_eq!(b.start + b.key_times(Prop::Rot)[0], 4.0);
        assert!(l.split(1.0, 3).is_none());
    }

    #[test]
    fn replacing_a_color_changes_it_everywhere() {
        let red = Color::hex(0xD0021B);
        let mut l = text_layer(1);
        l.fill = Fill::solid(red);
        let mut p = project(vec![l]);
        p.scenes[0].background = Fill::linear(red, Color::BLACK, 0.0);
        assert_eq!(p.palette()[0], red);
        // Un mot géant dans la même couleur, à moitié transparent, reste assorti.
        let mut faint = text_layer(2);
        faint.fill = Fill::solid(red.alpha(110));
        p.scenes[0].layers.push(faint);
        p.replace_color(red, Color::WHITE);
        assert_eq!(p.scenes[0].layers[1].fill.c1.v, Color::WHITE.alpha(110));
        assert!(!p.palette().contains(&red));
        assert_eq!(p.scenes[0].background.c1.v, Color::WHITE);
    }

    #[test]
    fn changing_format_keeps_content_centered() {
        let mut l = text_layer(1);
        l.pos = vec2(960.0, 540.0).into();
        let mut p = project(vec![l]);
        p.set_size(1080, 1920);
        let l = &p.scenes[0].layers[0];
        assert_eq!(l.pos.v, vec2(540.0, 960.0));
        assert!(l.scale.v.x < 1.0);
    }

    #[test]
    fn a_number_climbs_to_its_value() {
        let c = Tally { at: 1.0, dur: 2.0 };
        for (text, zero) in [("95 %", "0 %"), ("2 500 étudiants", "0 étudiants"), ("4,5 ans", "0,0 ans"), ("Plus de 3X", "Plus de 0X"), ("n° 007", "n° 000")] {
            assert_eq!(c.text(text, 0.5).as_deref(), Some(zero));
            assert_eq!(c.text(text, 3.0), None, "arrivé, le texte est tel qu'on l'a écrit");
            let mut last = 0u64;
            for i in 0..40 {
                let s = c.text(text, 1.0 + i as f64 * 0.05).unwrap();
                let n: u64 = s.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap();
                assert!(n >= last, "{text} : {s}");
                last = n;
            }
        }
        // Les milliers gardent leur espace, et n'arrivent qu'avec le quatrième chiffre.
        let all: Vec<String> = (0..60).filter_map(|i| c.text("12 500", 1.0 + i as f64 / 30.0)).collect();
        assert!(all.iter().any(|s| s.len() == 6 && &s[2..3] == " ") && all.iter().all(|s| !s.starts_with(' ')), "{all:?}");
        assert!(!Tally::suits("Bonjour") && c.text("Bonjour", 0.0).is_none());
        // Un nombre démesuré ne fait rien tomber.
        assert_eq!(c.text(&"9".repeat(60), 1.5), None);
        let t = TextProps { tally: Some(c), ..TextProps::new("95 %", "Inter", 800, 60.0) };
        assert_eq!((t.shown(0.0).text.as_str(), t.shown(3.0).text.as_str()), ("0 %", "95 %"));
    }

    #[test]
    fn moving_a_key_past_another_keeps_order() {
        let mut l = text_layer(1);
        for t in [0.0, 1.0, 2.0] {
            l.opacity.put_key(t, t as f32);
        }
        l.move_key(Prop::Opacity, 0.0, 1.5);
        assert_eq!(l.key_times(Prop::Opacity), [1.0, 1.5, 2.0]);
        assert_eq!(l.opacity.at(1.5), 0.0);
    }

    #[test]
    fn sounds_travel_with_the_project() {
        let mut p = Project::blank(Aspect::Wide);
        let bytes = crate::audio::wav(&vec![[9000, -9000]; 24_000], 48_000);
        let a = Arc::new(Audio::decode("Clic", bytes).unwrap());
        let (id, key, lost) = (p.new_id(), p.new_id(), p.new_id());
        p.sounds.push(Sound::new(id, key, &a, 1.5));
        p.audios.insert(key, a.clone());
        p.audios.insert(lost, a);
        p.drop_unused_assets();
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(p == q);
        assert_eq!(q.audios.keys().copied().collect::<Vec<_>>(), [key]);
        assert_eq!(q.audios[&key].duration(), 0.5);
        assert_eq!(q.sounds[0].start, 1.5);
        // Le son ne change rien aux images déjà calculées.
        let mut r = q.clone();
        r.sounds[0].volume = 0.2.into();
        assert!(r != q && r.same_picture(&q));
    }

    #[test]
    fn projects_from_before_sound_still_open() {
        let mut v: serde_json::Value = serde_json::from_str(&Project::blank(Aspect::Tall).to_json().unwrap()).unwrap();
        let o = v.as_object_mut().unwrap();
        o.remove("sounds");
        o.remove("audios");
        o.insert("version".into(), 1.into());
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.sounds.is_empty());
        assert_eq!(p.version, FORMAT_VERSION);
    }

    #[test]
    fn a_damaged_sound_entry_never_breaks_the_project() {
        let mut p = Project::blank(Aspect::Wide);
        let a = Audio::decode("x", crate::audio::wav(&[[1, 1]; 4800], 48_000)).unwrap();
        let mut s = Sound::new(77, 5, &a, 0.0);
        (s.start, s.len, s.offset, s.fade_out) = (f64::MAX, -4.0, 1e12, f32::MAX);
        p.audios.insert(5, Arc::new(a));
        p.sounds = vec![s.clone(), Sound { audio: 999, ..s }];
        p.sanitize();
        assert_eq!(p.sounds.len(), 1);
        assert!(p.next_id > 77);
        crate::audio::Mix::new(&p).read(0, &mut [[0.0; 2]; 64]);
    }
}
