//! L'apparence des sous-titres. Tailles et places sont des parts de l'image : elles valent pour tous les formats.

use crate::Within;
use super::cut::Room;
use crate::geom::Box2;
use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    /// Petit, sans fond, une ombre douce : comme dans un film documentaire.
    Film,
    /// Le mot dit prend la couleur.
    Color,
    /// Un seul mot à l'écran.
    Single,
    /// Le mot dit reçoit un cadre plein.
    Frame,
    /// Sur une bande sombre.
    Band,
    /// Des lignes serrées de tailles différentes, le mot fort en couleur : comme dans les vidéos verticales.
    Stack,
}

impl Style {
    pub const ALL: [Style; 6] = [Style::Film, Style::Stack, Style::Color, Style::Single, Style::Frame, Style::Band];

    pub fn label(self) -> &'static str {
        match self {
            Style::Film => "Documentaire",
            Style::Color => "Mot en couleur",
            Style::Single => "Un mot à la fois",
            Style::Frame => "Mot encadré",
            Style::Band => "Classique",
            Style::Stack => "Mots empilés",
        }
    }

    /// Vrai si le style suit chaque mot dit.
    pub fn follows(self) -> bool {
        matches!(self, Style::Color | Style::Single | Style::Frame | Style::Stack)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub style: Style,
    pub font: String,
    pub weight: u16,
    /// Hauteur des lettres, en part du petit côté de l'image.
    pub size: f32,
    #[serde(default)]
    pub caps: bool,
    /// Garde les points et les virgules.
    #[serde(default = "yes")]
    pub signs: bool,
    pub color: Color,
    /// Couleur du mot dit, ou de son cadre.
    pub accent: Color,
    /// Épaisseur du contour noir, en part de la taille.
    #[serde(default)]
    pub outline: f32,
    /// Force de l'ombre, 0..1.
    #[serde(default)]
    pub shadow: f32,
    /// Opacité de la bande derrière le texte, 0..1.
    #[serde(default)]
    pub band: f32,
    /// Place dans l'image, 0..1 : le milieu en largeur, tout en haut à tout en bas en hauteur.
    pub x: f32,
    pub y: f32,
    /// Largeur que le texte peut prendre, en part de l'image.
    pub width: f32,
    pub rows: u8,
    /// Descend sous les visages, et se fait plus petit s'il le faut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dodge: bool,
}

fn yes() -> bool {
    true
}

pub const SIZES: std::ops::RangeInclusive<f32> = 0.015..=0.4;
/// Marge que le texte garde avec les bords, en part du petit côté.
const MARGIN: f32 = 0.02;

impl Look {
    /// Un style tel qu'il est proposé pour une image de cette taille.
    pub fn new(style: Style, w: u32, h: u32) -> Look {
        let tall = h > w;
        let base = Look {
            style,
            font: "Montserrat".into(),
            weight: 900,
            size: 0.092,
            caps: false,
            signs: false,
            color: Color::WHITE,
            accent: Color::hex(0xFFD628),
            outline: 0.13,
            shadow: 0.35,
            band: 0.0,
            x: 0.5,
            // En vidéo verticale, le bas est caché par les boutons des réseaux.
            y: if tall { 0.8 } else { 0.9 },
            width: if tall { 0.86 } else { 0.8 },
            rows: if tall { 2 } else { 1 },
            dodge: tall,
        };
        match style {
            Style::Film => Look {
                font: "Inter".into(),
                weight: 600,
                size: 0.043,
                signs: true,
                color: Color::hex(0xFCFCFA),
                outline: 0.0,
                shadow: 1.0,
                y: if tall { 0.815 } else { 0.935 },
                width: if tall { 0.84 } else { 0.62 },
                rows: 2,
                ..base
            },
            Style::Color => Look { caps: true, ..base },
            Style::Single => Look { size: 0.17, rows: 1, outline: 0.1, ..base },
            Style::Frame => Look { accent: Color::hex(0x232E65), ..base },
            Style::Stack => Look {
                font: "Inter Tight".into(),
                size: 0.14,
                caps: true,
                outline: 0.0,
                shadow: 0.8,
                // Sous le visage, au-dessus des boutons des réseaux.
                y: if tall { 0.68 } else { 0.88 },
                width: if tall { 0.84 } else { 0.5 },
                rows: 3,
                ..base
            },
            Style::Band => Look {
                font: "Inter".into(),
                weight: 600,
                size: 0.046,
                signs: true,
                outline: 0.0,
                shadow: 0.0,
                band: 0.8,
                y: if tall { 0.82 } else { 0.94 },
                width: if tall { 0.84 } else { 0.62 },
                rows: 2,
                ..base
            },
        }
    }

    /// Passe à un autre format : ce qui n'a pas été réglé à la main prend la valeur prévue pour lui.
    pub(super) fn fit(&mut self, (ow, oh): (u32, u32), (w, h): (u32, u32)) {
        let (old, new) = (Look::new(self.style, ow, oh), Look::new(self.style, w, h));
        for (v, o, n) in [(&mut self.y, old.y, new.y), (&mut self.width, old.width, new.width), (&mut self.size, old.size, new.size)] {
            if (*v - o).abs() < 1e-3 {
                *v = n;
            }
        }
        if self.rows == old.rows {
            self.rows = new.rows;
        }
        if self.dodge == old.dodge {
            self.dodge = new.dodge;
        }
    }

    /// Vrai si passer à `o` change la longueur des sous-titres.
    pub(super) fn breaks(&self, o: &Look) -> bool {
        let key = |l: &Look| (l.style, l.font.clone(), l.weight, l.size.to_bits(), l.caps, l.signs, l.width.to_bits(), l.rows, l.band > 0.0);
        key(self) != key(o)
    }

    pub(super) fn sanitize(&mut self) {
        let sane = |v: &mut f32, lo: f32, hi: f32| *v = if v.is_finite() { v.within(lo, hi) } else { lo };
        sane(&mut self.size, *SIZES.start(), *SIZES.end());
        sane(&mut self.outline, 0.0, 0.4);
        for v in [&mut self.shadow, &mut self.band, &mut self.x, &mut self.y] {
            sane(v, 0.0, 1.0);
        }
        sane(&mut self.width, 0.2, 1.0);
        self.rows = self.rows.clamp(1, 4);
    }

    /// Taille des lettres, en points du projet.
    pub(super) fn em(&self, p: &Project) -> f32 {
        self.size * p.width.min(p.height) as f32
    }

    /// Interligne, en part de la taille.
    fn step(&self) -> f32 {
        match self.style {
            Style::Film => 1.32,
            Style::Color | Style::Single => 1.36,
            Style::Frame => 1.52,
            Style::Band => 1.5,
            Style::Stack => 1.0,
        }
    }

    /// Le texte à mettre en page.
    pub(super) fn props(&self, p: &Project, text: String) -> TextProps {
        let mut t = TextProps::new("", &self.font, self.weight, self.em(p));
        (t.text, t.caps, t.align, t.line_height) = (text, self.caps, Align::Center, self.step());
        if self.style == Style::Stack {
            t.tracking = -28.0;
        }
        t.fit = self.room_width(p);
        t
    }

    fn room_width(&self, p: &Project) -> f32 {
        let margins = 2.0 * (MARGIN * p.width.min(p.height) as f32 + self.pad(p).0);
        (self.width * p.width as f32).min(p.width as f32 - margins).max(1.0)
    }

    /// Ce que la bande ajoute autour du texte.
    pub(super) fn pad(&self, p: &Project) -> (f32, f32) {
        let em = self.em(p);
        if self.band > 0.0 { (em * 0.62, em * 0.36) } else { (0.0, 0.0) }
    }

    pub(super) fn room(&self, p: &Project, space: f32) -> Room {
        let (words, rows, width) = match self.style {
            Style::Film | Style::Band => (0, self.rows as usize, self.room_width(p)),
            Style::Color | Style::Frame => (if self.rows > 1 { 4 } else { 5 }, self.rows as usize, self.room_width(p)),
            Style::Single => (4, 1, f32::MAX),
            Style::Stack => (super::stack::TOGETHER, 4, self.room_width(p)),
        };
        Room { words, rows, width, space }
    }

    /// Coin haut gauche d'un bloc de cette taille.
    pub(super) fn corner(&self, p: &Project, w: f32, h: f32) -> (f32, f32) {
        let m = MARGIN * p.width.min(p.height) as f32;
        let (pw, ph) = (p.width as f32, p.height as f32);
        let x = (self.x * pw - w / 2.0).min(pw - m - w).max(m.min((pw - w) / 2.0));
        (x, m + self.y * (ph - 2.0 * m - h))
    }

    /// Déplace un bloc affiché en `at` de (`dx`, `dy`) points.
    pub fn shift(&mut self, p: &Project, at: Box2, dx: f32, dy: f32) {
        let m = MARGIN * p.width.min(p.height) as f32;
        let free = (p.height as f32 - 2.0 * m - at.h()).max(1.0);
        self.x = ((at.center().0 + dx) / p.width as f32).clamp(0.0, 1.0);
        self.y = ((at.y0 + dy - m) / free).clamp(0.0, 1.0);
        // Placé à la main : il reste où on l'a mis.
        self.dodge = false;
    }

    /// Le même, avec le haut de son bloc, de hauteur `h`, à `top`.
    pub(super) fn from_top(&self, p: &Project, top: f32, h: f32) -> Look {
        let m = MARGIN * p.width.min(p.height) as f32;
        Look { y: ((top - m) / (p.height as f32 - 2.0 * m - h).max(1.0)).clamp(0.0, 1.0), ..self.clone() }
    }
}
