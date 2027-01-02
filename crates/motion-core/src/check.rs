//! Vérifier avant de publier : ce qu'on regrette d'habitude une fois la vidéo en ligne. Un texte resté du modèle,
//! trop petit, trop vite parti ou caché par les boutons des réseaux, un son trop fort, une image floue.
//!
//! On ne signale que ce dont on est sûr : une liste trop longue ne serait plus lue. Les seuils sont réglés pour
//! qu'aucun modèle bien rempli ne dise rien.

use crate::audio::{Mix, RATE, to_i16};
use crate::cut::{luma, reduce};
use crate::geom::Box2;
use crate::model::*;
use crate::render::{Options, Quality, render};
use crate::scene::{self, View};
use crate::studio::{loudness, lufs, weigh};
use crate::text;
use crate::{Anim, Within};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use tiny_skia::Pixmap;

/// Ce qui ne va pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fault {
    /// Un texte du modèle, jamais remplacé.
    Leftover,
    /// Une photo d'exemple.
    Example,
    Lost,
    Black,
    Cropped,
    Hidden,
    /// Des sous-titres sur un visage.
    Face,
    Faint,
    Small,
    Short,
    Spelling,
    Blurry,
    Stretched,
    Loud,
    Quiet,
    Covered,
    Chopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Family {
    Texts,
    Pictures,
    Sound,
}

impl Family {
    pub const ALL: [(Family, &'static str); 3] = [(Family::Texts, "Textes"), (Family::Pictures, "Images"), (Family::Sound, "Son")];
}

impl Fault {
    pub fn family(self) -> Family {
        use Fault::*;
        match self {
            Leftover | Cropped | Hidden | Face | Faint | Small | Short | Spelling => Family::Texts,
            Example | Lost | Black | Blurry | Stretched => Family::Pictures,
            Loud | Quiet | Covered | Chopped => Family::Sound,
        }
    }

    /// Vrai si la vidéo ne devrait pas partir ainsi. Le reste est peut-être voulu.
    pub fn is_grave(self) -> bool {
        use Fault::*;
        matches!(self, Leftover | Lost | Black | Cropped | Loud | Covered)
    }
}

/// Une correction sans surprise. Celles qui demandent un choix sont laissées à la personne.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// Déplace un calque, après l'avoir réduit autour de lui-même.
    /// Un mot mal écrit, partout où il l'est ainsi.
    Word { from: String, to: String },
    Shift { id: u64, by: Vec2, scale: f32 },
    Grow { id: u64, scale: f32 },
    Until { id: u64, end: f64 },
    Fine { ids: Vec<u64> },
    /// Tous les volumes, d'un même facteur.
    Gain(f32),
    Under { ids: Vec<u64> },
    Fade { ids: Vec<u64> },
    /// Les sous-titres évitent les visages.
    Dodge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remark {
    pub fault: Fault,
    /// Instant où cela se voit, ou s'entend.
    pub at: f64,
    /// Calque ou son concerné, tel qu'on le choisit dans la timeline.
    pub on: Option<u64>,
    pub text: String,
    pub fix: Option<Fix>,
    /// Ce qui la reconnaît d'une fois à l'autre, pour ne plus la montrer quand on l'ignore.
    pub key: String,
}

/// Où en est la vérification, de 0 à 1000.
#[derive(Default)]
pub struct Pace {
    pub done: AtomicU32,
    pub cancel: AtomicBool,
}

impl Pace {
    /// Part déjà faite, de 0 à 1.
    pub fn part(&self) -> f32 {
        self.done.load(Relaxed) as f32 / 1000.0
    }

    fn at(&self, part: f32) -> bool {
        self.done.store((part * 1000.0) as u32, Relaxed);
        !self.cancel.load(Relaxed)
    }
}

/// Volume visé par les réseaux et YouTube.
const AIM: f32 = -14.0;
/// Netteté donnée par « Agrandir en qualité ».
const FINE: f32 = 0.5;

/// Tout ce qui mérite d'être vu avant de publier, du début à la fin du film. Rien si on l'a arrêtée.
pub fn check(p: &Project, pace: &Pace) -> Option<Vec<Remark>> {
    let p = p.clone().unrolled();
    let mut out = Vec::new();
    leftovers(&p, &mut out);
    examples(&p, &mut out);
    spelling(&p, &mut out);
    lost(&p, &mut out);
    pace.at(0.02).then_some(())?;
    texts(&p, pace, &mut out)?;
    pictures(&p, pace, &mut out)?;
    faces(&p, pace, &mut out)?;
    black(&p, &mut out);
    pace.at(0.8).then_some(())?;
    sound(&p, &mut out);
    out.retain(|r| !p.waived.contains(&r.key));
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.fault.cmp(&b.fault)));
    pace.at(1.0).then_some(out)
}

// ---------------------------------------------------------------- restes du modèle

/// Tout ce qu'un calque écrit à l'écran.
fn written(l: &Layer) -> Vec<&str> {
    let all = match &l.kind {
        Kind::Text(t) => vec![t.text.as_str(), t.next.as_ref().map_or("", |n| &n.text)],
        Kind::Label(k) => vec![k.title.as_str(), &k.note],
        Kind::Banner(b) => vec![b.tag.as_str(), &b.name, &b.role],
        _ => vec![],
    };
    all.into_iter().filter(|s| s.chars().any(char::is_alphanumeric)).collect()
}

/// Sans majuscules, accents ni retours à la ligne.
fn plain(s: &str) -> String {
    let one = |c: char| match c {
        'à' | 'â' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' => 'o',
        'ù' | 'û' => 'u',
        'ç' => 'c',
        '’' => '\'',
        c => c,
    };
    s.to_lowercase().chars().map(one).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Vrai pour un texte qui attend encore d'être écrit. Il faut qu'il ne puisse rien vouloir dire dans une vraie vidéo :
/// « Bienvenue » vient d'un modèle, mais se garde très bien.
pub fn is_blank(s: &str) -> bool {
    const WHOLE: [&str; 16] = [
        "00", "mois", "prenom", "nom", "filiere", "ton titre", "ton texte", "ton nom", "lieu", "lieu, date", "la premiere", "la deuxieme", "la troisieme", "une autre etape",
        "organisation", "ta liste",
    ];
    const PARTS: [&str; 34] = [
        "00 mois", "00 h 00", "00h00", "19xx", "20xx", "prenom nom", "lieu de l'evenement", "nom de l'evenement", "nom de l'auteur", "lieu de la soiree",
        "ecris ici", "ecris ton", "ecris ta", "a ecrire ici", "explique-la ici", "explique ton idee", "raconte ici", "raconte la suite ici", "une promesse, en une ligne",
        "chiffre cle", "le titre de l'information", "le titre de ton", "le titre du sujet", "le titre du chapitre", "une phrase qui explique", "deuxieme information",
        "troisieme information", "fonction ou domaine", "ta filiere, promotion", "source de l'information", "ton histoire en une phrase", "ton nom ici", "@toncompte", "ton message",
    ];
    let s = plain(s);
    let numbered = s.strip_prefix("filiere ").is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    WHOLE.contains(&s.as_str()) || numbered || PARTS.iter().any(|k| s.contains(k))
}

/// Le texte, en une ligne et pas trop long.
fn quote(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let short = if s.chars().count() > 38 { s.chars().take(36).collect::<String>().trim_end().to_string() + "…" } else { s };
    let bare = short.trim_matches(|c: char| "«»“”".contains(c) || c.is_whitespace());
    format!("« {bare} »")
}

/// Le calque de la timeline qui contient `id`.
fn host(p: &Project, id: u64) -> Option<u64> {
    let holds = |l: &&Layer| {
        let mut all = Vec::new();
        l.deep(&mut all);
        all.iter().any(|l| l.id == id)
    };
    p.layers().find(holds).map(|l| l.id)
}

/// Ce qu'on voit d'un calque remis à plat : de quand à quand. Rien s'il ne se voit jamais.
fn span(p: &Project, l: &Layer) -> Option<(f64, f64)> {
    let (a, b) = l.held.map_or((l.start, l.end), |h| (l.start.max(h.from), l.end.min(h.to)));
    let (a, b) = (a.max(0.0), b.min(p.duration()));
    (l.visible && b - a > 0.02).then_some((a, b))
}

fn leftovers(p: &Project, out: &mut Vec<Remark>) {
    let mut met = BTreeSet::new();
    for l in &p.flat().scenes[0].layers {
        let Some((a, b)) = span(p, l) else { continue };
        for s in written(l).into_iter().filter(|s| is_blank(s)) {
            // Le même texte répété dans le film ne se dit qu'une fois.
            if met.insert(plain(s)) {
                let at = l.rest_time().within(a, (b - 0.04).max(a));
                let key = format!("reste {}", plain(s));
                out.push(Remark { fault: Fault::Leftover, at, on: host(p, l.id), text: format!("{} est resté du modèle", quote(s)), fix: None, key });
            }
        }
    }
}

fn spelling(p: &Project, out: &mut Vec<Remark>) {
    let flat = p.flat();
    let mut said: Vec<(f64, u64, String)> = Vec::new();
    for l in &flat.scenes[0].layers {
        let Some((a, b)) = span(p, l) else { continue };
        let at = l.rest_time().within(a, (b - 0.04).max(a));
        said.extend(written(l).into_iter().filter(|s| !is_blank(s)).map(|s| (at, host(p, l.id).unwrap_or(l.id), s.to_string())));
    }
    said.extend(p.subtitles().into_iter().map(|s| ((s.start + s.end) / 2.0, s.id, s.text)));
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut met = BTreeSet::new();
    for (at, id, text) in said {
        for slip in crate::spell::check(&text) {
            if !met.insert(slip.word.clone()) {
                continue;
            }
            let text = match slip.ideas.first() {
                Some(i) => format!("« {} » : tu voulais écrire « {i} » ?", slip.word),
                None => format!("« {} » : ce mot est-il bien écrit ?", slip.word),
            };
            let fix = slip.ideas.first().map(|i| Fix::Word { from: slip.word.clone(), to: i.clone() });
            out.push(Remark { fault: Fault::Spelling, at, on: Some(id), text, fix, key: format!("mot {}", slip.word) });
        }
    }
}

fn examples(p: &Project, out: &mut Vec<Remark>) {
    let mut found: Vec<(f64, u64, &str)> = Vec::new();
    let flat = p.flat();
    for l in &flat.scenes[0].layers {
        let (Some((a, b)), Kind::Image(i)) = (span(p, l), &l.kind) else { continue };
        let Some(asset) = p.assets.get(&i.asset).filter(|a| crate::templates::is_example(a)) else { continue };
        if !found.iter().any(|f| f.2 == asset.name) {
            found.push((l.rest_time().within(a, (b - 0.04).max(a)), l.id, &asset.name));
        }
    }
    let Some(first) = found.iter().min_by(|a, b| a.0.total_cmp(&b.0)) else { return };
    let text = match found.len() {
        1 => format!("Photo d'exemple « {} » : c'est bien celle que tu veux ?", first.2),
        n => format!("{n} photos d'exemple du modèle : ce sont bien celles que tu veux ?"),
    };
    let names: Vec<&str> = found.iter().map(|f| f.2).collect();
    out.push(Remark { fault: Fault::Example, at: first.0, on: host(p, first.1), text, fix: None, key: format!("exemples {}", names.join(",")) });
}

fn lost(p: &Project, out: &mut Vec<Remark>) {
    for (id, v) in p.lost_videos() {
        let flat = p.flat();
        let shows = |l: &&Layer| matches!(&l.kind, Kind::Image(i) if i.asset == id && i.video.is_some()) && span(p, l).is_some();
        let Some(l) = flat.scenes[0].layers.iter().find(shows) else { continue };
        let at = span(p, l).map_or(0.0, |s| s.0);
        out.push(Remark { fault: Fault::Lost, at, on: host(p, l.id), text: format!("Vidéo introuvable : {}", v.name), fix: None, key: format!("perdue {id}") });
    }
}

// ---------------------------------------------------------------- textes

/// Un texte à lire, là où il est, à quelques instants où il ne bouge plus.
struct Read {
    id: u64,
    from: f64,
    to: f64,
    /// Entrée et sortie, en secondes.
    ease: (f64, f64),
    words: usize,
    /// Hauteur de ses lettres et place à l'écran, en points du projet, à chaque instant.
    seen: Vec<(f64, f32, Box2)>,
    /// Trop pâle, trop flou ou trop grand pour être autre chose qu'un décor.
    decor: bool,
    /// Un numéro ou une petite signature : on la verrait mal sans que la vidéo y perde.
    minor: bool,
    /// Se corrige sans rien déranger : seul, immobile, sans caméra.
    free: bool,
    text: String,
}

/// Encre d'un texte dans son propre plan, et hauteur médiane de ses lettres.
fn ink(t: &TextProps) -> Option<(Box2, f32)> {
    let all = text::layout(t);
    let boxes: Vec<Box2> = all.letters.iter().map(|l| l.path.bounds()).filter(|b| b.width() > 0.0 && b.height() > 0.0).map(|b| Box2::new(b.left(), b.top(), b.right(), b.bottom())).collect();
    let area = boxes.iter().copied().reduce(|a, b| a.union(&b))?;
    let mut tall: Vec<f32> = boxes.iter().map(Box2::h).collect();
    tall.sort_by(f32::total_cmp);
    Some((area, tall[tall.len() / 2]))
}

fn reads(p: &Project) -> Vec<Read> {
    let flat = p.flat();
    let s = &flat.scenes[0];
    let (w, h) = (p.width as f32, p.height as f32);
    let filmed = |a: f64, b: f64| s.layers.iter().any(|c| c.visible && matches!(c.kind, Kind::Camera(_)) && c.start < b && c.end > a);
    let mut out = Vec::new();
    for l in &s.layers {
        let (Some((a, b)), false) = (span(p, l), l.held.is_some_and(|h| h.by.is_some())) else { continue };
        let words: usize = written(l).iter().map(|s| text::words(s).len()).sum();
        if words == 0 || l.text().is_some_and(|t| t.ticker != 0.0) {
            continue;
        }
        let ease = (l.entrance().map_or(0.0, |e| e.1 as f64), l.exit.as_ref().map_or(0.0, |m| m.dur as f64));
        let (x, y) = ((l.start + ease.0).within(a, b), (l.end - ease.1).within(a, b));
        let (x, y) = if x < y { (x, y) } else { ((a + b) / 2.0, (a + b) / 2.0) };
        let mut pale = true;
        let mut seen = Vec::new();
        for k in [0.1, 0.5, 0.9] {
            let t = x + (y - x) * k;
            let own = t - l.start;
            let Some(lens) = s.lens(l, t, w, h) else { continue };
            pale &= l.opacity.at(own) < 0.45 || l.blur.at(own) > 6.0;
            let view = View::new(p, 1.0).through(&lens);
            let whole = scene::place(&flat, l, own, view);
            let (area, tall) = match l.text().map(|t| ink(&t.shown(own))) {
                Some(None) => continue,
                Some(Some(i)) => i,
                None => (scene::content_area(l, own), 0.0),
            };
            // L'encre a la même place dans l'étendue du texte, dans son plan et à l'écran.
            let own_area = scene::content_area(l, own);
            let k = (whole.w() / own_area.w().max(1.0), whole.h() / own_area.h().max(1.0));
            let at = Box2::new(whole.x0 + (area.x0 - own_area.x0) * k.0, whole.y0 + (area.y0 - own_area.y0) * k.1, whole.x1 + (area.x1 - own_area.x1) * k.0, whole.y1 + (area.y1 - own_area.y1) * k.1);
            seen.push((t, tall * k.1, at));
        }
        let huge = seen.iter().any(|s| s.1 > w.min(h) * 0.2);
        let still = !l.pos.animated() && !l.scale.animated() && l.follow.is_none() && l.tuck.is_none();
        let echo = l.text().is_some_and(|t| t.echo.is_some());
        out.push(Read {
            id: l.id,
            from: a,
            to: b,
            ease,
            words,
            decor: pale || huge || echo || seen.is_empty(),
            free: still && l.held.is_none() && !l.locked && !filmed(a, b) && p.layer(l.id).is_some(),
            minor: !written(l).iter().any(|s| s.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() > 2)) || seen.iter().all(|s| s.1 > 0.0 && s.1 < w.min(h) * 0.017),
            text: written(l).join(" "),
            seen,
        });
    }
    // Le même texte plusieurs fois à la fois : des copies pour faire joli, dont une se lit.
    for i in 0..out.len() {
        let r = &out[i];
        let twin = |o: &Read| o.id != r.id && o.from < r.to - 0.1 && o.to > r.from + 0.1 && plain(&o.text) == plain(&r.text);
        if out.iter().any(twin) {
            out[i].decor = true;
        }
    }
    out
}

/// Zones de l'image qu'une application recouvre de ses boutons et de sa légende, en vidéo verticale : gauche, haut,
/// droite, bas, en parts de l'image.
const COVERS: [[f32; 4]; 2] = [[0.0, 0.84, 1.0, 1.0], [0.88, 0.5, 1.0, 0.84]];

fn over(a: &Box2, b: &Box2) -> f32 {
    let (w, h) = (a.x1.min(b.x1) - a.x0.max(b.x0), a.y1.min(b.y1) - a.y0.max(b.y0));
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (a.w() * a.h()).max(1.0) }
}

/// Temps qu'il faut pour lire, en secondes, sans traîner.
fn needs(words: usize) -> f64 {
    0.1 + 0.17 * words as f64
}

fn texts(p: &Project, pace: &Pace, out: &mut Vec<Remark>) -> Option<()> {
    let all = reads(p);
    let (w, h) = (p.width as f32, p.height as f32);
    let side = w.min(h);
    let n = all.len().max(1) as f32;
    for (i, r) in all.iter().enumerate() {
        pace.at(0.02 + 0.45 * i as f32 / n).then_some(())?;
        // Un texte qui n'est pas encore écrit n'a pas sa taille ni sa durée.
        if r.decor || is_blank(&r.text) {
            continue;
        }
        let q = quote(&r.text);
        let mut say = |fault: Fault, what: &str, fix: Option<Fix>| {
            let key = format!("{fault:?} {} {}", r.id, plain(&r.text));
            out.push(Remark { fault, at: r.seen[r.seen.len() / 2].0, on: host(p, r.id), text: format!("{q} {what}"), fix: fix.filter(|_| r.free), key });
        };
        let every = |f: &dyn Fn(&Box2) -> bool| r.seen.iter().all(|s| f(&s.2));
        let b = r.seen[r.seen.len() / 2].2;
        // Coupé par le bord.
        let slack = side * 0.008;
        let out_by = |b: &Box2| (-b.x0).max(b.x1 - w).max(-b.y0).max(b.y1 - h);
        if every(&|b| out_by(b) > slack && over(b, &Box2::new(0.0, 0.0, w, h)) > 0.3) {
            let m = side * 0.05;
            let k = ((w - 2.0 * m) / b.w()).min((h - 2.0 * m) / b.h()).min(1.0);
            say(Fault::Cropped, "est coupé par le bord de l'image", Some(inside(p, r, b, k, Box2::new(m, m, w - m, h - m))));
            continue;
        }
        // Caché par les boutons.
        if p.height > p.width && !r.minor {
            let covers = COVERS.map(|c| Box2::new(c[0] * w, c[1] * h, c[2] * w, c[3] * h));
            if every(&|b| covers.iter().map(|c| over(b, c)).sum::<f32>() > 0.35) {
                let room = Box2::new(w * 0.05, h * 0.05, w * if b.y1 - b.y0 > h * 0.3 { 0.88 } else { 0.95 }, h * 0.83);
                let fix = inside(p, r, b, 1.0, room);
                // Remonté, il ne doit pas tomber sur un autre texte.
                let Fix::Shift { by, .. } = &fix else { unreachable!() };
                let to = b.moved(by.x, by.y);
                let free = all.iter().filter(|o| o.id != r.id && o.from < r.to && o.to > r.from).all(|o| o.seen.iter().all(|s| over(&s.2, &to) < 0.02 && over(&to, &s.2) < 0.02));
                say(Fault::Hidden, "est trop bas : TikTok et Reels le cacheront sous leurs boutons", Some(fix).filter(|_| free));
                continue;
            }
        }
        let tall = r.seen.iter().map(|s| s.1).fold(0.0, f32::max);
        if tall > 0.0 && tall < side * SMALL && !r.seen.is_empty() {
            let k = (side * SMALL * 1.15 / tall).min((w * 0.9 / b.w()).max(1.0));
            say(Fault::Small, "est trop petit pour être lu sur un téléphone", (k * tall >= side * SMALL).then_some(Fix::Grow { id: r.id, scale: k }));
        }
        // Une phrase coupée en deux clips qui se touchent se lit d'un trait.
        let (mut a, mut z) = (r.from, r.to);
        for o in all.iter().filter(|o| o.id != r.id && o.text == r.text) {
            if (o.from - z).abs() < 0.05 {
                z = o.to;
            } else if (o.to - a).abs() < 0.05 {
                a = o.from;
            }
        }
        let shown = z - a - (r.ease.0 + r.ease.1).min(z - a) * 0.4;
        if r.words >= 3 && shown < needs(r.words) {
            let what = format!("reste {} s à l'écran : trop court pour {} mots", format!("{:.1}", z - a).replace('.', ","), r.words);
            say(Fault::Short, &what, longer(p, r, &all, r.to + needs(r.words) * 1.25 - shown));
        }
        if !r.minor && faint(p, r) {
            say(Fault::Faint, "se voit mal sur ce fond", None);
        }
    }
    // Plusieurs textes trop bas n'appellent qu'une seule décision.
    gather(out, Fault::Hidden, |name, n| {
        let more = if n == 1 { "un autre texte sont".into() } else { format!("{n} autres textes sont") };
        format!("{name} et {more} trop bas : TikTok et Reels les cacheront sous leurs boutons")
    });
    Some(())
}

/// Dit en une fois la même remarque faite sur plusieurs calques, avec le nom du premier et le nombre des autres.
fn gather(out: &mut Vec<Remark>, fault: Fault, say: impl Fn(&str, usize) -> String) {
    let mut all: Vec<Remark> = out.iter().filter(|r| r.fault == fault).cloned().collect();
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    let [first, others @ ..] = &all[..] else { return };
    if others.is_empty() {
        return;
    }
    // Les corrections de chacun ne s'ajoutent que si elles sont toutes sans surprise.
    let ids: Vec<u64> = all.iter().filter_map(|r| if let Some(Fix::Fine { ids }) = &r.fix { Some(ids.clone()) } else { None }).flatten().collect();
    let fix = (ids.len() == all.len()).then_some(Fix::Fine { ids });
    let text = say(first.text.split_inclusive('»').next().unwrap_or(""), others.len());
    let one = Remark { text, fix, key: all.iter().map(|r| r.key.as_str()).collect::<Vec<_>>().join(" "), ..first.clone() };
    out.retain(|r| r.fault != fault);
    out.push(one);
}

/// Hauteur d'une lettre qu'on lit encore sans effort sur un téléphone, en part du petit côté.
const SMALL: f32 = 0.0105;

/// Le ramène dans `room`, réduit de `k`.
fn inside(p: &Project, r: &Read, b: Box2, k: f32, room: Box2) -> Fix {
    let pos = p.layer(r.id).map_or(Vec2::default(), |l| l.pos.at(0.0));
    // Réduit autour de son ancre, il ne garde pas son milieu.
    let b = Box2::new(pos.x + (b.x0 - pos.x) * k, pos.y + (b.y0 - pos.y) * k, pos.x + (b.x1 - pos.x) * k, pos.y + (b.y1 - pos.y) * k);
    let push = |a: f32, z: f32, lo: f32, hi: f32| if a < lo { lo - a } else if z > hi { hi - z } else { 0.0 };
    Fix::Shift { id: r.id, by: vec2(push(b.x0, b.x1, room.x0, room.x1), push(b.y0, b.y1, room.y0, room.y1)), scale: k }
}

/// Le garde à l'écran jusqu'à `end`, si rien d'autre n'y prend sa place.
fn longer(p: &Project, r: &Read, all: &[Read], end: f64) -> Option<Fix> {
    let l = p.layer(r.id)?;
    let total = p.duration();
    let end = if (end - total).abs() < 0.15 { total } else { end };
    let met = |a: f64| a >= r.to - 0.05 && a < end;
    let later = p.layers().any(|o| o.id != l.id && o.track == l.track && met(o.start));
    let texts = all.iter().any(|o| o.id != r.id && o.from < end && o.to > r.to && o.seen.iter().any(|s| r.seen.iter().any(|b| over(&s.2, &b.2) > 0.0)));
    // Une coupe ou un nouveau fond pendant ce temps : c'est un autre plan, il n'y a pas sa place.
    let shot = p.layers().any(|o| (o.is_whole() || scene::covers(p, o, o.rest_time() - o.start)) && (met(o.start) || met(o.end) && o.end < total - 0.05));
    let tied = p.links.iter().any(|g| g.contains(&l.id));
    (end <= total + 1e-6 && !later && !texts && !shot && !tied).then_some(Fix::Until { id: r.id, end })
}

/// Clarté d'un point, de 0 à 1, comme l'œil la perçoit.
fn linear(c: &[f32; 3]) -> f32 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

/// Vrai si le texte se confond avec ce qu'il a autour de lui, du début à la fin.
fn faint(p: &Project, r: &Read) -> bool {
    r.seen.iter().map(|s| s.0).step_by(2).all(|t| blend_in(p, r.id, t).is_some_and(|x| x > 0.6))
}

/// Part du texte qui ne se détache pas du fond à l'instant `t`.
fn blend_in(p: &Project, id: u64, t: f64) -> Option<f32> {
    let o = Options { width: p.width / 2, height: p.height / 2, fps: p.fps as f64, transparent: false, quality: Quality::Draft, show: None };
    // Ses lettres seules, sans l'ombre ni le contour qui l'aident à se détacher.
    let mut only = p.flat().into_owned();
    (only.captions, only.grain) = (None, 0.0);
    only.scenes[0].background = Fill::none();
    for l in &mut only.scenes[0].layers {
        if l.id == id {
            (l.extrude, l.cutout, l.shadow, l.glow, l.shine, l.marker, l.blend) = (None, None, None, None, None, None, Blend::Normal);
            // Des lettres creuses ne sont faites que de leur contour.
            if l.fill.mode != FillMode::None {
                (l.fill, l.stroke) = (Fill::solid(Color::WHITE), None);
            }
        } else {
            l.visible &= matches!(l.kind, Kind::Camera(_));
        }
    }
    let mask = render(&only, t, &Options { transparent: true, ..o.clone() });
    let full = render(p, t, &Options { quality: Quality::Full, ..o });
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    let a: Vec<u8> = mask.pixels().iter().map(|p| p.alpha()).collect();
    let most = *a.iter().max()?;
    if most < 60 {
        return None;
    }
    let near = |x: usize, y: usize| {
        let (x0, x1, y0, y1) = (x.saturating_sub(2), (x + 2).min(w - 1), y.saturating_sub(2), (y + 2).min(h - 1));
        (y0..=y1).any(|y| a[y * w + x0..=y * w + x1].iter().any(|v| *v > 8))
    };
    const CELL: usize = 14;
    let (mut all, mut lost) = (0, 0);
    for cy in 0..h.div_ceil(CELL) {
        for cx in 0..w.div_ceil(CELL) {
            let (mut on, mut off) = ([0.0f32; 4], [0.0f32; 4]);
            for y in cy * CELL..((cy + 1) * CELL).min(h) {
                for x in cx * CELL..((cx + 1) * CELL).min(w) {
                    let v = a[y * w + x];
                    let to = if v as u32 * 10 > most as u32 * 8 {
                        &mut on
                    } else if v < 8 && near(x, y) {
                        &mut off
                    } else {
                        continue;
                    };
                    let c = full.pixels()[y * w + x];
                    for (d, s) in to.iter_mut().zip([c.red() as f32 / 255.0, c.green() as f32 / 255.0, c.blue() as f32 / 255.0, 1.0]) {
                        *d += s;
                    }
                }
            }
            if on[3] < 3.0 || off[3] < 3.0 {
                continue;
            }
            let mean = |v: [f32; 4]| [v[0] / v[3], v[1] / v[3], v[2] / v[3]];
            let (a, b) = (mean(on), mean(off));
            let (la, lb) = (linear(&a), linear(&b));
            let ratio = (la.max(lb) + 0.05) / (la.min(lb) + 0.05);
            let tint = a.iter().zip(&b).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
            all += 1;
            lost += (ratio < 1.6 && tint < 0.32) as usize;
        }
    }
    (all > 2).then(|| lost as f32 / all as f32)
}

// ---------------------------------------------------------------- images

/// Finesse des détails d'une image, de 0 à 1 : ce qui reste de ses contours quand on la regarde de près.
pub fn crisp(img: &Pixmap) -> f32 {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let k = (720.0 / iw.max(ih)).min(1.0);
    let (w, h) = (((iw * k) as usize).max(16), ((ih * k) as usize).max(16));
    let v: Vec<f32> = reduce(img, w, h).v.iter().map(luma).collect();
    // Un contour net change d'un coup : la plus forte marche entre deux voisins vaut presque toute la montée.
    let mut marks = Vec::new();
    for y in (2..h - 2).step_by(2) {
        for x in (4..w - 4).step_by(2) {
            let i = y * w + x;
            for s in [1, w] {
                if s == w && (y < 4 || y + 4 >= h) {
                    continue;
                }
                let wide = (v[i + 4 * s] - v[i - 4 * s]).abs();
                if wide > 0.12 {
                    let step = (0..8).map(|j| (v[i - 4 * s + (j + 1) * s] - v[i - 4 * s + j * s]).abs()).fold(0.0, f32::max);
                    marks.push(step / wide);
                }
            }
        }
    }
    if marks.len() < 60 {
        return 1.0;
    }
    // Un fond flou derrière un sujet net est un choix : seuls les contours les plus nets comptent.
    let i = marks.len() * 9 / 10;
    *marks.select_nth_unstable_by(i, f32::total_cmp).1
}

fn pictures(p: &Project, pace: &Pace, out: &mut Vec<Remark>) -> Option<()> {
    let flat = p.flat();
    let layers = &flat.scenes[0].layers;
    let mut met = BTreeSet::new();
    let n = layers.len().max(1) as f32;
    for (k, l) in layers.iter().enumerate() {
        pace.at(0.47 + 0.3 * k as f32 / n).then_some(())?;
        let (Some((a, b)), Kind::Image(i)) = (span(p, l), &l.kind) else { continue };
        let film = i.video.as_ref().and_then(|t| Some((t, p.videos.get(&i.asset)?))).filter(|f| !f.1.is_lost());
        let photo = p.assets.get(&i.asset).filter(|a| i.video.is_none() && !crate::templates::is_example(a) && !a.bytes.is_empty());
        let size = match (film, photo) {
            (Some((_, v)), _) => (v.width as f32, v.height as f32),
            (_, Some(a)) => (a.image.width() as f32, a.image.height() as f32),
            _ => continue,
        };
        // Une petite vignette supporte tout.
        let mid = (a + b) / 2.0;
        let (area, part, proj) = scene::picture_place(p, l, mid - l.start, size);
        let shown = area.mapped(&proj);
        let (w, h) = (p.width as f32, p.height as f32);
        if over(&Box2::new(0.0, 0.0, w, h), &shown) < 0.3 || met.contains(&i.asset) || l.held.is_some_and(|h| h.by.is_some()) {
            continue;
        }
        let name = film.map_or_else(|| photo.map_or("", |a| &a.name), |f| &f.1.name);
        let grown = (shown.w() / (size.0 * (part[2] - part[0]).abs()).max(1.0)).min(shown.h() / (size.1 * (part[3] - part[1]).abs()).max(1.0));
        let alone = p.layer(l.id).is_some() && !l.locked;
        if grown > 2.3 && i.look.fine <= 0.0 {
            met.insert(i.asset);
            let text = format!("« {name} » est agrandie {} fois : elle manquera de détails", format!("{grown:.1}").replace('.', ","));
            out.push(Remark { fault: Fault::Stretched, at: mid, on: host(p, l.id), text, fix: alone.then_some(Fix::Fine { ids: vec![l.id] }), key: format!("agrandie {}", i.asset) });
        }
        if l.blur.at(mid - l.start) > 0.5 || i.neat.is_some() {
            continue;
        }
        let views: Vec<f32> = match film {
            Some((t, v)) => [0.2, 0.5, 0.8].iter().filter_map(|k| v.picture(t.shot((a - l.start) + (b - a) * k, v.duration), 1.0)).map(|p| crisp(&p.image)).collect(),
            None => photo.iter().map(|a| crisp(&a.image)).collect(),
        };
        if !views.is_empty() && views.iter().all(|c| *c < BLURRY) && met.insert(i.asset) {
            out.push(Remark { fault: Fault::Blurry, at: mid, on: host(p, l.id), text: format!("« {name} » est floue"), fix: None, key: format!("floue {}", i.asset) });
        }
    }
    gather(out, Fault::Stretched, |name, n| {
        let more = if n == 1 { "une autre image sont agrandies".into() } else { format!("{n} autres images sont agrandies") };
        format!("{name} et {more} : elles manqueront de détails")
    });
    Some(())
}

/// Part de la montée d'un contour franchie d'un point à l'autre. Sous elle, plus rien n'est net dans l'image.
const BLURRY: f32 = 0.24;

/// Écrans noirs entre deux plans : personne n'y a rien posé.
/// Des sous-titres posés sur un visage. On regarde l'image finie, à quelques-uns d'entre eux.
fn faces(p: &Project, pace: &Pace, out: &mut Vec<Remark>) -> Option<()> {
    const MANY: usize = 8;
    let Some(c) = p.captions.as_ref().filter(|c| c.shown) else { return Some(()) };
    let all: Vec<_> = p.subtitles().into_iter().filter(|s| p.look_of(s.id).is_some_and(|l| !l.dodge)).collect();
    let filmed = p.layers().any(|l| matches!(l.kind, Kind::Image(_) | Kind::Block(_)));
    if all.is_empty() || !filmed || c.items.is_empty() {
        return Some(());
    }
    let Ok(brain) = crate::cut::Brain::load(crate::cut::Net::Person) else { return Some(()) };
    let mut bare = p.clone();
    bare.captions = None;
    let n = all.len().min(MANY);
    let (mut met, mut first) = (0, None);
    for k in 0..n {
        pace.at(0.7 + 0.1 * k as f32 / n as f32).then_some(())?;
        let s = &all[(k * 2 + 1) * all.len() / (2 * n)];
        let t = s.start + (s.end - s.start) * 0.8;
        let Some((_, area)) = crate::captions::area(p, t) else { continue };
        let o = Options { quality: Quality::Full, ..Options::fit(p, (p.width / 2).max(2)) };
        let Ok(m) = brain.mask(&render(&bare, t, &o), None) else { continue };
        let (w, h) = (p.width as f32, p.height as f32);
        let hides = |f: &crate::center::Figure| {
            let [x, top, chin, wide] = f.head;
            let face = Box2::new((x - wide / 2.0) * w, top * h, (x + wide / 2.0) * w, chin * h);
            wide > 0.07 && over(&area, &face) > 0.15
        };
        if crate::center::figures(&m).iter().any(hides) {
            met += 1;
            first.get_or_insert((t, s.id));
        }
    }
    if let Some((at, id)) = first.filter(|_| met * 4 >= n) {
        let text = "Les sous-titres cachent le visage".into();
        out.push(Remark { fault: Fault::Face, at, on: Some(id), text, fix: Some(Fix::Dodge), key: "visage".into() });
    }
    Some(())
}

fn black(p: &Project, out: &mut Vec<Remark>) {
    let flat = p.flat();
    let s = &flat.scenes[0];
    let total = p.duration();
    if s.layers.is_empty() {
        return;
    }
    // Un calque se voit s'il montre quelque chose de lui : un fond noir est justement ce qu'on cherche.
    let shows = |l: &Layer| !l.is_tool() && !(matches!(l.kind, Kind::Ground) && l.fill.mode == FillMode::Solid && l.fill.c1.keys.is_empty() && dark(l.fill.c1.v));
    let mut on: Vec<(f64, f64)> = s.layers.iter().filter(|l| shows(l)).filter_map(|l| span(p, l)).collect();
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut holes = Vec::new();
    let mut to = 0.0;
    for (a, b) in on.into_iter().chain([(total, total)]) {
        if a - to > 0.06 {
            holes.push((to, a));
        }
        to = f64::max(to, b);
    }
    for (a, b) in holes {
        // Un noir très court au tout début ou à la toute fin ne se remarque pas.
        if (a <= 0.0 || b >= total - 1e-6) && b - a < 0.5 {
            continue;
        }
        let mid = (a + b) / 2.0;
        let img = render(p, mid, &Options { quality: Quality::Draft, ..Options::fit(p, 160) });
        if img.pixels().iter().any(|p| p.red().max(p.green()).max(p.blue()) > 16) {
            continue;
        }
        let long = if b - a < 1.0 { format!("{:.0} images", ((b - a) * p.fps as f64).max(1.0)) } else { format!("{} s", format!("{:.1}", b - a).replace('.', ",")) };
        let text = match (a <= 0.0, b >= total - 1e-6) {
            (true, _) => format!("La vidéo commence par un écran noir ({long})"),
            (_, true) => format!("La vidéo finit sur un écran noir ({long})"),
            _ => format!("Écran noir entre deux plans ({long})"),
        };
        out.push(Remark { fault: Fault::Black, at: mid, on: None, text, fix: None, key: format!("noir {a:.1} {b:.1}") });
    }
}

fn dark(c: Color) -> bool {
    c.a < 8 || c.r.max(c.g).max(c.b) < 16
}

// ---------------------------------------------------------------- son

/// Tout le son du film, tel qu'il sera exporté.
fn heard(p: &Project) -> Vec<[i16; 2]> {
    let mix = Mix::new(p);
    let mut all = vec![[0.0f32; 2]; (p.duration() * RATE as f64) as usize];
    if !mix.is_silent() {
        mix.read(0, &mut all);
    }
    to_i16(&all).collect()
}

/// Force moyenne pendant ces passages, en LUFS.
fn during(steps: &[f32], spans: &[[f64; 2]]) -> f32 {
    let (mut sum, mut n) = (1e-12, 0.0f32);
    for [a, b] in spans {
        for e in &steps[((a * 10.0) as usize).min(steps.len())..((b * 10.0) as usize).min(steps.len())] {
            (sum, n) = (sum + e, n + 1.0);
        }
    }
    lufs(sum / n.max(1.0))
}

fn sound(p: &Project, out: &mut Vec<Remark>) {
    // Des bruitages seuls sont faits pour être brefs et discrets.
    let films = p.flat().scenes[0].layers.iter().any(|l| l.visible && l.take().is_some_and(|t| !t.muted && t.volume.most() > 0.0) && matches!(&l.kind, Kind::Image(i) if p.videos.get(&i.asset).is_some_and(|v| v.has_sound())));
    if !films && !p.sounds.iter().any(|s| s.cue.is_none() && !s.muted) {
        return;
    }
    let pcm = heard(p);
    let steps = weigh(&pcm);
    let Some((all, _)) = loudness(&steps) else { return };
    let total = p.duration();
    let mut say = |fault: Fault, at: f64, on: Option<u64>, text: String, fix: Option<Fix>| {
        let key = format!("{fault:?} {}", on.unwrap_or(0));
        out.push(Remark { fault, at, on, text, fix, key });
    };
    let gain = |to: f32| 10f32.powf((to - all) / 20.0);
    // Écrasé contre le plafond : le son grésille.
    let jam = |c: &[[i16; 2]]| c.iter().filter(|f| f[0].unsigned_abs().max(f[1].unsigned_abs()) > 32_250).count() as f32 / c.len() as f32 > 0.02;
    let jams: Vec<usize> = pcm.chunks(RATE as usize / 10).enumerate().filter(|(_, c)| jam(c)).map(|(i, _)| i).collect();
    if all > -8.0 || jams.len() as f32 > steps.len() as f32 * 0.1 {
        let at = jams.first().map_or(0.0, |i| *i as f64 / 10.0);
        say(Fault::Loud, at, None, "Le son est trop fort : il grésillera, et les réseaux le baisseront".into(), Some(Fix::Gain(gain(AIM).within(0.05, 0.9))));
    } else if all < -28.0 {
        let peak = pcm.iter().map(|f| f[0].unsigned_abs().max(f[1].unsigned_abs())).max().unwrap_or(0) as f32 / 32768.0;
        let most = p.sounds.iter().filter(|s| s.cue.is_none()).map(|s| s.volume.most()).fold(0.0, f32::max);
        let most = p.every().iter().filter_map(|l| l.take()).map(|t| t.volume.most()).fold(most, f32::max);
        // Pas plus fort que les réglages ne le permettent, ni que les crêtes ne le supportent.
        let k = gain(AIM - 2.0).min(0.95 / peak.max(1e-4)).min(2.0 / most.max(0.01));
        say(Fault::Quiet, 0.0, None, "Le son est très faible : on l'entendra mal sur un téléphone".into(), (k > 1.4).then_some(Fix::Gain(k)));
    }
    // Une musique qui couvre la voix.
    let music: Vec<&crate::Sound> = p.sounds.iter().filter(|s| s.cue.is_none() && !s.muted && !s.voice && s.under.is_none() && p.audios.get(&s.audio).is_some_and(|a| a.duration() > 8.0)).collect();
    if !music.is_empty() {
        let ids: Vec<u64> = music.iter().map(|s| s.id).collect();
        let mut voices = p.clone();
        voices.sounds.retain(|s| !ids.contains(&s.id));
        let (spans, _) = voices.spoken(true);
        let mut tune = p.clone();
        tune.sounds.retain(|s| ids.contains(&s.id));
        for l in tune.parts_mut().flat_map(|s| &mut s.layers) {
            l.each_deep(&mut |l| {
                if let Some(t) = l.take_mut() {
                    t.muted = true;
                }
            });
        }
        let over = |a: &[f64; 2]| music.iter().any(|s| s.start < a[1] - 0.5 && s.end() > a[0] + 0.5);
        let spans: Vec<[f64; 2]> = spans.into_iter().filter(over).collect();
        if spans.iter().map(|s| s[1] - s[0]).sum::<f64>() > 1.0 {
            let (voice, tune) = (during(&weigh(&heard(&voices)), &spans), during(&weigh(&heard(&tune)), &spans));
            if tune > voice - 9.0 && voice > -50.0 {
                say(Fault::Covered, spans[0][0], ids.first().copied(), "La musique couvre la voix".into(), Some(Fix::Under { ids }));
            }
        }
    }
    // Un son qui s'arrête net avec l'image.
    let ends = |s: &&crate::Sound| {
        let more = s.looped || p.audios.get(&s.audio).is_some_and(|a| s.offset + s.len < a.duration() - 0.15 || s.end() > total + 0.15);
        s.cue.is_none() && !s.muted && s.end() > total - 0.05 && s.fade_out < 0.2 && more && s.volume.at((total - s.start - 0.05).max(0.0)) > 0.05
    };
    let cut: Vec<u64> = p.sounds.iter().filter(ends).map(|s| s.id).collect();
    if !cut.is_empty() && steps.len() > 3 && lufs(steps[steps.len() - 3..].iter().sum::<f32>() / 3.0) > all - 12.0 {
        say(Fault::Chopped, (total - 1.0).max(0.0), cut.first().copied(), "Le son s'arrête net à la fin".into(), Some(Fix::Fade { ids: cut }));
    }
}

// ---------------------------------------------------------------- corriger

fn times(v: &mut Anim<f32>, k: f32) {
    v.v *= k;
    v.keys.iter_mut().for_each(|n| n.v *= k);
}

impl Project {
    /// Applique une correction. Faux si ce qu'elle visait n'est plus là.
    pub fn mend(&mut self, f: &Fix) -> bool {
        let layer = |p: &mut Project, id: u64, act: &mut dyn FnMut(&mut Layer)| {
            let Some(l) = p.parts_mut().find_map(|s| s.layer_mut(id)) else { return false };
            act(l);
            true
        };
        let grow = |l: &mut Layer, k: f32| {
            let one = |v: &mut Vec2| *v = vec2(v.x * k, v.y * k);
            one(&mut l.scale.v);
            l.scale.keys.iter_mut().for_each(|n| one(&mut n.v));
        };
        match f {
            Fix::Word { from, to } => {
                let mut any = false;
                let mut one = |s: &mut String| {
                    if let Some(new) = crate::spell::mend(s, from, to) {
                        (*s, any) = (new, true);
                    }
                };
                for l in self.parts_mut().flat_map(|s| &mut s.layers) {
                    l.each_deep(&mut |l| {
                        // Un calque porte souvent le nom de son texte.
                        one(&mut l.name);
                        match &mut l.kind {
                            Kind::Text(t) => {
                                one(&mut t.text);
                                t.next.iter_mut().for_each(|n| one(&mut n.text));
                            }
                            Kind::Label(k) => [&mut k.title, &mut k.note].into_iter().for_each(&mut one),
                            Kind::Banner(b) => [&mut b.name, &mut b.role, &mut b.tag].into_iter().for_each(&mut one),
                            _ => {}
                        }
                    });
                }
                self.captions.iter_mut().flat_map(|t| &mut t.items).for_each(|c| one(&mut c.text));
                any
            }
            Fix::Shift { id, by, scale } => layer(self, *id, &mut |l| {
                let one = |v: &mut Vec2| *v = vec2(v.x + by.x, v.y + by.y);
                one(&mut l.pos.v);
                l.pos.keys.iter_mut().for_each(|n| one(&mut n.v));
                grow(l, *scale);
            }),
            Fix::Grow { id, scale } => layer(self, *id, &mut |l| grow(l, *scale)),
            Fix::Until { id, end } => layer(self, *id, &mut |l| l.end = l.end.max(*end)),
            Fix::Fine { ids } => {
                let mut any = false;
                for id in ids {
                    any |= layer(self, *id, &mut |l| {
                        if let Kind::Image(i) = &mut l.kind {
                            i.look.fine = FINE;
                        }
                    });
                }
                any
            }
            Fix::Gain(k) => {
                self.sounds.iter_mut().for_each(|s| times(&mut s.volume, *k));
                for l in self.parts_mut().flat_map(|s| &mut s.layers) {
                    l.each_deep(&mut |l| {
                        if let Some(t) = l.take_mut() {
                            times(&mut t.volume, *k);
                        }
                    });
                }
                true
            }
            Fix::Dodge => {
                let Some(c) = &mut self.captions else { return false };
                c.look.dodge = true;
                c.items.iter_mut().filter_map(|i| i.look.as_mut()).for_each(|l| l.dodge = true);
                true
            }
            Fix::Under { ids } => self.each_sound(ids, |s| s.under = Some(crate::talk::UNDER)),
            Fix::Fade { ids } => self.each_sound(ids, |s| s.fade_out = 1.0f32.min(s.len as f32 / 2.0)),
        }
    }

    fn each_sound(&mut self, ids: &[u64], f: impl Fn(&mut crate::Sound)) -> bool {
        let mut any = false;
        for s in self.sounds.iter_mut().filter(|s| ids.contains(&s.id)) {
            f(s);
            any = true;
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, Audio, Sound, templates};
    use std::sync::Arc;

    fn film(aspect: Aspect) -> Project {
        let mut p = Project::blank(aspect);
        p.fps = 30;
        (p.scenes[0].duration, p.scenes[0].background) = (8.0, Fill::none());
        ground(&mut p, 0.0, 8.0, 0x101830);
        p
    }

    fn ground(p: &mut Project, a: f64, b: f64, color: u32) {
        let id = p.new_id();
        let mut l = Layer::new(id, "Fond", Kind::Ground, a, b);
        l.fill = Fill::solid(Color::hex(color));
        p.scenes[0].layers.push(l);
    }

    fn write(p: &mut Project, words: &str, size: f32, at: Vec2, a: f64, b: f64) -> u64 {
        let id = p.new_id();
        let mut l = Layer::new(id, "Texte", Kind::Text(TextProps::new(words, "Inter", 700, size)), a, b);
        (l.pos, l.fill, l.track) = (at.into(), Fill::solid(Color::WHITE), Some(id as u8));
        p.scenes[0].layers.push(l);
        id
    }

    fn told(p: &Project) -> Vec<Remark> {
        check(p, &Pace::default()).unwrap()
    }

    fn only(p: &Project) -> Remark {
        let all = told(p);
        assert_eq!(all.len(), 1, "{all:#?}");
        all[0].clone()
    }

    /// Corrigé, le film ne dit plus rien.
    fn mended(mut p: Project) -> Project {
        let fix = only(&p).fix.expect("rien à corriger");
        assert!(p.mend(&fix));
        assert!(told(&p).is_empty(), "{:#?}", told(&p));
        p
    }

    #[test]
    fn a_good_film_has_nothing_to_say() {
        let mut p = film(Aspect::Wide);
        write(&mut p, "Bienvenue à la rentrée", 90.0, vec2(960.0, 540.0), 1.0, 5.0);
        assert!(told(&p).is_empty(), "{:#?}", told(&p));
    }

    #[test]
    fn texts_of_the_template_are_found_once() {
        for s in ["Prénom Nom", "SAMEDI 00 MOIS", "À 00 H 00", "Lieu de\nl'événement", "FILIÈRE 3", "Écris ici ta phrase", "DEPUIS 19XX", "@toncompte"] {
            assert!(is_blank(s), "{s}");
        }
        for s in ["Samedi 12 mars", "À 10 h 00", "Nom de famille", "2 mois", "Bienvenue", "Filière informatique", "MERCI", "100 000 étudiants", "Mon premier mois"] {
            assert!(!is_blank(s), "{s}");
        }
        let mut p = film(Aspect::Wide);
        let id = write(&mut p, "SAMEDI 00 MOIS", 90.0, vec2(960.0, 540.0), 1.0, 3.0);
        write(&mut p, "Samedi 00 mois", 90.0, vec2(960.0, 540.0), 4.0, 6.0);
        let r = only(&p);
        assert_eq!((r.fault, r.on, r.fix.clone()), (Fault::Leftover, Some(id), None));
        assert!(r.at >= 1.0 && r.at < 3.0 && r.text.contains("SAMEDI 00 MOIS"));
        // Ce qu'on ignore ne revient pas, même après un enregistrement.
        p.waived.push(r.key);
        let p = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(told(&p).is_empty());
    }

    #[test]
    fn well_filled_templates_are_quiet() {
        let fill = |s: &mut String| {
            if is_blank(s) {
                *s = s.chars().map(|c| if c == '0' { '1' } else { c }).collect();
            }
        };
        let jobs: Vec<_> = templates::ALL.iter().flat_map(|t| [Aspect::Wide, Aspect::Tall].map(|a| (t, a))).collect();
        std::thread::scope(|s| {
            for part in jobs.chunks(jobs.len().div_ceil(4)) {
                s.spawn(move || {
                    for (t, a) in part {
                        let mut p = (t.build)(*a).unrolled();
                        for l in &mut p.scenes[0].layers {
                            l.each_deep(&mut |l| match &mut l.kind {
                                Kind::Text(t) => fill(&mut t.text),
                                Kind::Label(k) => [&mut k.title, &mut k.note].into_iter().for_each(fill),
                                Kind::Banner(b) => [&mut b.name, &mut b.role].into_iter().for_each(fill),
                                _ => {}
                            });
                        }
                        let all: Vec<Remark> = told(&p).into_iter().filter(|r| !matches!(r.fault, Fault::Example | Fault::Leftover | Fault::Hidden)).collect();
                        assert!(all.is_empty(), "{} : {all:#?}", t.name);
                    }
                });
            }
        });
    }

    #[test]
    fn a_misspelt_word_is_told_once_and_mended_everywhere() {
        let mut p = film(Aspect::Wide);
        let id = write(&mut p, "Un evenement pour tous", 90.0, vec2(960.0, 540.0), 1.0, 4.0);
        let other = write(&mut p, "Cet evenement est ouvert", 90.0, vec2(960.0, 540.0), 4.0, 7.0);
        let r = only(&p);
        assert_eq!((r.fault, r.on), (Fault::Spelling, Some(id)));
        let p = mended(p);
        assert_eq!(p.layer(other).unwrap().text().unwrap().text, "Cet événement est ouvert");
    }

    #[test]
    fn a_text_is_seen_too_small_too_short_or_too_pale() {
        let mut p = film(Aspect::Wide);
        write(&mut p, "Inscriptions ouvertes", 9.0, vec2(960.0, 540.0), 1.0, 5.0);
        assert_eq!(only(&p).fault, Fault::Small);
        mended(p);

        let mut p = film(Aspect::Wide);
        let id = write(&mut p, "Les inscriptions sont ouvertes jusqu'à la fin du mois de mars", 50.0, vec2(960.0, 540.0), 1.0, 2.0);
        assert_eq!(only(&p).fault, Fault::Short);
        let q = mended(p.clone());
        assert!(q.layer(id).unwrap().end > 2.5);
        // Un autre texte prend la suite à la même place : la correction n'est plus proposée.
        write(&mut p, "Merci", 50.0, vec2(960.0, 540.0), 2.0, 5.0);
        assert_eq!(only(&p).fix, None);

        let mut p = film(Aspect::Wide);
        let id = write(&mut p, "Inscriptions ouvertes", 90.0, vec2(960.0, 540.0), 1.0, 5.0);
        p.scenes[0].layer_mut(id).unwrap().fill = Fill::solid(Color::hex(0x202a44));
        assert_eq!((only(&p).fault, only(&p).on), (Fault::Faint, Some(id)));
    }

    #[test]
    fn a_text_out_of_reach_is_brought_back() {
        let mut p = film(Aspect::Wide);
        let id = write(&mut p, "Inscriptions ouvertes", 90.0, vec2(150.0, 540.0), 1.0, 5.0);
        assert_eq!(only(&p).fault, Fault::Cropped);
        assert!(mended(p).layer(id).unwrap().pos.v.x > 400.0);

        let mut p = film(Aspect::Tall);
        write(&mut p, "Inscriptions ouvertes", 70.0, vec2(540.0, 1760.0), 1.0, 5.0);
        assert_eq!(only(&p).fault, Fault::Hidden);
        mended(p.clone());
        // Plusieurs textes trop bas se disent ensemble, et ne se corrigent pas tout seuls.
        write(&mut p, "Jusqu'au samedi", 70.0, vec2(540.0, 1860.0), 1.0, 5.0);
        let r = only(&p);
        assert!(r.fix.is_none() && r.text.contains("un autre texte"), "{r:?}");
    }

    #[test]
    fn a_hole_between_two_shots_is_seen() {
        let mut p = film(Aspect::Wide);
        p.scenes[0].layers[0].end = 3.0;
        ground(&mut p, 3.2, 8.0, 0xa03030);
        let r = only(&p);
        assert!(r.fault == Fault::Black && r.at > 3.0 && r.at < 3.2 && r.text.contains("6 images"), "{r:?}");
        p.scenes[0].layers[0].end = 3.2;
        assert!(told(&p).is_empty());
    }

    #[test]
    fn a_blurry_or_stretched_picture_is_seen() {
        let photo = |w: u32, h: u32, soft: f32| {
            let mut img = Pixmap::new(w, h).unwrap();
            for (i, p) in img.pixels_mut().iter_mut().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let v = if (x * 24 / w + y * 14 / h).is_multiple_of(2) { 40 } else { 210 };
                *p = tiny_skia::PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
            }
            crate::render::blur_pixmap(&mut img, soft);
            Asset::decode("campus.png", img.encode_png().unwrap()).unwrap()
        };
        for (w, h, soft, want) in [(1920, 1080, 0.0, None), (1920, 1080, 30.0, Some(Fault::Blurry)), (480, 270, 0.0, Some(Fault::Stretched))] {
            let mut p = film(Aspect::Wide);
            let asset = p.keep_asset(Arc::new(photo(w, h, soft)));
            let id = p.new_id();
            let props = ImageProps::new(asset, vec2(1920.0, 1080.0));
            let mut l = Layer::new(id, "Photo", Kind::Image(props), 0.0, 8.0);
            (l.pos, l.track) = (vec2(960.0, 540.0).into(), Some(3));
            p.scenes[0].layers.push(l);
            assert_eq!(told(&p).first().map(|r| r.fault), want, "{w} {soft} {:?}", told(&p));
            if want == Some(Fault::Stretched) {
                mended(p);
            }
        }
    }

    /// Un son de `secs` secondes, tenu à `amp`.
    fn tone(p: &mut Project, amp: f32, secs: f64) -> u64 {
        let wave = |i: usize| (amp * 32767.0 * (i as f64 * 440.0 * std::f64::consts::TAU / RATE as f64).sin() as f32) as i16;
        let a = Audio::made((0..(secs * RATE as f64) as usize).map(|i| [wave(i); 2]).collect());
        let (id, audio) = (p.new_id(), p.new_id());
        let mut s = Sound::new(id, audio, &a, 0.0);
        (s.len, s.fade_out) = (secs.min(p.duration()), 0.0);
        p.audios.insert(audio, Arc::new(a));
        p.sounds.push(s);
        id
    }

    #[test]
    fn a_sound_too_loud_too_weak_or_cut_is_seen() {
        let with = |amp: f32, secs: f64| {
            let mut p = film(Aspect::Wide);
            tone(&mut p, amp, secs);
            p
        };
        assert!(told(&with(0.25, 8.0)).is_empty(), "{:?}", told(&with(0.25, 8.0)));
        let p = with(0.99, 8.0);
        assert_eq!(only(&p).fault, Fault::Loud);
        mended(p);
        let p = with(0.02, 8.0);
        assert_eq!(only(&p).fault, Fault::Quiet);
        // Au plus 200 % : c'est mieux, mais ce peut être encore faible.
        let Some(Fix::Gain(k)) = only(&p).fix else { panic!() };
        assert!(k > 1.4 && k <= 2.0);
        let p = with(0.25, 20.0);
        assert_eq!(only(&p).fault, Fault::Chopped);
        assert_eq!(mended(p).sounds[0].fade_out, 1.0);
    }

    #[test]
    fn checking_stops_when_asked() {
        let pace = Pace::default();
        pace.cancel.store(true, Relaxed);
        assert!(check(&film(Aspect::Wide), &pace).is_none());
    }
}
