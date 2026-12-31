//! Polices et mise en page du texte. Chaque lettre devient un tracé, rangé par mot et par ligne,
//! pour pouvoir être animé séparément.

use crate::geom::Box2;
use crate::model::{Align, TextProps};
use crate::presets::Unit;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{Path, PathBuilder, Transform};

const EMBEDDED: &[&[u8]] = &[
    include_bytes!("../assets/fonts/InterTight_300Light.ttf"),
    include_bytes!("../assets/fonts/InterTight_500Medium.ttf"),
    include_bytes!("../assets/fonts/InterTight_600SemiBold.ttf"),
    include_bytes!("../assets/fonts/InterTight_700Bold.ttf"),
    include_bytes!("../assets/fonts/InterTight_900Black.ttf"),
    include_bytes!("../assets/fonts/Inter_400Regular.ttf"),
    include_bytes!("../assets/fonts/Inter_600SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter_800ExtraBold.ttf"),
    include_bytes!("../assets/fonts/Montserrat_500Medium.ttf"),
    include_bytes!("../assets/fonts/Montserrat_700Bold.ttf"),
    include_bytes!("../assets/fonts/Montserrat_900Black.ttf"),
    include_bytes!("../assets/fonts/Poppins_400Regular.ttf"),
    include_bytes!("../assets/fonts/Poppins_600SemiBold.ttf"),
    include_bytes!("../assets/fonts/Poppins_800ExtraBold.ttf"),
    include_bytes!("../assets/fonts/BebasNeue_400Regular.ttf"),
    include_bytes!("../assets/fonts/Anton_400Regular.ttf"),
    include_bytes!("../assets/fonts/Oswald_500Medium.ttf"),
    include_bytes!("../assets/fonts/Oswald_700Bold.ttf"),
    include_bytes!("../assets/fonts/BarlowCondensed_500Medium.ttf"),
    include_bytes!("../assets/fonts/BarlowCondensed_700Bold.ttf"),
    include_bytes!("../assets/fonts/BarlowCondensed_900Black.ttf"),
    include_bytes!("../assets/fonts/PlayfairDisplay_700Bold.ttf"),
    include_bytes!("../assets/fonts/SpaceMono_400Regular.ttf"),
    include_bytes!("../assets/fonts/SpaceMono_700Bold.ttf"),
    include_bytes!("../assets/fonts/Caveat_700Bold.ttf"),
    include_bytes!("../assets/fonts/Cinzel_700Bold.ttf"),
    include_bytes!("../assets/fonts/ZillaSlab_700Bold.ttf"),
    include_bytes!("../assets/fonts/ArchivoExpanded_500Medium.ttf"),
    include_bytes!("../assets/fonts/ArchivoExpanded_900Black.ttf"),
    include_bytes!("../assets/fonts/Allura_400Regular.ttf"),
];

pub const DEFAULT_FONT: &str = "Inter Tight";

/// Police de l'interface, partagée avec le moteur.
pub fn ui_font() -> &'static [u8] {
    include_bytes!("../assets/fonts/Inter_400Regular.ttf")
}
pub fn ui_font_bold() -> &'static [u8] {
    include_bytes!("../assets/fonts/Inter_600SemiBold.ttf")
}

pub struct Family {
    pub name: String,
    pub weights: Vec<u16>,
    pub embedded: bool,
}

pub struct Fonts {
    db: fontdb::Database,
    pub families: Vec<Family>,
    data: Mutex<HashMap<fontdb::ID, Arc<(Vec<u8>, u32)>>>,
}

/// Polices intégrées puis polices de l'ordinateur, chargées une seule fois.
pub fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let mut db = fontdb::Database::new();
        for f in EMBEDDED {
            db.load_font_data(f.to_vec());
        }
        let own = db.len();
        // Les tests ne doivent pas dépendre des polices de la machine.
        if !cfg!(test) {
            db.load_system_fonts();
        }
        let mut fams: Vec<Family> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (i, f) in db.faces().enumerate() {
            let Some((name, _)) = f.families.first() else { continue };
            if name.starts_with('.') || name.starts_with('@') {
                continue;
            }
            let k = *index.entry(name.clone()).or_insert_with(|| {
                fams.push(Family { name: name.clone(), weights: vec![], embedded: i < own });
                fams.len() - 1
            });
            if !fams[k].weights.contains(&f.weight.0) {
                fams[k].weights.push(f.weight.0);
            }
        }
        for f in &mut fams {
            f.weights.sort();
        }
        fams.sort_by(|a, b| {
            b.embedded.cmp(&a.embedded).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Fonts { db, families: fams, data: Mutex::default() }
    })
}

impl Fonts {
    fn query(&self, family: &str, weight: u16, italic: bool) -> Option<fontdb::ID> {
        self.db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
        })
    }

    fn bytes(&self, id: fontdb::ID) -> Option<Arc<(Vec<u8>, u32)>> {
        let mut m = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = m.get(&id) {
            return Some(d.clone());
        }
        let d = Arc::new(self.db.with_face_data(id, |d, i| (d.to_vec(), i))?);
        m.insert(id, d.clone());
        Some(d)
    }

    pub fn has(&self, family: &str) -> bool {
        self.families.iter().any(|f| f.name == family)
    }
}

/// Un élément animable : une lettre, un mot, une ligne ou le texte entier.
#[derive(Clone, Debug)]
pub struct Piece {
    pub path: Arc<Path>,
    /// Boîte d'avance (pas l'encre) : le centre reste stable d'une lettre à l'autre.
    pub area: Box2,
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Layout {
    pub letters: Vec<Piece>,
    pub words: Vec<Piece>,
    pub lines: Vec<Piece>,
    pub whole: Vec<Piece>,
    /// Cadres de dévoilement, un par ligne.
    pub frames: Vec<Box2>,
    pub area: Option<Box2>,
}

impl Layout {
    pub fn pieces(&self, u: Unit) -> &[Piece] {
        match u {
            Unit::Whole => &self.whole,
            Unit::Line => &self.lines,
            Unit::Word => &self.words,
            Unit::Letter => &self.letters,
        }
    }
}

struct Outline {
    b: PathBuilder,
}

impl rustybuzz::ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.b.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.b.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.b.close();
    }
}

/// Vrai si l'espace qui sépare `before` de `after` ne sépare pas deux mots : « chance ! », « GO ».
fn glued(before: &str, after: &str) -> bool {
    let token = |s: Option<&str>, marks: &str| s.is_some_and(|s| s.chars().all(|c| marks.contains(c)));
    token(after.split_whitespace().next(), "!?;:.,…»”’)]%€—–-/·|") || token(before.split_whitespace().next_back(), "«“‘([¿¡")
}

/// Les mots d'un texte, chacun avec sa ponctuation. La mise en page les découpe de la même façon.
pub fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for row in text.split('\n') {
        let mut from = 0;
        for (i, c) in row.char_indices().chain([(row.len(), ' ')]) {
            if c.is_whitespace() && !(i < row.len() && glued(&row[..i], &row[i..])) {
                let word = row[from..i].trim();
                if !word.is_empty() {
                    out.push(word);
                }
                from = i;
            }
        }
    }
    out
}

struct Glyph {
    path: Option<Path>,
    x: f32,
    w: f32,
    space: bool,
}

/// Mise en page sans cache. L'origine est l'ancre du calque : bord gauche, centre ou bord
/// droit selon l'alignement, au milieu en hauteur.
pub fn layout(p: &TextProps) -> Layout {
    let l = layout_at(p);
    let w = l.area.map_or(0.0, |a| a.w());
    if p.fit > 0.0 && p.ticker == 0.0 && w > p.fit {
        return layout_at(&TextProps { size: p.size * p.fit / w, ..p.clone() });
    }
    l
}

fn layout_at(p: &TextProps) -> Layout {
    let f = fonts();
    let chain = |weight: u16| -> Vec<Arc<(Vec<u8>, u32)>> {
        let wanted = [
            (p.font.as_str(), weight),
            (DEFAULT_FONT, weight),
            ("Segoe UI Symbol", 400),
            ("Segoe UI", 400),
            ("Arial", 400),
            ("DejaVu Sans", 400),
        ];
        wanted.iter().filter_map(|(name, w)| f.query(name, *w, p.italic).and_then(|id| f.bytes(id))).collect()
    };
    let text = if p.caps { p.text.to_uppercase() } else { p.text.clone() };
    let rows: Vec<&str> = text.split('\n').collect();
    let punch = p.punch.filter(|_| rows.len() > 1);
    let (files, strong) = (chain(p.weight), punch.map_or(Vec::new(), |q| chain(q.weight)));
    let faces: Vec<rustybuzz::Face> = files.iter().filter_map(|d| rustybuzz::Face::from_slice(&d.0, d.1)).collect();
    let bold: Vec<rustybuzz::Face> = strong.iter().filter_map(|d| rustybuzz::Face::from_slice(&d.0, d.1)).collect();
    let mut out = Layout::default();
    if faces.is_empty() {
        return out;
    }
    // Police et taille de chaque ligne.
    let style = |li: usize| match punch {
        Some(q) if li + 1 == rows.len() && !bold.is_empty() => (&bold, p.size * q.scale),
        _ => (&faces, p.size),
    };
    let height = |li: usize| style(li).1 * p.line_height;
    let mut top = -(0..rows.len()).map(height).sum::<f32>() / 2.0;

    let mut all = PathBuilder::new();
    let mut area = Box2::EMPTY;
    for (li, row) in rows.iter().enumerate() {
        let (faces, em) = style(li);
        let gap = p.tracking / 1000.0 * em;
        let main = &faces[0];
        let cap = main.capital_height().filter(|c| *c > 0).map_or(0.7, |c| c as f32 / main.units_per_em() as f32) * em;
        // Les capitales sont centrées dans la hauteur de ligne, quelle que soit la police.
        let base = top + height(li) / 2.0 + cap / 2.0;
        top += height(li);
        let mut x = 0.0;
        let mut glyphs: Vec<Glyph> = Vec::new();
        for (fi, run) in split_runs(row, faces) {
            shape_run(&faces[fi], row, run, em, gap, &mut x, &mut glyphs);
        }
        let width = if glyphs.is_empty() { 0.0 } else { x - gap };
        let x0 = match p.align {
            Align::Left => 0.0,
            Align::Center => -width / 2.0,
            Align::Right => -width,
        };
        let (y0, y1) = (base - em * 1.02, base + em * 0.28);
        let place = Transform::from_translate(x0, base);
        let mut line_b = PathBuilder::new();
        let mut word_b = PathBuilder::new();
        let mut word_x: Option<(f32, f32)> = None;
        let mut end_word = |b: &mut PathBuilder, wx: &mut Option<(f32, f32)>| {
            let done = std::mem::replace(b, PathBuilder::new());
            if let (Some((a, c)), Some(path)) = (wx.take(), done.finish()) {
                let area = Box2::new(x0 + a, base - cap, x0 + c, base);
                out.words.push(Piece { path: Arc::new(path), area, line: li });
            }
        };
        for g in &glyphs {
            if g.space {
                end_word(&mut word_b, &mut word_x);
                continue;
            }
            let wx = word_x.get_or_insert((g.x, g.x + g.w));
            wx.1 = g.x + g.w;
            if let Some(path) = g.path.clone().and_then(|q| q.transform(place)) {
                line_b.push_path(&path);
                word_b.push_path(&path);
                all.push_path(&path);
                let area = Box2::new(x0 + g.x, base - cap, x0 + g.x + g.w, base);
                out.letters.push(Piece { path: Arc::new(path), area, line: li });
            }
        }
        end_word(&mut word_b, &mut word_x);
        let line_area = Box2::new(x0, base - cap, x0 + width, base);
        out.frames.push(Box2::new(x0 - em * 0.15, y0, x0 + width + em * 0.15, y1));
        if let Some(path) = line_b.finish() {
            out.lines.push(Piece { path: Arc::new(path), area: line_area, line: li });
        }
        area = area.union(&Box2::new(x0, base - cap - em * 0.12, x0 + width, base + em * 0.12));
    }
    if let Some(path) = all.finish() {
        out.whole.push(Piece { path: Arc::new(path), area, line: 0 });
    }
    out.area = Some(area);
    out
}

/// Découpe une ligne selon la première police qui connaît chaque caractère.
fn split_runs<'a>(row: &'a str, faces: &[rustybuzz::Face]) -> Vec<(usize, &'a str)> {
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (i, c) in row.char_indices() {
        let known = faces.iter().position(|f| f.glyph_index(c).is_some());
        // Un caractère invisible (accent combinant, espace…) reste avec son voisin.
        let joins = c.is_whitespace() || ('\u{300}'..='\u{36f}').contains(&c);
        let fi = match runs.last() {
            Some(r) if joins => r.0,
            _ => known.unwrap_or(0),
        };
        let end = i + c.len_utf8();
        match runs.last_mut() {
            Some(r) if r.0 == fi => r.2 = end,
            _ => runs.push((fi, i, end)),
        }
    }
    runs.into_iter().map(|(f, a, b)| (f, &row[a..b])).collect()
}

fn shape_run(
    face: &rustybuzz::Face,
    row: &str,
    run: &str,
    em: f32,
    gap: f32,
    x: &mut f32,
    out: &mut Vec<Glyph>,
) {
    let k = em / face.units_per_em() as f32;
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(run);
    let shaped = rustybuzz::shape(face, &[], buf);
    let mut last_cluster = None;
    for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let mut o = Outline { b: PathBuilder::new() };
        face.outline_glyph(rustybuzz::ttf_parser::GlyphId(info.glyph_id as u16), &mut o);
        let gx = *x + pos.x_offset as f32 * k;
        let gy = -pos.y_offset as f32 * k;
        let path =
            o.b.finish().and_then(|p| p.transform(Transform::from_row(k, 0.0, 0.0, -k, gx, gy)));
        let w = pos.x_advance as f32 * k;
        // Place dans la ligne entière : le mot voisin peut être dans une autre police.
        let i = run.as_ptr() as usize - row.as_ptr() as usize + info.cluster as usize;
        let space = row[i..].chars().next().is_some_and(char::is_whitespace) && !glued(&row[..i], &row[i..]);
        if last_cluster == Some(info.cluster) {
            // Plusieurs tracés pour une même lettre (accent séparé) : on les garde ensemble.
            let g = out.last_mut().unwrap();
            let mut b = PathBuilder::new();
            for p in g.path.iter().chain(path.iter()) {
                b.push_path(p);
            }
            g.path = b.finish();
            g.w += w;
            *x += w;
        } else {
            out.push(Glyph { path, x: *x, w, space });
            *x += w + gap;
        }
        last_cluster = Some(info.cluster);
    }
}

/// Le texte change rarement d'une image à l'autre : on garde les mises en page récentes.
pub struct LayoutCache(Mutex<BTreeMap<String, (u64, Arc<Layout>)>>);

pub static LAYOUTS: LayoutCache = LayoutCache(Mutex::new(BTreeMap::new()));

impl LayoutCache {
    pub fn get(&self, p: &TextProps) -> Arc<Layout> {
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{:?}|{}",
            p.font, p.weight, p.italic, p.size, p.tracking, p.line_height, p.align, p.caps, p.fit,
            p.ticker != 0.0, p.punch, p.text
        );
        {
            let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let stamp = m.values().map(|v| v.0).max().unwrap_or(0) + 1;
            if let Some(e) = m.get_mut(&key) {
                e.0 = stamp;
                return e.1.clone();
            }
        }
        let l = Arc::new(layout(p));
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = m.values().map(|v| v.0).max().unwrap_or(0) + 1;
        if m.len() > 200 {
            let old = m.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone()).unwrap();
            m.remove(&old);
        }
        m.insert(key, (stamp, l.clone()));
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Punch;

    fn props(s: &str) -> TextProps {
        TextProps::new(s, "Inter Tight", 700, 100.0)
    }

    #[test]
    fn all_embedded_fonts_load() {
        let names: Vec<_> =
            fonts().families.iter().filter(|f| f.embedded).map(|f| f.name.as_str()).collect();
        for n in ["Inter Tight", "Inter", "Montserrat", "Poppins", "Bebas Neue", "Anton", "Oswald"] {
            assert!(names.contains(&n), "{n} manque dans {names:?}");
        }
    }

    #[test]
    fn splits_into_letters_words_and_lines() {
        let l = layout(&props("Le grand\njour"));
        assert_eq!(l.letters.len(), 11);
        assert_eq!(l.words.len(), 3);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.words[2].line, 1);
    }

    #[test]
    fn accented_letters_stay_in_one_piece() {
        assert_eq!(layout(&props("Été")).letters.len(), 3);
        // Même chose quand l'accent est un caractère séparé.
        assert_eq!(layout(&props("e\u{301}te\u{301}")).letters.len(), 3);
    }

    #[test]
    fn alignment_places_the_anchor() {
        let mut p = props("Bonjour");
        p.align = Align::Left;
        assert!(layout(&p).area.unwrap().x0.abs() < 0.01);
        p.align = Align::Right;
        assert!(layout(&p).area.unwrap().x1.abs() < 0.01);
        p.align = Align::Center;
        let a = layout(&p).area.unwrap();
        assert!((a.x0 + a.x1).abs() < 0.01);
    }

    #[test]
    fn negative_tracking_tightens() {
        let mut p = props("Bonjour");
        let wide = layout(&p).area.unwrap().w();
        p.tracking = -50.0;
        assert!(layout(&p).area.unwrap().w() < wide - 20.0);
    }

    #[test]
    fn long_text_shrinks_to_the_allowed_width_and_short_text_is_untouched() {
        let mut p = props("Une très longue phrase");
        let short = layout(&props("Un")).area.unwrap().w();
        p.fit = 300.0;
        assert!((layout(&p).area.unwrap().w() - 300.0).abs() < 1.0);
        p.text = "Un".into();
        assert_eq!(layout(&p).area.unwrap().w(), short);
    }

    #[test]
    fn a_punched_last_line_is_bigger_and_the_others_do_not_change() {
        let mut p = props("tout commence\npetit");
        let before = layout(&p);
        p.punch = Some(Punch { scale: 1.6, weight: 900 });
        let l = layout(&p);
        let h = |l: &Layout, i: usize| l.lines[i].area.h();
        assert!((h(&l, 1) / h(&before, 1) - 1.6).abs() < 0.02, "{}", h(&l, 1));
        assert_eq!((h(&l, 0), l.lines[0].area.w()), (h(&before, 0), before.lines[0].area.w()));
        // Plus grande, elle reste sous la précédente, et le bloc garde son milieu.
        assert!(l.lines[1].area.y0 > l.lines[0].area.y1);
        let a = l.area.unwrap();
        assert!((a.y0 + a.y1).abs() < 30.0, "{a:?}");
        // Une seule ligne n'a pas de dernière ligne à grandir.
        p.text = "petit".into();
        assert_eq!(layout(&p).area, layout(&props("petit")).area);
    }

    #[test]
    fn a_punctuation_mark_belongs_to_its_word() {
        for (s, n) in [("Et la chance !", 3), ("Commente « GO »", 2), ("oui — non", 2), ("toi & moi", 3), (" un  mot ", 2), ("!", 1), ("", 0)] {
            assert_eq!(words(s).len(), n, "{s} {:?}", words(s));
            assert_eq!(layout(&props(s)).words.len(), n, "{s}");
        }
        assert_eq!(words("Vraiment ?\nOui !"), ["Vraiment ?", "Oui !"]);
    }

    #[test]
    fn unknown_font_and_empty_text_do_not_crash() {
        let mut p = props("Salut");
        p.font = "Police inconnue".into();
        assert_eq!(layout(&p).letters.len(), 5);
        assert!(layout(&props("")).letters.is_empty());
        assert!(layout(&props("\n \n")).letters.is_empty());
    }

    #[test]
    fn symbols_missing_from_the_main_font_fall_back() {
        let mut p = props("A→B");
        p.font = "Anton".into();
        assert_eq!(layout(&p).letters.len(), 3);
    }
}
