//! Une liste : des points, un programme, des mots clés ou des chiffres, qui se mettent en page tout seuls.
//!
//! C'est un bloc qui sait refaire son contenu. On lui donne des lignes et la place dont il dispose ; il choisit la
//! taille, les retours à la ligne et le nombre de colonnes, puis pose un calque par élément. Toutes les lignes ont
//! la même taille, et rien ne sort de la place prévue.

use crate::Within;
use crate::block::Block;
use crate::cue::Hook;
use crate::model::*;
use crate::presets::{Motion, Preset, Unit};
use crate::text::layout;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListStyle {
    /// Des points numérotés, séparés par un filet.
    #[default]
    Numbers,
    Dots,
    /// Des heures le long d'un fil.
    Program,
    /// Des expressions de part et d'autre de la personne.
    Words,
    /// De grands chiffres et leur légende.
    Figures,
    /// Des chiffres, avec une barre qui se remplit.
    Bars,
}

impl ListStyle {
    pub const ALL: [(ListStyle, &'static str); 6] = [
        (ListStyle::Numbers, "Numéros"),
        (ListStyle::Dots, "Puces"),
        (ListStyle::Program, "Programme"),
        (ListStyle::Words, "Mots clés"),
        (ListStyle::Figures, "Chiffres"),
        (ListStyle::Bars, "Chiffres et barres"),
    ];

    /// Ce qu'on écrit devant chaque ligne : une heure ou un chiffre. Rien : la ligne n'a qu'un texte.
    pub fn lead(self) -> Option<&'static str> {
        match self {
            ListStyle::Program => Some("00 H 00"),
            ListStyle::Figures | ListStyle::Bars => Some("100"),
            _ => None,
        }
    }

    fn form(self) -> Form {
        let f = |lead: (&'static str, u16, f32), text: (&'static str, u16, f32), line, tight, pitch, gap, most| Form { lead, text, line, tight, pitch, gap, most };
        match self {
            ListStyle::Numbers => f((SERIF, 700, 44.0), (SANS, 500, 38.0), 1.22, 72.0, 92.0, 80.0, 2),
            ListStyle::Dots => f((SANS, 500, 14.0), (SANS, 500, 42.0), 1.22, 62.0, 84.0, 80.0, 2),
            ListStyle::Program => f(("Bebas Neue", 400, 88.0), (SANS, 700, 46.0), 1.16, 104.0, 162.0, 80.0, 2),
            ListStyle::Words => f((SERIF, 700, 0.0), (SERIF, 700, 84.0), 1.16, 160.0, 280.0, 0.0, 2),
            ListStyle::Figures => f((SERIF, 700, 160.0), ("Poppins", 400, 49.6), 1.2, 250.0, 280.0, 90.0, 3),
            ListStyle::Bars => f((SERIF, 700, 180.0), (SANS, 500, 37.0), 1.2, 325.0, 370.0, 100.0, 4),
        }
    }
}

const SERIF: &str = "Playfair Display";
const SANS: &str = "Montserrat";

/// Mesures d'un style, à sa taille normale.
struct Form {
    /// Police, graisse et taille de ce qui est devant, puis du texte.
    lead: (&'static str, u16, f32),
    text: (&'static str, u16, f32),
    /// Hauteur d'une ligne de texte, par rapport à sa taille.
    line: f32,
    /// Hauteur d'un élément dont le texte tient sur une ligne, sans air autour.
    tight: f32,
    /// Distance normale d'un élément au suivant.
    pitch: f32,
    /// Écart entre deux colonnes.
    gap: f32,
    /// Colonnes au plus.
    most: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    pub text: String,
    /// L'heure ou le chiffre.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lead: String,
    /// Ses calques dans le bloc, toujours dans le même ordre : un bruitage attaché à l'un d'eux le reste.
    #[serde(default)]
    pub ids: Vec<u64>,
}

impl ListItem {
    pub fn new(lead: &str, text: &str) -> ListItem {
        ListItem { text: text.into(), lead: lead.into(), ids: Vec::new() }
    }

    /// Une ligne d'un texte collé : sa puce s'en va, son heure ou son chiffre va devant. Rien si elle est vide.
    pub fn read(line: &str, style: ListStyle) -> Option<ListItem> {
        const LINKS: [char; 9] = [' ', '\u{a0}', '\u{202f}', '\t', '-', '–', '—', ':', '|'];
        let s = line.trim().trim_start_matches(['•', '·', '*', '-', '–', '—', '▪', '●', '◦', '✓', '→', ' ', '\t', '\u{a0}']);
        // « 3. » ou « 3) » : la liste compte elle-même.
        let digits = s.chars().take_while(char::is_ascii_digit).count();
        let s = if (1..3).contains(&digits) && s[digits..].starts_with(['.', ')']) && s[digits + 1..].starts_with([' ', '\t', '\u{a0}']) { s[digits + 1..].trim_start() } else { s };
        if s.trim().is_empty() {
            return None;
        }
        let cut = match style.lead() {
            None => 0,
            Some(_) if !s.starts_with(|c: char| c.is_ascii_digit() || c == '+') => 0,
            Some(_) if style == ListStyle::Program => {
                let space = |c: char| c == ' ' || c == '\u{a0}' || c == '\u{202f}';
                let long: usize = s.chars().take_while(|c| c.is_ascii_digit() || space(*c) || matches!(c, 'h' | 'H' | ':')).map(char::len_utf8).sum();
                let head = &s[..long];
                // « 8 heures » : le mot commence comme une heure, mais il continue.
                let head = if s[long..].starts_with(char::is_alphabetic) { head.trim_end_matches(|c: char| !c.is_ascii_digit() && !space(c)) } else { head };
                if head.contains(['h', 'H', ':']) { head.len() } else { 0 }
            }
            Some(_) => {
                let mut end = 0;
                for w in s.split(' ') {
                    let number = w.starts_with(|c: char| c.is_ascii_digit() || c == '+') || end > 0 && matches!(w, "%" | "€" | "$" | "Ar" | "k" | "M" | "+");
                    if !number {
                        break;
                    }
                    end += w.len() + usize::from(end > 0);
                }
                end
            }
        };
        let (lead, text) = s.split_at(cut);
        Some(ListItem::new(lead.trim_matches(LINKS), text.trim_start_matches(LINKS).trim_end()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub style: ListStyle,
    pub items: Vec<ListItem>,
    /// Place dont elle dispose dans l'image : gauche, haut, droite, bas.
    pub zone: [f32; 4],
    /// Taille voulue, 1 = celle du style. Elle rétrécit quand il le faut.
    pub scale: f32,
    /// Distance voulue d'une ligne à la suivante, en pixels. 0 = celle du style.
    #[serde(default)]
    pub pitch: f32,
    /// Au milieu de sa place, et non en haut.
    #[serde(default)]
    pub middle: bool,
    /// Rangée contre le bord droit.
    #[serde(default)]
    pub right: bool,
    /// Largeur laissée libre au milieu des mots clés.
    #[serde(default)]
    pub free: f32,
    pub ink: Color,
    pub accent: Color,
    /// Police choisie. Rien : celles du style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Une ombre douce derrière les textes, pour une vidéo.
    #[serde(default)]
    pub shade: bool,
    /// Chaque élément à une distance un peu différente de la caméra.
    #[serde(default)]
    pub deep: bool,
    /// Arrivée du premier élément, et écart avec le suivant, en secondes.
    pub at: f32,
    pub step: f32,
    /// Durée du départ, 0 = elle reste jusqu'au bout.
    #[serde(default)]
    pub out: f32,
    /// Même au plus petit, tout ne se lit pas bien : il vaut mieux la couper en deux.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crowded: bool,
    /// Calques qui ne sont à aucun élément : le fil d'un programme.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<u64>,
}

/// Plus de lignes ne tiendraient dans aucune image.
pub const MOST: usize = 40;
/// Plus petite taille confortable d'un texte, dans une image de 1080 de côté.
const LEGIBLE: f32 = 26.0;
/// Sous cette taille, une liste passe volontiers sur deux colonnes.
const SMALL: f32 = 32.0;
/// Chaque chiffre a sa barre ; seul un pourcentage dit vraiment jusqu'où elle va.
const FULL: [f32; 5] = [0.92, 0.78, 0.66, 0.84, 0.72];

impl Default for List {
    fn default() -> List {
        List {
            style: ListStyle::Numbers,
            items: Vec::new(),
            zone: [100.0, 100.0, 980.0, 980.0],
            scale: 1.0,
            pitch: 0.0,
            middle: false,
            right: false,
            free: 0.0,
            ink: Color::WHITE,
            accent: Color::WHITE,
            font: None,
            shade: false,
            deep: false,
            at: 0.2,
            step: 0.4,
            out: 0.0,
            crowded: false,
            ids: Vec::new(),
        }
    }
}

/// Largeurs des mots d'un texte, pour une taille de 1.
pub(crate) struct Words {
    /// Une suite par ligne imposée : le mot, et sa largeur.
    rows: Vec<Vec<(String, f32)>>,
    space: f32,
}

fn wide(text: &str, font: &str, weight: u16) -> f32 {
    measure(&TextProps::new(text, font, weight, 100.0))
}

fn measure(t: &TextProps) -> f32 {
    layout(t).area.map_or(0.0, |a| a.w()) / 100.0
}

impl Words {
    fn of(text: &str, font: &str, weight: u16) -> Words {
        Words::like(&TextProps::new("", font, weight, 100.0), text)
    }

    /// Ce texte, écrit comme `t` : sa police, ses capitales, son espacement.
    pub(crate) fn like(t: &TextProps, text: &str) -> Words {
        let one = |s: &str| measure(&TextProps { italic: t.italic, tracking: t.tracking, caps: t.caps, ..TextProps::new(s, &t.font, t.weight, 100.0) });
        let space = (one("n n") - one("nn")).max(0.1);
        let row = |s: &str| crate::text::words(s).into_iter().map(|w| (w.to_string(), one(w))).collect();
        Words { rows: text.trim().split('\n').map(row).collect(), space }
    }

    /// Lignes voulues.
    pub(crate) fn count(&self) -> usize {
        self.rows.len()
    }

    /// Largeur de la plus longue ligne, sans la couper.
    pub(crate) fn whole(&self) -> f32 {
        let row = |r: &Vec<(String, f32)>| r.iter().map(|w| w.1).sum::<f32>() + self.space * r.len().saturating_sub(1) as f32;
        self.rows.iter().map(row).fold(0.0, f32::max)
    }

    pub(crate) fn longest(&self) -> f32 {
        self.rows.iter().flatten().map(|w| w.1).fold(0.0, f32::max)
    }

    /// Ses lignes, quand chacune a cette largeur au plus.
    pub(crate) fn cut(&self, room: f32) -> Vec<String> {
        let mut out = Vec::new();
        for row in &self.rows {
            let (mut line, mut long) = (String::new(), 0.0);
            for (w, n) in row {
                if !line.is_empty() && long + self.space + n > room {
                    out.push(std::mem::take(&mut line));
                    long = 0.0;
                }
                if !line.is_empty() {
                    line.push(' ');
                    long += self.space;
                }
                line.push_str(w);
                long += n;
            }
            out.push(line);
        }
        out
    }

    /// Autant de lignes, mais de longueurs voisines : pas de mot seul à la fin.
    pub(crate) fn even(&self, room: f32) -> Vec<String> {
        let n = self.cut(room).len();
        let (mut lo, mut hi) = (self.longest().min(room), room);
        for _ in 0..12 {
            let m = (lo + hi) / 2.0;
            if self.cut(m).len() > n { lo = m } else { hi = m }
        }
        self.cut(hi)
    }
}

/// Une mise en page qui tient.
#[derive(Clone, Copy, Debug)]
struct Plan {
    k: f32,
    cols: usize,
    /// Largeur d'une colonne, et du texte dedans.
    cell: f32,
    room: f32,
}

struct Ruler {
    form: Form,
    texts: Vec<Words>,
    leads: f32,
    zone: (f32, f32),
}

impl List {
    /// Une nouvelle ligne, à remplir.
    pub fn blank(&self) -> ListItem {
        ListItem::new(self.style.lead().unwrap_or(""), "")
    }

    /// Change de style : tailles et distances redeviennent les siennes. `side` : petit côté de l'image.
    pub fn restyle(&mut self, style: ListStyle, side: f32) {
        (self.style, self.scale, self.pitch) = (style, side / 1080.0, 0.0);
        let wide = self.zone[2] - self.zone[0];
        self.free = if style == ListStyle::Words { wide * if wide > side { 0.3 } else { 0.05 } } else { 0.0 };
        self.deep &= self.across();
        self.right &= matches!(style, ListStyle::Figures | ListStyle::Bars);
        for i in &mut self.items {
            i.ids.truncate(1);
            if i.lead.trim().is_empty() {
                i.lead = style.lead().unwrap_or("").into();
            }
        }
    }

    pub fn lead_font(&self) -> &str {
        self.font.as_deref().unwrap_or(self.style.form().lead.0)
    }

    pub fn text_font(&self) -> &str {
        self.font.as_deref().unwrap_or(self.style.form().text.0)
    }

    /// Colonnes remplies de gauche à droite, ligne après ligne, plutôt que de haut en bas.
    fn across(&self) -> bool {
        matches!(self.style, ListStyle::Words | ListStyle::Figures | ListStyle::Bars)
    }

    /// Taille du texte quand tout est `k` fois plus grand. Une légende rétrécit moins que son chiffre.
    fn size(&self, k: f32) -> f32 {
        let s = self.style.form().text.2;
        if self.style == ListStyle::Bars { s * k.max(0.0).sqrt() } else { s * k }
    }

    fn rows(&self, cols: usize) -> usize {
        self.items.len().div_ceil(cols.max(1))
    }

    /// Ligne et colonne de l'élément `i`.
    fn spot(&self, i: usize, cols: usize) -> (usize, usize) {
        if self.across() { (i / cols, i % cols) } else { (i % self.rows(cols), i / self.rows(cols)) }
    }

    /// Place prise à gauche du texte.
    fn indent(&self, r: &Ruler, k: f32) -> f32 {
        k * match self.style {
            ListStyle::Numbers if self.items.len() > 9 => 84.0,
            ListStyle::Numbers => 62.0,
            ListStyle::Dots => 44.0,
            ListStyle::Program if r.leads > 0.0 => 62.0 + r.leads * r.form.lead.2 + 46.0,
            ListStyle::Program => 62.0,
            _ => 0.0,
        }
    }

    fn plan(&self, r: &Ruler, k: f32, cols: usize) -> Plan {
        let gap = if self.style == ListStyle::Words { self.free } else { r.form.gap * k };
        let cell = ((r.zone.0 - gap * (cols - 1) as f32) / cols as f32).max(1.0);
        Plan { k, cols, cell, room: (cell - self.indent(r, k)).max(1.0) }
    }

    /// Hauteur de chaque rangée, sans l'air entre elles.
    fn heights(&self, r: &Ruler, p: &Plan) -> Vec<f32> {
        let size = self.size(p.k);
        let mut out = vec![0f32; self.rows(p.cols)];
        for (i, w) in r.texts.iter().enumerate() {
            let more = w.cut(p.room / size).len().max(1) - 1;
            let row = &mut out[self.spot(i, p.cols).0];
            *row = row.max(r.form.tight * p.k + more as f32 * size * r.form.line);
        }
        out
    }

    fn fits(&self, r: &Ruler, p: &Plan) -> bool {
        let long = r.texts.iter().map(Words::longest).fold(0.0, f32::max) * self.size(p.k);
        // Un chiffre au-dessus de sa légende a toute la colonne.
        let lead = if matches!(self.style, ListStyle::Figures | ListStyle::Bars) { r.leads * r.form.lead.2 * p.k } else { 0.0 };
        long <= p.room && lead <= p.cell && self.heights(r, p).iter().sum::<f32>() <= r.zone.1
    }

    /// La plus grande taille qui tient sur autant de colonnes.
    fn best(&self, r: &Ruler, cols: usize) -> Plan {
        let mut k = self.scale;
        for _ in 0..90 {
            let p = self.plan(r, k, cols);
            if self.fits(r, &p) {
                // Un peu plus petit mais sur moins de lignes, c'est plus net.
                let lines = |p: &Plan| r.texts.iter().map(|w| w.cut(p.room / self.size(p.k)).len()).sum::<usize>();
                let q = self.plan(r, k * 0.88, cols);
                let keep = matches!(self.style, ListStyle::Figures | ListStyle::Bars);
                return if !keep && lines(&q) < lines(&p) { q } else { p };
            }
            k *= 0.97;
        }
        self.plan(r, k, cols)
    }

    fn choose(&self, r: &Ruler, unit: f32) -> Plan {
        if self.style == ListStyle::Words {
            return self.best(r, 2);
        }
        let mut p = self.best(r, 1);
        for cols in 2..=r.form.most.min(self.items.len()) {
            // Une liste se lit mieux d'un seul tenant : on ne la partage que si elle devient petite.
            if !self.across() && self.size(p.k) >= SMALL * unit {
                break;
            }
            let q = self.best(r, cols);
            if q.k > p.k * 1.12 {
                p = q;
            }
        }
        p
    }

    /// Écart entre deux arrivées : une longue liste ne fait pas attendre.
    fn pace(&self) -> f32 {
        self.step * (5.0 / self.items.len().max(1) as f32).within(0.5, 1.0)
    }

    /// Temps qu'il lui faut pour arriver, être lue et repartir.
    pub fn need(&self) -> f64 {
        let words = |s: &str| if s.trim().is_empty() { 0 } else { crate::text::words(s).len() };
        let lead = |i: &ListItem| if self.style.lead().is_some() { words(&i.lead).min(1) } else { 0 };
        let words: usize = self.items.iter().map(|i| words(&i.text) + lead(i)).sum();
        let last = self.pace() * self.items.len().saturating_sub(1) as f32;
        // On lit déjà pendant que la suite arrive.
        (self.at + last + 0.8 + (words as f32 * 0.22 - last).within(1.2, 12.0) + self.out) as f64
    }

    /// Pose ses calques, qui restent `long` secondes. `frame` : taille de l'image ; `away` : distance à la caméra.
    fn lay(&mut self, frame: (f32, f32), away: f32, long: f64, next: &mut dyn FnMut() -> u64) -> Vec<Layer> {
        self.sanitize();
        let unit = frame.0.min(frame.1) / 1080.0;
        let form = self.style.form();
        let (lf, tf) = (self.lead_font().to_string(), self.text_font().to_string());
        let used = self.style.lead().is_some();
        let r = Ruler {
            texts: self.items.iter().map(|i| Words::of(&i.text, &tf, form.text.1)).collect(),
            leads: if used { self.items.iter().map(|i| wide(i.lead.trim(), &lf, form.lead.1)).fold(0.0, f32::max) } else { 0.0 },
            zone: (self.zone[2] - self.zone[0], self.zone[3] - self.zone[1]),
            form,
        };
        let p = self.choose(&r, unit);
        let (k, size) = (p.k, self.size(p.k));
        self.crowded = size < LEGIBLE * unit * 0.98;
        let form = &r.form;
        let heights = self.heights(&r, &p);
        let rows = heights.len();
        let full: f32 = heights.iter().sum();
        let pitch = if self.pitch > 0.0 { self.pitch } else { form.pitch * self.scale };
        let air = ((pitch / self.scale - form.tight).max(0.0) * k).min(if rows > 1 { (r.zone.1 - full).max(0.0) / (rows - 1) as f32 } else { f32::MAX });
        let tall = full + air * (rows - 1) as f32;
        let mut top = self.zone[1] + if self.middle { ((r.zone.1 - tall) / 2.0).max(0.0) } else { 0.0 };
        let mut tops = Vec::with_capacity(rows);
        for h in &heights {
            tops.push(top);
            top += h + air;
        }

        let mut pen = Pen { long, out: self.out, shade: self.shade, unit, away, id: 0, made: Vec::new() };
        let (ink, accent) = (self.ink, self.accent);
        let ink_low = ink.alpha((ink.a as f32 * 0.88) as u8);
        let (pace, indent) = (self.pace(), self.indent(&r, k));
        let n = self.items.len();
        let lh = size * form.line;
        if self.style == ListStyle::Program {
            // Le fil descend d'une heure à la suivante, dans chaque colonne.
            for c in 0..p.cols {
                let mine: Vec<usize> = (0..n).filter(|i| self.spot(*i, p.cols).1 == c).collect();
                if self.ids.len() <= c {
                    self.ids.push(next());
                }
                let mid = |i: usize| tops[self.spot(i, p.cols).0] + heights[self.spot(i, p.cols).0] / 2.0;
                let (Some(a), Some(z)) = (mine.first(), mine.last().filter(|_| mine.len() > 1)) else { continue };
                let x = self.zone[0] + c as f32 * (p.cell + form.gap * k);
                pen.id = self.ids[c];
                let dur = (pace * (mine.len() - 1) as f32 + 0.6).max(0.6);
                let e = Motion::new(Preset::Wipe, dur).dir(Dir::Down).delay(self.at - 0.05 + pace * *a as f32);
                pen.shape("Fil", ShapeKind::Rect, (6.0 * k, mid(*z) - mid(*a)), accent, (x, (mid(*a) + mid(*z)) / 2.0), e);
            }
        }
        let free = if self.style == ListStyle::Words { self.free } else { form.gap * k };
        for i in 0..n {
            let (row, col) = self.spot(i, p.cols);
            let (y, h) = (tops[row], heights[row]);
            let at = self.at + pace * i as f32;
            // Une rangée incomplète, contre le bord droit, commence quand même par la droite.
            let x = self.zone[0] + col as f32 * (p.cell + free);
            if self.deep {
                let set: &[f32] = match self.style {
                    ListStyle::Words => &[0.18, -0.12, -0.12, 0.18],
                    ListStyle::Figures => &[0.12, -0.06],
                    ListStyle::Bars => &[0.05, 0.0, -0.05],
                    _ => &[0.04, 0.0],
                };
                pen.away = set[i % set.len()];
            }
            let lines = r.texts[i].even(p.room / size);
            let extra = (lines.len().max(1) - 1) as f32 * lh;
            let text = lines.join("\n");
            let item = &mut self.items[i];
            let mut role = 0;
            let mut id = || {
                if item.ids.len() <= role {
                    item.ids.push(next());
                }
                role += 1;
                item.ids[role - 1]
            };
            let lead = item.lead.trim().to_string();
            let word = |s: &str, font: &str, weight, size, align, fit| {
                let mut t = TextProps::new(s, font, weight, size);
                (t.align, t.fit, t.line_height) = (align, fit, form.line);
                t
            };
            let slide = |dir, amount, at| Motion::new(Preset::Slide, 0.8).dir(dir).amount(amount).delay(at);
            match self.style {
                ListStyle::Numbers => {
                    let cy = y + form.tight * k / 2.0;
                    pen.id = id();
                    pen.text(word(&(i + 1).to_string(), &lf, form.lead.1, form.lead.2 * k, Align::Left, indent), accent, (x, cy), Motion::new(Preset::Fade, 0.6).delay(at + 0.1));
                    pen.id = id();
                    pen.text(word(&text, &tf, form.text.1, size, Align::Left, p.room), ink, (x + indent, cy + extra / 2.0), Motion::new(Preset::Reveal, 0.8).delay(at + 0.15));
                    pen.id = id();
                    let e = Motion::new(Preset::Wipe, 0.8).dir(Dir::Right).delay(at);
                    pen.shape("Séparation", ShapeKind::Rect, (p.cell, 4.0 * unit), ink.alpha((ink.a as f32 * 0.28) as u8), (x + p.cell / 2.0, y - air / 2.0), e);
                }
                ListStyle::Dots => {
                    let (cy, d) = (y + form.tight * k / 2.0, form.lead.2 * k);
                    pen.id = id();
                    pen.shape("Puce", ShapeKind::Ellipse, (d, d), accent, (x + d / 2.0, cy), Motion::new(Preset::Pop, 0.45).delay(at));
                    pen.id = id();
                    pen.text(word(&text, &tf, form.text.1, size, Align::Left, p.room), ink, (x + indent, cy + extra / 2.0), Motion::new(Preset::Reveal, 0.8).delay(at + 0.1));
                }
                ListStyle::Program => {
                    let cy = y + h / 2.0;
                    pen.id = id();
                    let l = pen.shape("Repère", ShapeKind::Ellipse, (34.0 * k, 34.0 * k), accent, (x, cy), Motion::new(Preset::Pop, 0.45).delay(at));
                    l.stroke = Some(Stroke { color: ink, width: 5.0 * k });
                    pen.id = id();
                    let e = Motion::new(Preset::Reveal, 0.6).dir(Dir::Up).delay(at + 0.05);
                    if !lead.is_empty() {
                        pen.text(word(&lead, &lf, form.lead.1, form.lead.2 * k, Align::Left, 0.0), ink, (x + 62.0 * k, cy), e);
                    }
                    pen.id = id();
                    pen.text(word(&text, &tf, form.text.1, size, Align::Left, p.room), ink_low, (x + indent, cy), slide(Dir::Left, 0.35, at + 0.12));
                }
                ListStyle::Words => {
                    let right = col == 1 && self.free > r.zone.0 * 0.15;
                    let (align, side) = if right { (Align::Right, x + p.cell) } else { (Align::Left, x) };
                    pen.id = id();
                    let e = Motion::new(Preset::Reveal, 1.1).by(Unit::Line, 0.35).delay(at + 0.15);
                    pen.text(word(&text, &tf, form.text.1, size, align, p.room), ink, (side, y + size * 0.95 + extra / 2.0), e);
                    pen.id = id();
                    let long = size * 0.9;
                    let e = Motion::new(Preset::Wipe, 0.8).dir(Dir::Right).delay(at);
                    pen.shape("Filet", ShapeKind::Rect, (long, 4.0 * unit), accent, (if right { side - long / 2.0 } else { side + long / 2.0 }, y), e);
                }
                ListStyle::Figures | ListStyle::Bars => {
                    let bars = self.style == ListStyle::Bars;
                    let (align, side) = if self.right { (Align::Right, x + p.cell) } else { (Align::Left, x) };
                    let big = form.lead.2 * k;
                    let mut t = word(&lead, &lf, form.lead.1, big, align, p.cell);
                    t.tally = Some(Tally { at, dur: 1.4 }).filter(|_| Tally::suits(&lead));
                    pen.id = id();
                    pen.text(t, ink, (side, y + big / 2.0), Motion::new(Preset::Fade, 0.6).delay(at));
                    pen.id = id();
                    let low = if bars { y + big * 1.22 + size * 0.7 + 20.0 * k } else { y + big * 1.32 };
                    let e = Motion::new(Preset::Slide, 0.85).by(Unit::Word, 0.5).dir(Dir::Up).amount(0.4).delay(at + 0.25);
                    pen.text(word(&text, &tf, form.text.1, size, align, p.room), ink_low, (side, low + extra / 2.0), e);
                    if bars {
                        let part = percent(&lead).unwrap_or(FULL[i % FULL.len()]);
                        for (name, c, part, late) in [("Fond de barre", ink.alpha((ink.a as f32 * 0.16) as u8), 1.0, 0.0), ("Barre", accent, part, 0.15)] {
                            let long = (p.cell * part).max(1.0);
                            pen.id = id();
                            let e = Motion::new(Preset::Wipe, 1.3).dir(if self.right { Dir::Left } else { Dir::Right }).delay(at + late);
                            let x = if self.right { side - long / 2.0 } else { side + long / 2.0 };
                            let l = pen.shape(name, ShapeKind::Rect, (long, 10.0 * unit), c, (x, y + big * 1.22), e);
                            if let Kind::Shape(s) = &mut l.kind {
                                s.radius = 5.0 * unit;
                            }
                        }
                    }
                }
            }
        }
        pen.made
    }

    /// Suit l'image quand son format change : `k` fois plus grande, son milieu passe de `from` à `to`.
    pub(crate) fn refit(&mut self, k: f32, from: Vec2, to: Vec2) {
        for (i, v) in self.zone.iter_mut().enumerate() {
            let (a, b) = if i % 2 == 0 { (from.x, to.x) } else { (from.y, to.y) };
            *v = (*v - a) * k + b;
        }
        (self.scale, self.pitch, self.free) = (self.scale * k, self.pitch * k, self.free * k);
    }

    pub(crate) fn sanitize(&mut self) {
        let sane = |v: f32, lo: f32, hi: f32, none: f32| if v.is_finite() { v.within(lo, hi) } else { none };
        self.items.truncate(MOST);
        self.zone = self.zone.map(|v| sane(v, -1e5, 1e5, 0.0));
        self.zone[2] = self.zone[2].max(self.zone[0] + 40.0);
        self.zone[3] = self.zone[3].max(self.zone[1] + 40.0);
        self.scale = sane(self.scale, 0.05, 20.0, 1.0);
        self.pitch = sane(self.pitch, 0.0, 1e4, 0.0);
        self.free = sane(self.free, 0.0, (self.zone[2] - self.zone[0]) * 0.9, 0.0);
        self.at = sane(self.at, 0.0, 600.0, 0.2);
        self.step = sane(self.step, 0.0, 60.0, 0.4);
        self.out = sane(self.out, 0.0, 10.0, 0.0);
    }
}

/// Part que dit un pourcentage : « 95 % ».
fn percent(s: &str) -> Option<f32> {
    let v: f32 = s.trim().strip_suffix('%')?.trim().replace(',', ".").parse().ok()?;
    Some((v / 100.0).within(0.0, 1.0))
}

/// Pose les calques d'une liste, l'un après l'autre.
struct Pen {
    long: f64,
    out: f32,
    shade: bool,
    unit: f32,
    away: f32,
    id: u64,
    made: Vec<Layer>,
}

impl Pen {
    fn put(&mut self, name: &str, kind: Kind, c: Color, (x, y): (f32, f32), mut e: Motion) -> &mut Layer {
        let mut l = Layer::new(self.id, name, kind, 0.0, self.long);
        (l.pos, l.fill, l.away) = (vec2(x, y).into(), Fill::solid(c), self.away);
        e.dur *= 1.3;
        l.enter = Some(e.smooth());
        if self.out > 0.0 {
            l.exit = Some(Motion::new(Preset::Fade, self.out).smooth());
        }
        self.made.push(l);
        self.made.last_mut().unwrap()
    }

    fn text(&mut self, t: TextProps, c: Color, at: (f32, f32), e: Motion) {
        let shade = self.shade.then(|| Shadow { color: Color::BLACK.alpha(115), offset: vec2(0.0, 3.0 * self.unit), blur: 20.0 * self.unit });
        let name = t.text.replace('\n', " ");
        self.put(&name, Kind::Text(t), c, at, e).shadow = shade;
    }

    fn shape(&mut self, name: &str, k: ShapeKind, (w, h): (f32, f32), c: Color, at: (f32, f32), e: Motion) -> &mut Layer {
        self.put(name, Kind::Shape(ShapeProps::new(k, w, h)), c, at, e)
    }
}

impl Block {
    /// Refait le contenu d'une liste, pour qu'elle dure au moins `len` secondes après `from`.
    pub(crate) fn relist(&mut self, frame: (f32, f32), away: f32, len: f64, next: &mut dyn FnMut() -> u64) {
        let long = self.long().max(self.from + len);
        if let Some(list) = &mut self.list {
            self.layers = list.lay(frame, away, long, next);
        }
    }
}

impl Layer {
    pub fn list(&self) -> Option<&List> {
        self.block()?.list.as_deref()
    }

    /// La ligne d'une liste la plus proche de ce point de l'image.
    pub fn list_row(&self, at: (f32, f32), t: f64) -> Option<usize> {
        let (b, list) = (self.block()?, self.list()?);
        let (o, k) = (self.pos.at(t), self.scale.at(t));
        let (x, y) = ((at.0 - o.x) / k.x.max(1e-3) + b.pivot.x, (at.1 - o.y) / k.y.max(1e-3) + b.pivot.y);
        let far = |i: &ListItem| {
            let mine = b.layers.iter().filter(|l| i.ids.contains(&l.id) && l.text().is_some());
            mine.map(|l| {
                let a = crate::scene::content_area(l, l.len());
                let away = |v: f32, lo: f32, hi: f32| (lo - v).max(v - hi).max(0.0);
                away(x, l.pos.v.x + a.x0, l.pos.v.x + a.x1).hypot(away(y, l.pos.v.y + a.y0, l.pos.v.y + a.y1))
            })
            .fold(f32::MAX, f32::min)
        };
        let all = list.items.iter().map(far).enumerate();
        all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    /// Un bloc qui contient cette liste, de `start` à `end`.
    pub fn of_list(id: u64, name: &str, list: List, away: f32, (start, end): (f64, f64), frame: (f32, f32), next: &mut dyn FnMut() -> u64) -> Layer {
        let [x0, y0, x1, y1] = list.zone;
        let pivot = vec2((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let deep = list.deep;
        let mut b = Block { layers: Vec::new(), from: 0.0, pivot, area: [x0 - pivot.x, y0 - pivot.y, x1 - pivot.x, y1 - pivot.y], list: Some(Box::new(list)) };
        b.relist(frame, away, end - start, next);
        let mut l = Layer::new(id, name, Kind::Block(b), start, end);
        l.pos = pivot.into();
        // Ses éléments ont chacun leur distance : c'est la leur qui compte.
        (l.away, l.still) = if deep { (0.0, true) } else { (away, false) };
        l
    }
}

impl Project {
    /// Change une liste, et refait sa mise en page. Une ligne ajoutée reçoit le même bruitage que les autres, et le
    /// film s'allonge s'il faut plus de temps pour la lire.
    pub fn set_list(&mut self, id: u64, mut list: List) {
        let frame = (self.width as f32, self.height as f32);
        let Some(l) = self.layer(id) else { return };
        let Some(old) = l.list() else { return };
        let (away, len, before) = (l.away, l.len(), old.need());
        let mut b = l.block().unwrap().clone();
        list.items.truncate(MOST);
        let fresh: Vec<usize> = (0..list.items.len()).filter(|i| list.items[*i].ids.is_empty()).collect();
        let model = old.items.iter().rev().find_map(|i| i.ids.first().copied());
        b.list = Some(Box::new(list));
        let mut next_id = self.next_id;
        b.relist(frame, away, len, &mut || {
            next_id += 1;
            next_id - 1
        });
        self.next_id = next_id;
        b.measure(self);
        let list = b.list.as_deref().unwrap();
        let more = list.need() - b.from - len.max(before - b.from);
        let new: Vec<u64> = fresh.iter().filter_map(|i| list.items.get(*i)?.ids.first().copied()).collect();
        if let Some(part) = self.part_of(id)
            && let Some(l) = self.part_mut(part).layer_mut(id)
        {
            l.kind = Kind::Block(b);
        }
        // Les bruitages des lignes qui restent n'ont pas bougé ; ceux des lignes retirées s'en vont avec elles.
        let like: Vec<crate::Sound> = self.sounds.iter().filter(|s| s.cue.is_some_and(|c| c.on == model.map(Hook::Enter))).cloned().collect();
        for (on, s) in new.iter().flat_map(|id| like.iter().map(move |s| (*id, s))) {
            let mut s = s.clone();
            s.id = self.new_id();
            s.cue.iter_mut().for_each(|c| c.on = Some(Hook::Enter(on)));
            self.sounds.push(s);
        }
        if more > 0.02 {
            self.lengthen(id, (more * 10.0).ceil() / 10.0);
        }
        self.place_cues();
    }

    /// Donne `by` secondes de plus à un calque, et à ceux de son modèle qui finissent avec lui. Ce qui vient après
    /// est repoussé d'autant ; si quelque chose passe par-dessus la fin, rien n'est décalé et l'on prend la place libre.
    fn lengthen(&mut self, id: u64, by: f64) {
        const NEAR: f64 = 0.03;
        let group = self.linked(id).to_vec();
        let Some(part) = self.part_of(id) else { return };
        let zero = self.scene_start(part);
        let layers = &self.part(part).layers;
        let Some(end) = layers.iter().find(|l| l.id == id).map(|l| l.end) else { return };
        let pass = |l: &Layer| matches!(l.kind, Kind::Pass(_));
        // Une vidéo ne dure pas plus que son fichier.
        let film = |l: &Layer| l.take().is_some_and(|t| !t.looped);
        let with: Vec<u64> = layers.iter().filter(|l| l.id == id || group.contains(&l.id) && (l.end - end).abs() < NEAR && !pass(l) && !film(l) && !l.locked).map(|l| l.id).collect();
        let crossed = layers.iter().any(|l| !with.contains(&l.id) && !pass(l) && l.start < end - NEAR && l.end > end + NEAR);
        let mut by = by;
        if crossed {
            let tracks: Vec<Option<u8>> = layers.iter().filter(|l| with.contains(&l.id)).map(|l| l.track).collect();
            let near = layers.iter().filter(|l| !with.contains(&l.id) && l.start >= end - NEAR && tracks.contains(&l.track)).map(|l| l.start - end);
            by = by.min(near.fold(f64::MAX, f64::min)).max(0.0);
        }
        if by < NEAR {
            return;
        }
        for l in &mut self.part_mut(part).layers {
            if with.contains(&l.id) {
                let old = l.len();
                l.stretch_to(end + by);
                l.late_keys(old, by);
                l.fit_block();
            } else if !crossed && if pass(l) { l.end >= end - NEAR } else { l.start >= end - NEAR } {
                (l.start, l.end) = (l.start + by, l.end + by);
            }
        }
        if crossed {
            return;
        }
        let end = end + zero;
        self.sounds.iter_mut().filter(|s| s.start >= end - NEAR).for_each(|s| s.start += by);
        for c in self.captions.iter_mut().flat_map(|c| &mut c.items).filter(|c| c.of.is_none() && c.from >= end - NEAR) {
            c.said.iter_mut().flatten().chain([&mut c.from, &mut c.to]).for_each(|v| *v += by);
        }
        self.fit_length();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::content_area;

    const STYLES: [ListStyle; 6] = [ListStyle::Numbers, ListStyle::Dots, ListStyle::Program, ListStyle::Words, ListStyle::Figures, ListStyle::Bars];
    /// L'image, et la place d'une liste dedans.
    const FRAMES: [((f32, f32), [f32; 4]); 3] = [
        ((1080.0, 1920.0), [110.0, 900.0, 970.0, 1500.0]),
        ((1920.0, 1080.0), [170.0, 300.0, 1750.0, 940.0]),
        ((1080.0, 1080.0), [95.0, 400.0, 985.0, 960.0]),
    ];

    fn list(style: ListStyle, zone: [f32; 4], texts: &[&str]) -> List {
        let lead = style.lead().map(|l| if l == "100" { "1 250" } else { "08 H 30" }).unwrap_or("");
        let items = texts.iter().map(|t| ListItem::new(lead, t)).collect();
        List { style, zone, items, free: if style == ListStyle::Words { 200.0 } else { 0.0 }, ..List::default() }
    }

    fn laid(l: &mut List, frame: (f32, f32)) -> Vec<Layer> {
        let mut n = 100;
        l.lay(frame, 0.0, 8.0, &mut || {
            n += 1;
            n
        })
    }

    /// Les boîtes des calques d'une ligne, dans l'image.
    fn boxes(l: &List, made: &[Layer], i: usize) -> Vec<[f32; 4]> {
        let mine = made.iter().filter(|m| l.items[i].ids.contains(&m.id) && m.text().is_some());
        mine.map(|m| {
            let a = content_area(m, 7.0);
            [a.x0 + m.pos.v.x, a.y0 + m.pos.v.y, a.x1 + m.pos.v.x, a.y1 + m.pos.v.y]
        })
        .collect()
    }

    fn film(l: List) -> (Project, u64) {
        let mut p = Project::fresh(Aspect::Wide);
        let id = p.new_id();
        let mut n = p.next_id;
        let block = Layer::of_list(id, "Liste", l, 0.0, (1.0, 7.0), (1920.0, 1080.0), &mut || {
            n += 1;
            n - 1
        });
        p.next_id = n;
        p.scenes[0].layers.push(block);
        p.fit_length();
        (p, id)
    }

    #[test]
    fn whatever_is_written_stays_in_place_and_nothing_touches() {
        let texts = ["Inscriptions", "Une phrase plus longue qui parle de la rentrée des étudiants", "Culte d'ouverture au temple", "Repas", "Visite du campus et des salles de cours"];
        for style in STYLES {
            for (frame, zone) in FRAMES {
                for n in 1..=8 {
                    let texts: Vec<&str> = (0..n).map(|i| texts[i % 5]).collect();
                    let mut l = list(style, zone, &texts);
                    let made = laid(&mut l, frame);
                    let all: Vec<Vec<[f32; 4]>> = (0..n).map(|i| boxes(&l, &made, i)).collect();
                    let what = format!("{style:?} {frame:?} {n}");
                    for b in all.iter().flatten() {
                        assert!(b[0] > zone[0] - 12.0 && b[2] < zone[2] + 12.0, "{what} : {b:?} en largeur");
                        assert!(b[1] > zone[1] - 25.0 && b[3] < zone[3] + 25.0, "{what} : {b:?} en hauteur");
                    }
                    for i in 0..n {
                        for j in i + 1..n {
                            for (a, b) in all[i].iter().flat_map(|a| all[j].iter().map(move |b| (a, b))) {
                                let apart = a[2] <= b[0] + 1.0 || b[2] <= a[0] + 1.0 || a[3] <= b[1] + 1.0 || b[3] <= a[1] + 1.0;
                                assert!(apart, "{what} : {i} touche {j}, {a:?} {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_line_has_the_same_size_and_a_short_list_keeps_its_own() {
        let sizes = |l: &mut List| -> Vec<f32> { laid(l, FRAMES[1].0).iter().filter_map(|m| m.text()).filter(|t| t.weight == 500).map(|t| t.size).collect() };
        let zone = FRAMES[1].1;
        let few = sizes(&mut list(ListStyle::Numbers, zone, &["Un", "Deux", "Trois"]));
        assert_eq!(few, [38.0; 3], "rien n'oblige à rétrécir");
        let many = sizes(&mut list(ListStyle::Numbers, [170.0, 300.0, 810.0, 640.0], &["Un texte assez long pour deux lignes"; 6]));
        assert!(many[0] < 38.0 && many.iter().all(|s| *s == many[0]), "{many:?}");
    }

    #[test]
    fn a_long_list_takes_two_columns_then_says_it_is_too_long() {
        let zone = [170.0, 300.0, 1750.0, 800.0];
        let mut l = list(ListStyle::Numbers, zone, &["Un point de la liste"; 12]);
        let made = laid(&mut l, FRAMES[1].0);
        let left = |i: usize| boxes(&l, &made, i)[0][0];
        assert!(left(11) > left(0) + 500.0, "la fin passe à droite");
        assert!((left(1) - left(0)).abs() < 10.0, "on lit d'abord la première colonne");
        assert!(!l.crowded);
        let mut l = list(ListStyle::Numbers, zone, &["Une phrase bien trop longue pour être répétée trente fois à l'écran"; 30]);
        laid(&mut l, FRAMES[1].0);
        assert!(l.crowded);
    }

    #[test]
    fn a_second_line_is_never_a_lonely_word() {
        let w = Words::of("Une phrase un peu trop longue pour tenir là", SANS, 500);
        let room = w.rows[0].iter().map(|x| x.1 + w.space).sum::<f32>() * 0.93;
        let rows = w.even(room);
        assert_eq!(rows.len(), 2);
        assert!(rows[1].split(' ').count() >= 3, "{rows:?}");
        assert_eq!(Words::of("Un\nDeux", SANS, 500).even(100.0), ["Un", "Deux"], "un retour à la ligne voulu reste");
    }

    #[test]
    fn key_words_leave_the_middle_to_the_person() {
        let mut l = list(ListStyle::Words, FRAMES[1].1, &["Une vocation", "Le service", "Une foi vivante", "La science"]);
        l.free = 700.0;
        let made = laid(&mut l, FRAMES[1].0);
        for i in 0..4 {
            let b = boxes(&l, &made, i)[0];
            assert!(if i % 2 == 0 { b[2] < 610.0 + 12.0 } else { b[0] > 1310.0 - 12.0 }, "{i} : {b:?}");
        }
    }

    #[test]
    fn rows_keep_their_layers_when_the_order_changes() {
        let (mut p, id) = film(list(ListStyle::Numbers, FRAMES[1].1, &["Un", "Deux", "Trois"]));
        let mut l = p.layer(id).unwrap().list().unwrap().clone();
        let (place, ids) = (p.layer(id).unwrap().pos.v, l.items[2].ids.clone());
        l.items.swap(0, 2);
        p.set_list(id, l);
        let b = p.layer(id).unwrap();
        assert_eq!(b.list().unwrap().items[0].ids, ids);
        assert_eq!(b.pos.v, place, "elle ne saute pas");
        let first = b.block().unwrap().layers.iter().find(|l| l.id == ids[1]).unwrap();
        assert_eq!(first.text().unwrap().text, "Trois");
    }

    #[test]
    fn a_new_line_sounds_like_the_others_and_a_removed_one_is_silent() {
        let (mut p, id) = film(list(ListStyle::Numbers, FRAMES[1].1, &["Un", "Deux"]));
        let hooks: Vec<u64> = p.layer(id).unwrap().list().unwrap().items.iter().map(|i| i.ids[0]).collect();
        for h in hooks {
            let (audio, hit) = crate::cue::ready(crate::sfx::Sfx::Page);
            let (sound, file) = (p.new_id(), p.keep_audio(audio.clone()));
            let mut s = crate::Sound::cue(sound, file, &audio, hit, 0.0);
            s.cue.as_mut().unwrap().on = Some(Hook::Enter(h));
            p.sounds.push(s);
        }
        p.place_cues();
        assert_eq!(p.sounds.len(), 2);
        let mut l = p.layer(id).unwrap().list().unwrap().clone();
        l.items.push(ListItem::new("", "Trois"));
        p.set_list(id, l.clone());
        assert_eq!(p.sounds.len(), 3);
        let last = p.sounds.iter().map(|s| s.start).fold(0.0, f64::max);
        let before = p.sounds[1].start;
        assert!(last > before, "le dernier bruitage vient après : {last} {before}");
        let mut l = p.layer(id).unwrap().list().unwrap().clone();
        l.items.remove(1);
        p.set_list(id, l);
        assert_eq!(p.sounds.len(), 2);
    }

    #[test]
    fn more_to_read_makes_the_film_longer_and_pushes_what_follows() {
        let (mut p, id) = film(list(ListStyle::Numbers, FRAMES[1].1, &["Un", "Deux", "Trois"]));
        let (bg, next) = (p.new_id(), p.new_id());
        let ground = |id, a, b| Layer::new(id, "Fond", Kind::Ground, a, b);
        p.scenes[0].layers.insert(0, ground(bg, 1.0, 7.0));
        p.scenes[0].layers.push(ground(next, 7.0, 9.0));
        p.link(&[bg, id]);
        let mut l = p.layer(id).unwrap().list().unwrap().clone();
        l.items.extend((0..9).map(|_| ListItem::new("", "Une ligne de plus, avec bien des mots à lire")));
        p.set_list(id, l.clone());
        let at = |p: &Project, id| p.layer(id).map(|l| (l.start, l.end)).unwrap();
        let end = at(&p, id).1;
        assert!(end > 8.0, "{end}");
        assert_eq!(at(&p, bg), (1.0, end));
        assert!((at(&p, next).0 - end).abs() < 1e-6 && (at(&p, next).1 - end - 2.0).abs() < 1e-6);
        assert!(p.layer(id).unwrap().block().unwrap().long() >= end - 1.0 - 1e-6);
        // Rien ne raccourcit quand on retire des lignes : on garde le rythme choisi.
        l.items.truncate(2);
        p.set_list(id, l);
        assert_eq!(at(&p, id).1, end);
    }

    #[test]
    fn in_every_model_what_comes_after_the_list_waits_for_it() {
        let models = crate::templates::ALL.iter().flat_map(|t| Aspect::ALL.map(|a| (t.name, a.0, (t.build)(a.0))));
        let mut seen = 0;
        for (name, a, film) in models.filter(|(_, _, p)| p.layers().any(|l| l.list().is_some())) {
            seen += 1;
            let mut p = Project::fresh(a);
            p.lay(film, 0.0, false);
            let id = p.layers().find(|l| l.list().is_some()).unwrap().id;
            let (old, end, long) = (p.clone(), p.layer(id).unwrap().end, p.duration());
            let mut l = p.layer(id).unwrap().list().unwrap().clone();
            assert!(!l.crowded, "{name} {a:?}");
            l.items.extend((0..7).map(|_| ListItem::new("12", "Une ligne de plus à lire")));
            p.set_list(id, l);
            let by = p.layer(id).unwrap().end - end;
            assert!(by > 0.5, "{name} {a:?} : {by}");
            assert!((p.duration() - long - by).abs() < 0.01, "{name} {a:?}");
            for (l, was) in p.layers().zip(old.layers()) {
                let (from, to) = (l.start - was.start, l.end - was.end);
                let before = was.end < end - 0.1;
                assert!((to - if before { 0.0 } else { by }).abs() < 0.01, "{name} {a:?} « {} » finit {to} plus tard", l.name);
                assert!(from.abs() < 0.01 || (from - by).abs() < 0.01, "{name} {a:?} « {} »", l.name);
            }
        }
        // Les cinq modèles à liste, et la vidéo de vœux complète.
        assert_eq!(seen, 18);
    }

    #[test]
    fn a_film_running_over_the_end_is_not_shifted() {
        let (mut p, id) = film(list(ListStyle::Numbers, FRAMES[1].1, &["Un"]));
        let over = p.new_id();
        p.scenes[0].layers.insert(0, Layer::new(over, "Fond", Kind::Ground, 0.0, 20.0));
        let mut l = p.layer(id).unwrap().list().unwrap().clone();
        l.items = (0..12).map(|_| ListItem::new("", "Une ligne de plus, avec bien des mots à lire")).collect();
        p.set_list(id, l);
        assert_eq!(p.layer(over).unwrap().end, 20.0);
        assert!(p.layer(id).unwrap().end > 8.0);
    }

    #[test]
    fn it_is_kept_in_the_file_and_follows_format_and_colours() {
        let (mut p, id) = film(list(ListStyle::Program, FRAMES[1].1, &["Un", "Deux"]));
        let q: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(q.layer(id).unwrap().list(), p.layer(id).unwrap().list());
        p.set_size(1080, 1920);
        let l = p.layer(id).unwrap().list().unwrap().clone();
        assert!(l.zone[0] > 0.0 && l.zone[2] < 1080.0, "{:?}", l.zone);
        let was = p.layer(id).unwrap().pos.v;
        p.set_list(id, l);
        let b = p.layer(id).unwrap();
        assert!((b.pos.v.x - was.x).abs() < 0.5);
        let inside = b.block().unwrap().layers.iter().filter(|l| l.text().is_some());
        inside.for_each(|l| assert!((-540.0..1620.0).contains(&l.pos.v.x)));
    }

    #[test]
    fn a_copy_has_its_own_lines() {
        let (p, id) = film(list(ListStyle::Program, FRAMES[1].1, &["Un", "Deux"]));
        let mut copy = p.layer(id).unwrap().clone();
        let mut n = 5000;
        copy.renumber(&mut || {
            n += 1;
            n
        });
        let b = copy.block().unwrap();
        let known: Vec<u64> = b.layers.iter().map(|l| l.id).collect();
        for id in copy.list().unwrap().items.iter().flat_map(|i| &i.ids) {
            assert!(known.contains(id), "{id} {known:?}");
        }
    }

    #[test]
    fn a_pasted_line_finds_its_place() {
        let read = |s: &str, style| ListItem::read(s, style).map(|i| (i.lead, i.text));
        let of = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        use ListStyle::*;
        assert_eq!(read("  • Prier davantage ", Numbers), of("", "Prier davantage"));
        assert_eq!(read("2) Manger autrement", Numbers), of("", "Manger autrement"));
        assert_eq!(read("2027 sera belle", Numbers), of("", "2027 sera belle"));
        assert_eq!(read("08 H 30 – Accueil", Program), of("08 H 30", "Accueil"));
        assert_eq!(read("8h30 : Accueil des familles", Program), of("8h30", "Accueil des familles"));
        assert_eq!(read("14:00 Conférence", Program), of("14:00", "Conférence"));
        assert_eq!(read("9 h Hymne", Program), of("9 h", "Hymne"));
        assert_eq!(read("12 heures de prière", Program), of("", "12 heures de prière"));
        assert_eq!(read("Repas", Program), of("", "Repas"));
        assert_eq!(read("1 200 étudiants inscrits", Bars), of("1 200", "étudiants inscrits"));
        assert_eq!(read("95 % de réussite", Figures), of("95 %", "de réussite"));
        assert_eq!(read("   ", Bars), None);
        assert_eq!(read("-", Numbers), None);
    }

    #[test]
    fn any_style_can_become_another() {
        for a in STYLES {
            for b in STYLES {
                let (mut p, id) = film(list(a, FRAMES[1].1, &["Un", "Deux", "Trois"]));
                let mut l = p.layer(id).unwrap().list().unwrap().clone();
                l.restyle(b, 1080.0);
                p.set_list(id, l);
                let mut ids: Vec<u64> = p.layer(id).unwrap().block().unwrap().layers.iter().map(|l| l.id).collect();
                let n = ids.len();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), n, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_click_finds_the_line_under_it() {
        let (p, id) = film(list(ListStyle::Numbers, FRAMES[1].1, &["Un", "Deux", "Trois"]));
        let l = p.layer(id).unwrap();
        for i in 0..3 {
            let at = l.block().unwrap().layers.iter().find(|m| m.id == l.list().unwrap().items[i].ids[1]).unwrap().pos.v;
            assert_eq!(l.list_row((at.x + 30.0, at.y), 3.0), Some(i));
        }
    }

    #[test]
    fn a_bar_says_its_percentage() {
        assert_eq!(percent("95 %"), Some(0.95));
        assert_eq!(percent("97,5%"), Some(0.975));
        assert_eq!(percent("1 250"), None);
    }

    #[test]
    fn nothing_written_is_not_a_problem() {
        for style in STYLES {
            for texts in [&[][..], &[""], &["", "Un", ""]] {
                let mut l = list(style, [0.0, 0.0, 0.0, 0.0], texts);
                l.scale = f32::NAN;
                laid(&mut l, FRAMES[0].0);
            }
        }
    }
}
