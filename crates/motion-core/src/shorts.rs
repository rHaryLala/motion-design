//! Shorts automatiques : les passages forts d'une longue prise de parole, trouvés d'après ce qui est dit et la façon
//! de le dire, et la vidéo verticale que chacun devient.

use crate::audio::{Audio, Sound};
use crate::captions::cut::ends;
use crate::captions::mend::{self, Fix};
use crate::captions::{Look, Source, Style};
use crate::center::Center;
use crate::model::*;
use crate::script::{Kind as K, STEP, Script, levels};

/// Pourquoi un passage a été retenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Question,
    Contrast,
    Echo,
    Words,
    You,
    Loud,
    Hush,
    Room,
    /// Une IA l'a choisi, d'après le sens.
    Sense,
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::Question => "pose une question",
            Why::Contrast => "oppose deux idées",
            Why::Echo => "répète pour marquer",
            Why::Words => "mots forts",
            Why::You => "parle à celui qui écoute",
            Why::Loud => "la voix s'élève",
            Why::Hush => "suivi d'un silence",
            Why::Room => "la salle répond",
            Why::Sense => "choisi par l'IA",
        }
    }
}

/// Un passage à publier seul, au temps de son fichier.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub from: f64,
    pub to: f64,
    /// Silences raccourcis.
    pub cuts: Vec<[f64; 2]>,
    /// La phrase par laquelle il commence. Vide si personne n'a pu l'écrire.
    pub hook: String,
    pub text: String,
    pub why: Vec<Why>,
    pub score: f32,
    /// Phrases qu'une IA a corrigées : l'ancienne et la nouvelle.
    pub mended: Vec<[String; 2]>,
    /// Ce qu'une IA propose d'écrire en le publiant, et ses mots-clés, sans dièse.
    pub note: String,
    pub tags: Vec<String>,
}

impl Clip {
    /// Sa durée, silences raccourcis.
    pub fn secs(&self) -> f64 {
        self.to - self.from - self.cuts.iter().map(|c| c[1] - c[0]).sum::<f64>()
    }
}

/// Durées proposées, en secondes.
pub const LENGTHS: [([f64; 2], &str); 3] = [([15.0, 30.0], "15 à 30 s"), ([30.0, 60.0], "30 à 60 s"), ([60.0, 90.0], "60 à 90 s")];

/// Part de la durée demandée sous laquelle un passage ne descend pas.
const SHORTER: f64 = 0.6;
/// Un passage pour tant de secondes de parole, entre ces deux nombres.
const EACH: f64 = 180.0;
const FEW: usize = 3;
const MANY: usize = 10;
/// Un silence plus long que cela est raccourci. Une pause voulue garde sa force.
const PAUSE: f64 = 0.8;
/// Ce qu'on en garde de chaque côté.
const REST: f64 = 0.28;
/// Sans le texte, on est plus prudent : quelqu'un peut parler bas.
const PAUSE_BLIND: f64 = 1.4;
/// Une phrase sans point finit après autant de silence.
const LOST: f64 = 1.6;
/// Au-delà, une phrase sans point se coupe à la première respiration.
const ENDLESS: usize = 40;
/// Passages assez proches pour se ressembler.
const NEAR: f64 = 60.0;
/// Vidéo qui grossit un peu, un morceau sur deux : la coupe passe pour un changement de caméra.
const PUNCH: f32 = 1.08;
const LEAST_PUNCH: f64 = 1.5;

/// Mots qui touchent, en français et en anglais.
const STRONG: &str = " amour aimer aime grâce pardon pardonner pardonne espoir espérance foi vie vivre vivant mort mourir peur peurs crainte larmes \
pleurer pleure souffrance souffrir souffre douleur blessure blessures liberté libre libérer vérité mensonge miracle miracles victoire combat \
bataille promesse promesses cœur coeur âme seul seule solitude guérir guérison sauver sauvé sauve croix éternel éternité éternelle courage colère \
honte péché péchés abandonner abandonne abandonné brisé brisée tomber relever relève joie paix changer change décision choisir choisis rêve rêves \
échec réussite famille enfant enfants mère père dieu jésus christ esprit ténèbres lumière tempête fardeau valeur destin appel impossible \
aujourd'hui maintenant lève debout \
love loves grace forgive forgiveness forgiven hope faith life live alive death die dying fear afraid tears cry pain suffering suffer hurt wounds \
freedom free truth lie lies miracle victory battle fight promise promises heart soul alone lonely heal healing save saved cross eternal eternity \
courage anger shame sin sins abandon abandoned broken fall rise joy peace change decision choose dream dreams failure success family child children \
mother father god jesus christ spirit darkness light storm burden purpose calling impossible today now stand ";
/// Mots qui ne laissent pas de place au doute.
const SURE: &str = " jamais toujours personne rien aucun aucune tout tous chaque never always nobody nothing none everything everyone every ";
const YOU: &str = " tu toi te ton ta tes vous votre vos you your yours yourself ";
/// Ce qui concerne la salle, pas celui qui regardera.
const DULL: &str = " page pages cantique cantiques verset versets chapitre annonce annonces réunion réunions micro microphone diapositive écran \
asseoir asseyez veuillez bonjour bienvenue rappeler recueil bulletin numéro programme horaire offrande offrandes verse verses chapter hymn hymns announcement announcements slide slides seated \
welcome morning reminder number lundi mardi mercredi jeudi vendredi monday tuesday wednesday thursday friday ";
/// Une question, même quand l'écoute n'en a pas écrit le point.
const ASKS: [&str; 22] = [
    "pourquoi", "comment", "combien", "quand est", "qui est", "qui a", "qu est ce", "est ce", "que feras", "que ferais", "où est", "as tu", "es tu",
    "why", "how many", "how can", "what if", "what is", "what are", "do you", "are you", "have you",
];
const FILL: &str = " euh heu hum hein bah ben um uh erm hmm ";
/// Un passage qui commence ainsi dépend de ce qui précède.
const TIED: &str = " et donc alors parce car puis ensuite bon euh voilà bref aussi ou ainsi or il elle ils elles ça cela ceci lui leur celui celle \
ceux celles là enfin and so because then also or he she they it this that these those which well um uh anyway therefore ";
const AMEN: &str = " amen alléluia hallelujah ";

/// Les mots d'un texte, nus : « l'amour » en fait deux, « as-tu » aussi.
fn bare(s: &str) -> Vec<String> {
    let whole = |w: &str| matches!(w, "aujourd'hui");
    let low = s.to_lowercase().replace('’', "'");
    low.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .flat_map(|w| if whole(w) { vec![w] } else { w.split(|c: char| !c.is_alphanumeric()).collect() })
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn among(list: &str, w: &str) -> bool {
    list.split_whitespace().any(|x| x == w)
}

/// Une phrase, ou un souffle de parole quand on n'a pas de texte.
#[derive(Clone, Debug, Default)]
struct Line {
    /// Le rang de son premier mot : il ne change pas quand on retire un autre passage.
    at: usize,
    from: f64,
    to: f64,
    text: String,
    words: Vec<String>,
    /// Silence qui la suit, et vrai si la salle se fait entendre.
    after: f64,
    room: bool,
    /// Elle va jusqu'à son point.
    whole: bool,
    /// Ce qui suit n'est plus dans la vidéo.
    last: bool,
    cuts: Vec<[f64; 2]>,
    /// Force de la voix par rapport à ce qui l'entoure, en décibels.
    loud: f32,
    /// Une annonce, ou « prenez vos cantiques » : aucun short ne la contient.
    notice: bool,
    force: f32,
    why: Vec<Why>,
}

fn shorten(from: f64, to: f64, most: f64) -> Option<[f64; 2]> {
    (to - from > most).then_some([from + REST, to - REST])
}

/// Découpe le texte en phrases, sans ce que `keep` écarte.
fn lines(s: &Script, keep: &dyn Fn(usize) -> bool) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut now: Option<Line> = None;
    let mut close = |now: &mut Option<Line>, last: bool| {
        if let Some(mut l) = now.take() {
            l.last = last;
            l.words = bare(&l.text);
            out.push(l);
        }
    };
    for (i, b) in s.bits.iter().enumerate() {
        if !keep(i) {
            close(&mut now, true);
            continue;
        }
        if b.kind == K::Word {
            // Le blanc d'après la phrase a été vu : celle-ci en commence une autre.
            let new = b.text.trim().starts_with(char::is_uppercase);
            if now.as_ref().is_some_and(|l| l.whole || l.after > 0.7 && new || l.after > LOST || l.after > 0.0 && l.text.split(' ').count() > ENDLESS) {
                close(&mut now, false);
            }
            let l = now.get_or_insert_with(|| Line { at: i, from: b.from, ..Line::default() });
            if l.after > 0.0 {
                l.cuts.extend(shorten(l.to, b.from, PAUSE).filter(|_| !l.room));
                (l.after, l.room) = (0.0, false);
            }
            if !l.text.is_empty() {
                l.text.push(' ');
            }
            l.text.push_str(b.text.trim());
            (l.to, l.whole) = (b.to, ends(&b.text));
        } else if let Some(l) = &mut now {
            l.after += b.len();
            l.room |= b.kind == K::Noise;
        }
    }
    close(&mut now, true);
    // « Amen » dit par la salle n'est pas une phrase : c'est une réponse à celle d'avant.
    let mut i = 1;
    while i < out.len() {
        let answer = out[i].words.len() <= 3 && out[i].words.iter().any(|w| among(AMEN, w));
        if answer && !out[i - 1].last && !out[i - 1].words.iter().all(|w| among(AMEN, w)) {
            let a = out.remove(i);
            let p = &mut out[i - 1];
            p.cuts.extend(shorten(p.to, a.from, PAUSE).filter(|_| !p.room));
            p.cuts.extend(a.cuts);
            p.text = format!("{} {}", p.text, a.text);
            (p.to, p.after, p.last, p.room) = (a.to, a.after, a.last, true);
            p.whole = true;
        } else {
            i += 1;
        }
    }
    out
}

/// Les mêmes, d'après le son seul : ce qui se dit d'un souffle.
fn breaths(a: &Audio, db: &[f32], parts: &[[f64; 2]]) -> Vec<Line> {
    let at = |t: f64| ((t / STEP) as usize).min(db.len());
    let mut all: Vec<f32> = a.said().iter().flat_map(|s| &db[at(s[0])..at(s[1]).max(at(s[0]))]).copied().collect();
    all.sort_by(f32::total_cmp);
    let low = all.get(all.len() * 7 / 10).copied().unwrap_or(-20.0) - 16.0;
    let mut out: Vec<Line> = Vec::new();
    for p in parts {
        let mut first = true;
        for s in a.said().iter().map(|s| [s[0].max(p[0]), s[1].min(p[1])]).filter(|s| s[1] - s[0] > 0.1) {
            let prev = out.last_mut().filter(|_| !first);
            first = false;
            if let Some(l) = prev {
                let gap = s[0] - l.to;
                if gap < 0.6 {
                    l.to = s[1];
                    continue;
                }
                l.after = gap;
                // Musique, applaudissements, ou quelqu'un de loin : ce n'est pas un silence.
                let (x, y) = (at(l.to + 0.1), at(s[0] - 0.1).max(at(l.to + 0.1)));
                l.room = db[x..y].iter().filter(|v| **v > low).count() * 10 > y - x;
                l.last = false;
            }
            out.push(Line { from: s[0], to: s[1], whole: true, last: true, ..Line::default() });
        }
    }
    out
}

/// Ce que pèse chaque phrase.
fn weigh(all: &mut [Line], db: &[f32]) {
    let at = |t: f64| ((t / STEP) as usize).min(db.len());
    let level = |l: &Line| {
        let mut v: Vec<f32> = db[at(l.from)..at(l.to).max(at(l.from))].to_vec();
        v.sort_by(f32::total_cmp);
        v.get(v.len() * 7 / 10).copied().unwrap_or(-60.0)
    };
    let raw: Vec<f32> = all.iter().map(level).collect();
    // Comparée à ses voisines : le micro et la distance changent au long d'un culte.
    for i in 0..all.len() {
        let mut near: Vec<f32> = raw[i.saturating_sub(20)..(i + 21).min(raw.len())].to_vec();
        near.sort_by(f32::total_cmp);
        all[i].loud = raw[i] - near[near.len() / 2];
    }
    // « Pardonner, ce n'est pas… Pardonner, c'est… » : un vrai mot suffit, sinon il en faut deux.
    let opening = |l: &Line| l.words.iter().take(if l.words.first().is_some_and(|w| w.chars().count() > 4) { 1 } else { 2 }).cloned().collect::<Vec<_>>();
    let denies = |l: &Line| l.words.iter().any(|w| among(" pas non jamais not never ", w));
    let echo: Vec<(bool, bool)> = (0..all.len())
        .map(|i| {
            let o = opening(&all[i]);
            let same = |k: Option<usize>| k.and_then(|k| all.get(k)).filter(|l| !o.is_empty() && opening(l) == o);
            let twins = [same(i.checked_sub(1)), same(Some(i + 1))];
            (twins.iter().any(Option::is_some), twins.iter().flatten().any(|l| denies(l) != denies(&all[i])))
        })
        .collect();
    for (l, (echo, against)) in all.iter_mut().zip(echo) {
        let n = l.words.len() as f32;
        let mut f = 0.0;
        let mut why = Vec::new();
        let mut add = |on: bool, v: f32, w: Why| {
            if on {
                f += v;
                why.push(w);
            }
        };
        let count = |list: &str| l.words.iter().filter(|w| among(list, w)).count() as f32;
        let has = |w: &str| l.words.iter().any(|x| x == w);
        let start = format!("{} ", l.words.iter().take(4).cloned().collect::<Vec<_>>().join(" "));
        let asks = l.text.contains('?') || ASKS.iter().any(|a| start.starts_with(&format!("{a} ")));
        let turns = (has("pas") || has("non") || has("jamais") || has("plus")) && has("mais") || (has("not") || has("never") || l.text.contains("n't")) && has("but");
        let (strong, sure) = (count(STRONG), count(SURE));
        add(asks && n >= 3.0, 0.9, Why::Question);
        add(turns || against, 0.9, Why::Contrast);
        add(echo, 0.5, Why::Echo);
        // Dans une longue phrase, un mot fort se perd.
        let words = (strong * 0.45 + sure * 0.3).min(1.5) * (14.0 / n.max(14.0));
        add(words > 0.55, words, Why::Words);
        add(count(YOU) > 0.0, 0.35, Why::You);
        add(l.loud > 2.0, (l.loud / 5.0).min(1.3), Why::Loud);
        add(l.after >= 0.9 && l.after < 6.0 && !l.room, 0.45, Why::Hush);
        add(l.room && !l.words.is_empty(), 0.7, Why::Room);
        if (2.0..=14.0).contains(&n) {
            f += 0.5;
        } else if n > 30.0 {
            f -= 0.5;
        }
        // Un récit ou une explication, qui ne parle à personne en particulier.
        if n > 14.0 && why.iter().all(|w| matches!(w, Why::Hush | Why::Loud)) {
            f -= 0.6;
        }
        f -= 0.3 * l.words.iter().filter(|w| w.contains(|c: char| c.is_ascii_digit())).count() as f32;
        if words <= 0.55 {
            f += words;
        }
        f -= (-l.loud / 8.0).clamp(0.0, 0.6);
        l.notice = count(DULL) >= 2.0;
        f -= count(DULL) * 0.9 + count(FILL) * 0.3;
        (l.force, l.why) = (f, why);
    }
}

/// Ce qu'une phrase vaut pour commencer.
fn hook(l: &Line) -> f32 {
    let w = |i: usize| l.words.get(i).map_or("", |w| w.as_str());
    // « Et si… », « Il y a… », « Il faut… » se comprennent seuls.
    let free = matches!((w(0), w(1)), ("et", "si") | ("il", "y") | ("il", "faut") | ("il", "est") | ("and", "if") | ("it", "is"));
    let tied = among(TIED, w(0)) && !free;
    // Une question retient mieux que tout : on veut la réponse.
    let asks = l.why.contains(&Why::Question);
    l.force + if asks { 0.5 } else { 0.0 } - if tied { 1.6 } else { 0.0 } - if !l.words.is_empty() && l.words.len() < 3 { 0.6 } else { 0.0 }
}

/// Le meilleur passage qui commence à cette phrase.
fn best(all: &[Line], i: usize, secs: [f64; 2], most: f64) -> Option<(f32, usize)> {
    // Ce qui suit une question y répond : commencer là perd le sens.
    let answers = i > 0 && !all[i - 1].last && all[i - 1].why.contains(&Why::Question);
    let open = 1.3 * hook(&all[i]) - if answers { 0.7 } else { 0.0 };
    let mut long = 0.0;
    let mut forces: Vec<f32> = Vec::new();
    let mut top: Option<(f32, usize)> = None;
    for (j, l) in all.iter().enumerate().skip(i) {
        if l.notice {
            break;
        }
        if j > i {
            let p = &all[j - 1];
            // Une coupe, ou un long moment où personne ne parle : le passage s'arrête là.
            if p.last || l.from - p.to > 8.0 {
                break;
            }
            let gap = l.from - p.to;
            long += if p.room { gap } else { shorten(p.to, l.from, most).map_or(gap, |c| gap - (c[1] - c[0])) };
        }
        long += l.to - l.from - l.cuts.iter().map(|c| c[1] - c[0]).sum::<f64>();
        forces.push(l.force);
        if long > secs[1] {
            break;
        }
        if long < secs[0] * SHORTER {
            continue;
        }
        let mut by = forces.clone();
        by.sort_by(|a, b| b.total_cmp(a));
        let peak = by.iter().take(3).sum::<f32>() / by.len().min(3) as f32;
        // Chaque seconde compte : un bon début et une bonne fin ne rachètent pas un milieu qui ennuie.
        let (mut sum, mut time) = (0.0, 0.0);
        for l in &all[i..=j] {
            let t = (l.to - l.from) as f32;
            (sum, time) = (sum + t * (l.force.min(2.0) - if l.force < 0.2 { 1.0 } else { 0.0 }), time + t);
        }
        let mean = sum / time.max(0.1);
        let mut end = 0.3 * l.force + if l.after >= 0.7 || l.last { 0.5 } else { 0.0 } + if l.room { 0.3 } else { 0.0 };
        if !l.whole {
            end -= 1.2;
        }
        // Une question laissée sans réponse.
        if l.why.contains(&Why::Question) {
            end -= 0.5;
        }
        // La suite s'accroche à ce qui vient d'être dit : l'idée n'est pas finie.
        if all.get(j + 1).is_some_and(|n| !l.last && matches!(n.words.first().map(String::as_str), Some("parce" | "car" | "because"))) {
            end -= 0.6;
        }
        // Un peu court vaut mieux qu'allongé avec ce qui n'apporte rien.
        let lack = (1.0 - long / secs[0]).max(0.0) as f32 * 2.5;
        let score = open + 0.5 * peak + 2.5 * mean + end - lack;
        if top.is_none_or(|t| score > t.0) {
            top = Some((score, j));
        }
    }
    top
}

fn clip(all: &[Line], (i, j): (usize, usize), score: f32, most: f64) -> Clip {
    let part = &all[i..=j];
    let mut cuts = Vec::new();
    for (k, l) in part.iter().enumerate() {
        cuts.extend(&l.cuts);
        if let Some(n) = part.get(k + 1).filter(|_| !l.room) {
            cuts.extend(shorten(l.to, n.from, most));
        }
    }
    let text = part.iter().map(|l| l.text.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    // « Écoute. » seul n'annonce rien : la phrase d'après l'accompagne.
    let hook = match part {
        [a, b, ..] if a.words.len() < 3 => format!("{} {}", a.text, b.text),
        _ => part[0].text.clone(),
    };
    // Les raisons qui reviennent le plus, celles de l'accroche d'abord.
    let weight = |w: &Why| {
        let n = part.iter().filter(|l| l.why.contains(w)).count() * 2 + if part[0].why.contains(w) { 5 } else { 0 };
        // Presque toutes les phrases en ont : cela dit peu de chose.
        if matches!(w, Why::Hush | Why::You) { n / 3 } else { n }
    };
    let mut why: Vec<Why> = part.iter().flat_map(|l| l.why.iter().copied()).collect();
    why.sort();
    why.dedup();
    why.sort_by_key(|w| std::cmp::Reverse(weight(w)));
    why.truncate(3);
    let (a, b) = (&part[0], &part[part.len() - 1]);
    Clip { from: a.from, to: b.to + b.after.min(0.4), cuts, hook: hook.trim().into(), text, why, score, mended: Vec::new(), note: String::new(), tags: Vec::new() }
}

fn choose(mut all: Vec<Line>, db: &[f32], secs: [f64; 2], most: f64) -> Vec<Clip> {
    weigh(&mut all, db);
    let mut found: Vec<(f32, usize, usize)> = (0..all.len()).filter_map(|i| best(&all, i, secs, most).map(|(s, j)| (s, i, j))).collect();
    let spoken: f64 = all.iter().map(|l| l.to - l.from).sum();
    let many = ((spoken / EACH).round() as usize).clamp(FEW, MANY);
    let mut out: Vec<Clip> = Vec::new();
    while out.len() < many {
        // À force égale, un autre moment de la prédication.
        let worth = |f: &(f32, usize, usize)| {
            let (a, b) = (all[f.1].from, all[f.2].to);
            f.0 - if out.iter().any(|c| a < c.to + NEAR && b > c.from - NEAR) { 0.8 } else { 0.0 }
        };
        let Some(f) = found.iter().max_by(|a, b| worth(a).total_cmp(&worth(b))).copied() else { break };
        // Mieux vaut trois bons passages que dix moyens.
        let top = out.first().map_or(f.0, |c| c.score);
        if !out.is_empty() && f.0 < top * if out.len() < FEW { 0.2 } else { 0.4 } {
            break;
        }
        let c = clip(&all, (f.1, f.2), f.0, most);
        found.retain(|g| all[g.1].from >= c.to - 1e-6 || all[g.2].to <= c.from + 1e-6);
        out.push(c);
    }
    out
}

/// Les passages les plus forts d'un texte, du meilleur au moins bon. `keep` : ce qui est encore dans la vidéo.
pub fn find(s: &Script, a: &Audio, secs: [f64; 2], keep: &dyn Fn(usize) -> bool) -> Vec<Clip> {
    let keep = spoken(s, a.sung(), keep);
    let mut all = choose(lines(s, &keep), &levels(a), secs, PAUSE);
    // Un couplet trop court pour être repéré à part : presque rien ne s'y entend comme une parole.
    // Une voix trop étouffée pour s'y fier partout ne compte pas.
    let said = |from: f64, to: f64| a.said().iter().map(|s| (s[1].min(to) - s[0].max(from)).max(0.0)).sum::<f64>() / (to - from).max(0.1);
    if said(0.0, a.duration()) > 0.3 {
        all.retain(|c| said(c.from, c.to) > 0.3);
    }
    all
}

/// `keep`, sans ce que l'écoute a cru entendre pendant un chant : elle y invente des mots.
fn spoken<'a>(s: &'a Script, sung: &'a [[f64; 2]], keep: &'a dyn Fn(usize) -> bool) -> impl Fn(usize) -> bool + 'a {
    move |i| {
        let t = (s.bits[i].from + s.bits[i].to) / 2.0;
        keep(i) && !sung.iter().any(|p| t >= p[0] && t < p[1])
    }
}

/// Les mêmes, à la voix seule, quelle que soit la langue. `parts` : ce qu'on entend dans la vidéo.
pub fn find_by_ear(a: &Audio, secs: [f64; 2], parts: &[[f64; 2]]) -> Vec<Clip> {
    let db = levels(a);
    // Un chant n'est pas une parole.
    let mut out: Vec<[f64; 2]> = Vec::new();
    for p in parts {
        let mut from = p[0];
        for s in a.sung().iter().filter(|s| s[1] > p[0] && s[0] < p[1]) {
            out.push([from, s[0]]);
            from = s[1];
        }
        out.push([from, p[1]]);
    }
    out.retain(|p| p[1] > p[0]);
    choose(breaths(a, &db, &out), &db, secs, PAUSE_BLIND)
}

/// Les phrases d'un texte : le rang du premier mot, et la fin.
pub(crate) fn sentences(s: &Script, keep: &dyn Fn(usize) -> bool) -> Vec<(usize, f64)> {
    lines(s, keep).into_iter().map(|l| (l.at, l.to)).collect()
}

/// Par quoi commence la demande : elle se reconnaît si on la recolle à la place de la réponse.
const ASK: &str = "Voici ce qui est dit dans une vidéo, phrase par phrase.";
/// Le plus long passage qu'on accepte d'une IA, en secondes.
const LONGEST: f64 = 180.0;

/// La demande à donner à une IA : ce qui est dit, phrase par phrase avec un numéro, et comment répondre. `sung` : où
/// l'on chante.
pub fn question(s: &Script, sung: &[[f64; 2]], secs: [f64; 2], keep: &dyn Fn(usize) -> bool) -> String {
    let keep = spoken(s, sung, keep);
    let all = lines(s, &keep);
    let spoken: f64 = all.iter().map(|l| l.to - l.from).sum();
    let many = ((spoken / EACH).round() as usize).clamp(FEW, MANY);
    let mut out = format!(
        "{ASK} Le numéro de la phrase est entre crochets, puis le moment où elle commence.\n\n\
         Choisis jusqu'à {many} passages qui feraient les meilleures vidéos courtes pour les réseaux sociaux. Chaque passage :\n\
         - est une suite de phrases sans trou, de {} à {} secondes environ ;\n\
         - se comprend seul, sans rien savoir du reste ;\n\
         - commence par une phrase qui donne envie d'écouter ;\n\
         - porte une idée complète et finit sur une vraie fin : une question garde sa réponse, un récit sa conclusion ;\n\
         - respecte ce que la personne veut dire : ne prends pas une phrase qui dirait autre chose hors de son contexte.\n\
         Évite les annonces, les salutations et les consignes à la salle. Mieux vaut peu de bons passages que beaucoup de moyens. \
         Le texte a été écrit par un logiciel qui écoute : quelques mots peuvent être faux.\n\n\
         Réponds seulement avec une ligne par passage, le meilleur d'abord, sous cette forme : numéro de la première phrase, tiret, \
         numéro de la dernière phrase, barre verticale, titre court, barre verticale, une ou deux phrases pour présenter la vidéo sur les réseaux sociaux, \
         barre verticale, trois à cinq mots-clés séparés par des virgules. Tout dans la langue de la vidéo. Les phrases \
         disent seulement ce que la personne dit vraiment, avec des mots simples, sans émoji. Par exemple :\n\
         120-164 | Tu n'es jamais seul | Quand tout le monde part, quelqu'un reste. Un message pour ceux qui traversent une tempête. | espoir, courage, foi\n\n\
         Ensuite, pour les phrases de ces passages où le logiciel a mal entendu un mot, ajoute une ligne qui commence par le \
         signe égal, avec la phrase entière corrigée. Par exemple :\n\
         =120 | Pourquoi as-tu encore peur ?\n{}\n\nLe texte :\n",
        secs[0], secs[1], mend::RULES
    );
    for l in &all {
        let t = l.from as u32;
        out += &format!("[{}] ({}:{:02}) {}\n", l.at, t / 60, t % 60, l.text);
    }
    out
}

/// Une ligne de réponse.
struct Told {
    from: usize,
    to: usize,
    title: String,
    note: String,
    tags: Vec<String>,
}

/// « 12-18 | Titre | Présentation | mots, clés », avec ce que les IA mettent autour : puces, gras, tableau, crochets, heure.
fn told(row: &str) -> Option<Told> {
    let row = row.replace(['*', '`', '[', ']', '#'], "");
    let row = row.trim_start_matches(|c: char| !c.is_ascii_digit());
    // « 1. 12-18 | … » : le premier nombre ne fait que compter.
    let row = match row.split_once(['.', ')']) {
        Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit()) => rest.trim_start_matches(|c: char| !c.is_ascii_digit()),
        _ => row,
    };
    let (span, title) = row.split_once('|')?;
    let span = span.to_lowercase().replace('à', "-").replace(['–', '—', '−', '‑'], "-");
    let (a, b) = match span.split_once('-') {
        Some((a, b)) => (a.trim().parse().ok()?, b.trim().parse().ok()?),
        None => (span.trim().parse().ok()?, span.trim().parse().ok()?),
    };
    let bare = |t: &str, most: usize| t.trim_matches(|c: char| c.is_whitespace() || "\"“”«»".contains(c)).chars().take(most).collect::<String>();
    let mut cells = title.split('|').map(str::trim).filter(|t| !t.is_empty());
    let (title, note, tags) = (cells.next().unwrap_or(""), cells.next().unwrap_or(""), cells.next().unwrap_or(""));
    Some(Told { from: a, to: b, title: bare(title, 90), note: bare(note, 500), tags: crate::post::tags(tags) })
}

/// « =120 | Phrase corrigée ».
fn mends(row: &str) -> bool {
    row.trim_start_matches(['-', '*', '•', '`', '|', ' ']).starts_with('=')
}

/// Les passages qu'une IA a choisis, d'après sa réponse à `question`, et les mots qu'elle corrige dans cette voix.
pub fn answer(of: Source, s: &Script, a: &Audio, said: &str, keep: &dyn Fn(usize) -> bool) -> Result<(Vec<Clip>, Vec<Fix>), String> {
    if said.contains(ASK) {
        return Err("C'est le texte à envoyer à l'IA, pas sa réponse. Colle-le chez elle, puis copie ce qu'elle répond.".into());
    }
    let keep = spoken(s, a.sung(), keep);
    let mut all = lines(s, &keep);
    weigh(&mut all, &levels(a));
    let rows: Vec<_> = said.lines().filter(|l| !mends(l)).filter_map(told).collect();
    if rows.is_empty() {
        return Err("Je ne trouve pas de passage dans ce texte. Copie toute la réponse de l'IA, puis colle-la ici.".into());
    }
    // Une correction douteuse ne passe pas toute seule.
    let mut fixes: Vec<(usize, Fix)> = Vec::new();
    for (n, t) in said.lines().filter(|l| mends(l)).filter_map(mend::numbered) {
        let Some(l) = all.iter_mut().find(|l| l.at == n).filter(|_| fixes.iter().all(|f| f.0 != n)) else { continue };
        let old = mend::said(of, s, l.at, l.to);
        let t = mend::unquote(&t, &l.text).to_string();
        if let Some(f) = Fix::new(old, &t).filter(|f| f.doubt.is_none()) {
            l.text = f.text.clone();
            fixes.push((n, f));
        }
    }
    let mut out: Vec<Clip> = Vec::new();
    for Told { from, to, title, note, tags } in rows {
        let find = |n: usize| all.iter().position(|l| l.at == n);
        let (Some(i), Some(j)) = (find(from), find(to)) else { continue };
        // Deux morceaux que le montage a séparés ne se suivent plus.
        if j < i || all[i..j].iter().any(|l| l.last) {
            continue;
        }
        let mut c = clip(&all, (i, j), 0.0, PAUSE);
        if c.secs() > LONGEST || out.iter().any(|o| (o.from, o.to) == (c.from, c.to)) {
            continue;
        }
        if !title.is_empty() {
            c.hook = title;
        }
        (c.why, c.note, c.tags) = (vec![Why::Sense], note, tags);
        let own = fixes.iter().filter(|(n, _)| (all[i].at..=all[j].at).contains(n));
        c.mended = own.map(|(_, f)| [f.phrase.text(), f.text.clone()]).collect();
        out.push(c);
        if out.len() == MANY {
            break;
        }
    }
    if out.is_empty() {
        return Err("Les passages de cette réponse ne vont pas avec cette vidéo. Copie le texte de nouveau et refais la demande.".into());
    }
    Ok((out, fixes.into_iter().map(|f| f.1).collect()))
}

impl Project {
    /// Le short que devient ce passage : un projet vertical à part, qui montre le même fichier.
    pub fn short(&self, of: Source, c: &Clip, name: &str) -> Option<Project> {
        let (w, h) = Aspect::Tall.size();
        let mut p = Project::fresh(Aspect::Tall);
        p.name = name.into();
        p.fps = self.fps;
        let care = self.care.get(&of.file()).copied().unwrap_or_default();
        let own = match of {
            Source::Video(id) => {
                let v = self.videos.get(&id)?;
                let to = c.to.min(v.duration);
                let asset = p.keep_video(v.clone());
                let (iw, ih) = (v.width as f32, v.height as f32);
                let k = (w as f32 / iw).max(h as f32 / ih);
                let mut kind = ImageProps::new(asset, vec2(iw * k, ih * k));
                // Le calque d'origine qui montre ce moment, pour son image et ses couleurs.
                let shows = |l: &&Layer| matches!(&l.kind, Kind::Image(i) if i.asset == id && i.video.is_some());
                let here = |l: &&Layer| l.take().is_some_and(|t| (t.from - 1e-3..t.source(l.len(), v.duration)).contains(&c.from));
                let all = self.every();
                let from = all.iter().copied().filter(shows).find(here).or(all.iter().copied().find(shows));
                let mut take = Take { from: c.from, ..Take::default() };
                let mut title = v.name.clone();
                if let Some(l) = from
                    && let Kind::Image(i) = &l.kind
                {
                    (kind.look, kind.steady, kind.neat, kind.grade) = (i.look.clone(), i.steady, i.neat.clone(), i.grade.clone());
                    kind.center = i.center.clone();
                    title = l.name.clone();
                    if let Some(t) = l.take().filter(|t| !t.muted && !t.volume.animated() && t.volume.v > 0.0) {
                        take.volume = t.volume.clone();
                    }
                }
                kind.center.get_or_insert_with(Center::default);
                kind.video = Some(take);
                p.luts = self.luts.clone();
                let l = p.new_id();
                let mut l = Layer::new(l, &title, Kind::Image(kind), 0.0, to - c.from);
                l.pos = vec2(w as f32 / 2.0, h as f32 / 2.0).into();
                p.scenes[0].layers.push(l);
                Source::Video(asset)
            }
            Source::Sound(id) => {
                let a = self.audios.get(&id)?;
                let to = c.to.min(a.duration());
                let long = to - c.from;
                // Rien à voir : un fond sobre, où les mots prennent toute la place.
                let back = p.new_id();
                let kind = Kind::Shape(ShapeProps::new(ShapeKind::Rect, w as f32, h as f32));
                let mut l = Layer::new(back, "Fond", kind, 0.0, long);
                l.pos = vec2(w as f32 / 2.0, h as f32 / 2.0).into();
                l.fill = Fill::solid(Color::hex(0x141A38));
                p.scenes[0].layers.push(l);
                let asset = p.keep_audio(a.clone());
                let n = p.new_id();
                let mut s = Sound::new(n, asset, a, 0.0);
                (s.offset, s.len, s.looped, s.voice) = (c.from, long, false, true);
                if let Some(o) = self.sounds.iter().find(|s| s.audio == id) {
                    s.name = o.name.clone();
                }
                p.sounds.push(s);
                Source::Sound(asset)
            }
        };
        if care != crate::Care::NONE {
            p.care.insert(own.file(), care);
        }
        p.fit_length();
        if !c.cuts.is_empty() {
            _ = p.cut_voice(own, &c.cuts);
        }
        punch(&mut p.scenes[0].layers);
        if let Some(s) = self.script_of(of).filter(|_| !c.text.is_empty()) {
            p.scripts.insert(own.file(), s.clone());
            let words: Vec<_> = s.words().into_iter().filter(|w| w.from < c.to + 20.0 && w.to > c.from - 20.0).collect();
            p.caption_words(own, &words);
            let mut look = Look::new(Style::Stack, w, h);
            if matches!(of, Source::Sound(_)) {
                look.y = 0.5;
            }
            p.restyle(look);
        }
        Some(p)
    }
}

/// Change un peu le cadre d'un morceau à l'autre.
fn punch(all: &mut [Layer]) {
    let mut close = false;
    let mut films: Vec<&mut Layer> = all.iter_mut().filter(|l| l.take().is_some()).collect();
    films.sort_by(|a, b| a.start.total_cmp(&b.start));
    for (i, l) in films.into_iter().enumerate() {
        // Un morceau trop bref garde le cadre d'avant : un cadre qui clignote fatigue.
        close = if i > 0 && l.len() >= LEAST_PUNCH { !close } else { close };
        let k = if close { PUNCH } else { 1.0 };
        l.scale = vec2(k, k).into();
    }
}

/// Un nom court, tiré de l'accroche : de quoi reconnaître le short parmi ses fichiers.
pub fn name_of(c: &Clip, n: usize) -> String {
    let mut out = format!("Short {n}");
    for (i, w) in c.hook.split_whitespace().take(7).enumerate() {
        if out.chars().count() + w.chars().count() > 52 {
            break;
        }
        out += if i == 0 { " - " } else { " " };
        out += w;
    }
    out.trim_end_matches(|c: char| !c.is_alphanumeric() && c != ')').within_name()
}

trait Named {
    fn within_name(&self) -> String;
}

impl Named for str {
    /// Sans ce qu'un nom de fichier refuse.
    fn within_name(&self) -> String {
        self.chars().filter(|c| !matches!(c, '?' | '!' | ':' | '"' | '«' | '»' | '/' | '\\' | '*' | '<' | '>' | '|')).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Bit;
    use std::sync::Arc;

    const ALL: &dyn Fn(usize) -> bool = &|_| true;

    /// Une voix où chaque mot dure 0,35 s. « | » : silence d'une seconde et demie ; « ~ » : la salle. Un mot en
    /// capitales est dit fort.
    const V: Source = Source::Sound(1);

    fn speech(text: &str) -> (Script, Audio) {
        let (mut bits, mut pcm, mut t) = (Vec::new(), vec![[0i16; 2]; 80], 0.0);
        const SPEED: u32 = 8000;
        for w in text.split_whitespace() {
            let (kind, long, loud) = match w {
                "|" => (K::Hush, 1.5, 0.0),
                "~" => (K::Noise, 1.5, 3000.0),
                w if w.len() > 3 && w.chars().all(|c| !c.is_lowercase()) => (K::Word, 0.35, 16000.0),
                _ => (K::Word, 0.35, 5000.0),
            };
            for i in 0..(long * SPEED as f64) as usize {
                let v = ((i as f32 * 0.12).sin() * loud) as i16;
                pcm.push([v, v]);
            }
            let text = if kind == K::Word { w.to_lowercase() } else { String::new() };
            bits.push(Bit { kind, text, from: t, to: t + long, said: [t, t + long] });
            t += long;
        }
        (Script { span: [0.0, t], bits }, Audio::decode("voix", crate::audio::wav(&pcm, SPEED)).unwrap())
    }

    const DRY: &str = "Le bâtiment a été construit avec des briques rouges par les ouvriers du village voisin pendant la saison sèche. ";

    fn sermon() -> String {
        let dry = DRY.repeat(6);
        let one = "Pourquoi as-tu encore peur ? | Dieu ne regarde pas ton passé, mais il voit ton cœur. | Il ne t'a JAMAIS ABANDONNÉ. ~ \
            Tu peux tomber sept fois, la grâce te relève toujours. | Lève-toi aujourd'hui. |";
        let two = "L'amour n'est pas une émotion, mais une décision. | L'amour pardonne. L'amour reste quand tout le monde part. | \
            Choisis d'aimer, même quand personne ne te regarde. |";
        format!("Ouvrez vos cantiques à la page vingt. {dry} {one} {dry} {dry} {two} {dry}")
    }

    #[test]
    fn it_finds_the_strong_passages_and_leaves_the_dull_ones() {
        let (s, a) = speech(&sermon());
        let all = find(&s, &a, [10.0, 22.0], ALL);
        assert_eq!(all.len(), 3, "{all:#?}");
        let hooks: Vec<&str> = all[..2].iter().map(|c| c.hook.as_str()).collect();
        assert!(hooks.contains(&"pourquoi as-tu encore peur ?") && hooks.iter().any(|h| h.starts_with("l'amour")), "{hooks:?}");
        assert!(all.iter().all(|c| !c.text.contains("cantiques") && c.secs() >= 6.0 && c.secs() <= 22.5));
        let (s, a) = speech("Dieu t'aime. Il ne t'oublie jamais. La réunion aura lieu mardi. Tu n'es pas seul. Lève-toi.");
        assert!(find(&s, &a, [5.0, 20.0], ALL).iter().all(|c| !c.text.contains("réunion")));
        let fear = all.iter().find(|c| c.hook.contains("peur")).unwrap();
        assert!(fear.why.contains(&Why::Question), "{:?}", fear.why);
        assert!(fear.text.trim_end().ends_with('.'));
    }

    #[test]
    fn passages_never_overlap_and_start_and_end_on_whole_sentences() {
        let (s, a) = speech(&sermon());
        for (secs, _) in LENGTHS {
            let mut all = find(&s, &a, secs, ALL);
            all.sort_by(|a, b| a.from.total_cmp(&b.from));
            assert!(!all.is_empty());
            assert!(all.windows(2).all(|w| w[0].to <= w[1].from + 1e-6));
            for c in &all {
                assert!(c.text.trim_end().ends_with(['.', '?']), "{}", c.text);
                assert!(c.cuts.iter().all(|x| x[0] > c.from && x[1] < c.to && x[1] > x[0]));
                assert!(c.cuts.windows(2).all(|w| w[0][1] < w[1][0]));
            }
        }
    }

    #[test]
    fn a_passage_does_not_lean_on_what_came_before() {
        let (s, a) = speech("Et donc il avait tout perdu, sa famille et sa foi. Dieu ne t'oublie jamais, même dans la douleur. Il marche avec toi chaque jour. Tu n'es pas seul.");
        let c = &find(&s, &a, [5.0, 20.0], ALL)[0];
        assert!(c.hook.starts_with("dieu"), "{}", c.hook);
    }

    #[test]
    fn long_silences_are_shortened_but_not_the_answer_of_the_room() {
        let (s, a) = speech("Dieu est là. | Il ne t'a pas oublié. ~ Tu comptes pour lui.");
        let c = &find(&s, &a, [3.0, 20.0], ALL)[0];
        assert_eq!(c.cuts.len(), 1);
        assert!((c.cuts[0][1] - c.cuts[0][0] - (1.5 - 2.0 * REST)).abs() < 1e-6);
        assert!((c.secs() - (c.to - c.from) + 1.5 - 2.0 * REST).abs() < 1e-6);
    }

    #[test]
    fn what_was_cut_from_the_video_stays_out() {
        let (s, a) = speech(&sermon());
        let gone = s.bits.iter().position(|b| b.text == "peur").unwrap();
        let all = find(&s, &a, [10.0, 22.0], &|i| i != gone);
        let t = s.bits[gone].mid();
        assert!(all.iter().all(|c| !(c.from..c.to).contains(&t)));
    }

    #[test]
    fn strange_texts_do_not_break_anything() {
        for t in ["", "|", "~ ~", "amen. amen. amen.", "oui.", "? ! …", &"mot ".repeat(400), "amen |"] {
            let (s, a) = speech(t);
            for (secs, _) in LENGTHS {
                let all = find(&s, &a, secs, ALL);
                assert!(all.iter().all(|c| c.from.is_finite() && c.to > c.from));
                find_by_ear(&a, secs, &[[0.0, a.duration()]]);
            }
            find(&s, &a, [15.0, 30.0], &|_| false);
        }
        // Sans un seul point, il reste des passages.
        let (s, a) = speech(&"dieu aime le monde | ".repeat(40));
        assert!(!find(&s, &a, [15.0, 30.0], ALL).is_empty());
    }

    #[test]
    fn a_language_it_cannot_write_is_found_by_ear() {
        let a = Audio::decode("voix", include_bytes!("../tests/voix/francais.ogg").to_vec()).unwrap();
        let d = a.duration();
        let all = find_by_ear(&a, [d * 0.3, d], &[[0.0, d]]);
        assert!(!all.is_empty());
        assert!(all[0].hook.is_empty() && all[0].text.is_empty() && all[0].to <= d + 0.5);
        assert_eq!(name_of(&all[0], 2), "Short 2");
    }

    #[test]
    fn a_short_is_a_tall_project_of_its_own() {
        let (s, a) = speech(&sermon());
        let a = Arc::new(a);
        let mut p = Project::fresh(Aspect::Wide);
        let id = p.keep_audio(a.clone());
        let n = p.new_id();
        p.sounds.push(Sound::new(n, id, &a, 0.0));
        p.fit_length();
        p.scripts.insert(id, Arc::new(s));
        let before = p.clone();
        let of = Source::Sound(id);
        for c in find(p.script_of(of).unwrap(), &a, [10.0, 22.0], ALL) {
            let q = p.short(of, &c, "essai").unwrap();
            assert_eq!((q.width, q.height), Aspect::Tall.size());
            assert!((q.duration() - c.secs()).abs() < 0.05, "{} {}", q.duration(), c.secs());
            let seen: String = q.subtitles().iter().map(|s| s.text.to_lowercase() + " ").collect();
            let first = bare(&c.hook)[0].clone();
            assert!(bare(&seen).contains(&first), "{seen}");
            assert_eq!(q.care.len(), 1);
            // Il s'enregistre et se rouvre tel quel.
            let back = Project::from_json(&q.to_json().unwrap()).unwrap();
            assert!((back.duration() - q.duration()).abs() < 1e-6 && back.subtitles().len() == q.subtitles().len());
        }
        assert_eq!(p, before);
    }

    #[test]
    fn an_ai_chooses_by_number() {
        let (s, a) = speech("Bonjour à tous. Pourquoi as-tu peur ? | Dieu est là. Il ne dort pas. Merci.");
        let q = question(&s, &[], LENGTHS[0].0, ALL);
        assert!(q.contains("[3] (0:01) pourquoi as-tu peur ?") && q.contains("15 à 30 secondes") && !q.contains("  "), "{q}");
        let n: Vec<usize> = q.lines().filter_map(|l| l.strip_prefix('[')?.split_once(']')?.0.parse().ok()).collect();
        assert_eq!(n.len(), 5, "{q}");
        let row = format!("{}-{}", n[1], n[3]);
        for said in [
            format!("{row} | N'aie pas peur"),
            format!("Voici 3 passages de 15 à 30 secondes :\n\n1. **{row}** | « N'aie pas peur »\n\nBonne vidéo !"),
            format!("| Phrases | Titre |\n|---|---|\n| [{}] – [{}] | N'aie pas peur |", n[1], n[3]),
            format!("- {} à {} | N'aie pas peur | 20 s\n{row} | Le même\n900-950 | Ailleurs", n[1], n[3]),
        ] {
            let c = answer(V, &s, &a, &said, ALL).unwrap().0;
            assert_eq!(c.len(), 1, "{said}");
            assert_eq!((c[0].hook.as_str(), c[0].why.as_slice()), ("N'aie pas peur", &[Why::Sense][..]), "{said}");
            assert!(c[0].text.starts_with("pourquoi") && c[0].text.ends_with("dort pas.") && c[0].cuts.len() == 1, "{:?}", c[0]);
        }
        // Elle corrige aussi des mots, mais pas ce qui change le sens.
        let said = format!("{row} | X\n\n={} | Pourquoi as-tu si peur ?\n- ={} | Il dort.", n[1], n[3]);
        let (c, f) = answer(V, &s, &a, &said, ALL).unwrap();
        assert!(c.len() == 1 && f.len() == 1 && c[0].mended.len() == 1, "{f:?}");
        assert!(c[0].text.starts_with("Pourquoi as-tu si peur ?") && c[0].text.ends_with("dort pas."), "{}", c[0].text);
        // Une seule phrase, et l'ordre de l'IA.
        let c = answer(V, &s, &a, &format!("{0}-{0} | B\n{1} | A", n[3], n[1]), ALL).unwrap().0;
        assert!(c.len() == 2 && c[0].hook == "B" && c[1].hook == "A");
        for bad in ["", "Je ne peux pas.", "Entre 15 et 30 secondes | oui", "18-12 | à l'envers", "99999999999999999999999-3 | trop", &q] {
            assert!(answer(V, &s, &a, bad, ALL).is_err(), "{bad}");
        }
        // Retirer un passage ne change pas le numéro des autres, et rien n'enjambe le trou.
        let (gone, end) = (n[2], n[3]);
        let keep = |i: usize| !(gone..end).contains(&i);
        assert!(answer(V, &s, &a, &format!("{row} | X"), &keep).is_err());
        assert_eq!(answer(V, &s, &a, &format!("{0}-{0} | X", n[3]), &keep).unwrap().0[0].text, "il ne dort pas.");
    }

    #[test]
    fn a_name_fits_in_a_file() {
        let c = Clip { from: 0.0, to: 1.0, cuts: vec![], hook: "« Pourquoi as-tu encore peur : de quoi ? »".into(), text: String::new(), why: vec![], score: 0.0, mended: vec![], note: String::new(), tags: vec![] };
        assert_eq!(name_of(&c, 1), "Short 1 - Pourquoi as-tu encore peur de");
    }

    #[test]
    fn the_frame_changes_from_one_piece_to_the_next() {
        let film = |a: f64, b: f64| {
            let k = ImageProps { video: Some(Take::default()), ..ImageProps::new(1, vec2(10.0, 10.0)) };
            Layer::new(a as u64, "", Kind::Image(k), a, b)
        };
        let mut all = vec![film(0.0, 4.0), film(4.0, 5.0), film(5.0, 9.0), film(9.0, 12.0)];
        punch(&mut all);
        assert_eq!(all.iter().map(|l| l.scale.v.x).collect::<Vec<_>>(), [1.0, 1.0, PUNCH, 1.0]);
    }

    #[test]
    fn an_ai_also_writes_what_to_post() {
        let t = told("| **3-5** | « Lève-toi » | Un message simple. | #foi, confiance en Dieu |").unwrap();
        assert_eq!((t.from, t.to, &*t.title, &*t.note), (3, 5, "Lève-toi", "Un message simple."));
        assert_eq!(t.tags, ["foi", "ConfianceEnDieu"]);
        let t = told("3-5 | Lève-toi").unwrap();
        assert!(t.title == "Lève-toi" && t.note.is_empty() && t.tags.is_empty());
    }

    #[test]
    fn a_dressed_short() {
        use crate::dress::Dress;
        let (s, a) = speech(&sermon());
        let a = Arc::new(a);
        let mut p = Project::fresh(Aspect::Wide);
        let asset = p.keep_audio(a.clone());
        let id = p.new_id();
        p.sounds.push(Sound::new(id, asset, &a, 0.0));
        p.fit_length();
        let of = Source::Sound(asset);
        p.scripts.insert(asset, Arc::new(s.clone()));
        let c = find(&s, &a, LENGTHS[0].0, ALL).remove(0);
        let bare = p.short(of, &c, "essai").unwrap();
        let d = Dress { speaker: "Hery".into(), ..Dress::zurcher() };
        let q = bare.dressed(&d, "Pourquoi as-tu encore peur ?");
        let (long, all) = (q.duration(), q.subtitles());
        assert!(long > bare.duration() + 2.0 && long < bare.duration() + 4.0, "{long}");
        // Les mots attendent le départ du grand titre, et aucun ne déborde sur la fin.
        assert!(all[0].start > 2.0 && all.last().unwrap().end <= bare.duration() + 0.9);
        let last = |p: &Project| p.subtitles().last().unwrap().text.split(' ').next_back().unwrap().to_string();
        assert_eq!(last(&q), last(&bare));
        let names: Vec<&str> = q.scenes[0].layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Fond", "Ombre", "Trait", "Titre du début", "Bandeau", "Titre", "Logo", "Maison", "Nom", "Phrase de fin"]);
        // L'image ne s'arrête jamais avant que le bandeau ait tout couvert.
        let band = q.scenes[0].layers.iter().find(|l| l.name == "Bandeau").unwrap();
        let Kind::Shape(z) = &band.kind else { panic!() };
        let full = z.size.keys.last().unwrap();
        assert!(full.v.y == 1920.0 && band.start + full.t <= q.scenes[0].layers[0].end + 0.11, "{full:?}");
        // Sans vidéo, la couverture est toute en couleur ; aucun son, rien qui bouge.
        let v = bare.cover(&d, "Lève-toi", 3.0);
        assert!(v.sounds.is_empty() && v.subtitles().is_empty() && v.poses(&|| true).is_empty());
        assert_eq!(v.scenes[0].layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Couleur", "Titre", "Logo", "Nom", "Nom"]);
        let c = bare.dressed(&Dress { channel: "UAZ Média".into(), ..d.clone() }, "Lève-toi");
        assert!(c.scenes[0].layers.iter().any(|l| matches!(&l.kind, Kind::Text(t) if t.text == "UAZ Média")));
        // Sans titre ni nom, il reste un bandeau mince, et les mots commencent tout de suite.
        let n = bare.dressed(&Dress { logo: None, house: "".into(), ending: " ".into(), ..d.clone() }, "  ");
        assert_eq!(n.scenes[0].layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Fond", "Bandeau", "Nom"]);
        assert!(n.subtitles()[0].start < 1.0);
        let back = Project::from_json(&q.to_json().unwrap()).unwrap();
        assert!(back == q);
    }
}
