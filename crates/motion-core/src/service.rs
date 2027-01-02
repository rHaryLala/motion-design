//! Un long enregistrement, un culte par exemple, et ses parties : les chants, ceux qui parlent, et celui qui parle le
//! plus longtemps. Tout vient du son : la langue ne compte pas.

use crate::Within;
use crate::rhythm::{WINDOW, fft};
use crate::talk;
use std::path::Path;
use symphonia::core::io::MediaSource;

/// Cadence à laquelle on garde un long enregistrement : deux heures tiennent en cent mégaoctets.
pub(crate) const RATE: usize = 8000;
/// Au-delà, ce n'est plus un culte, et la mémoire finirait par manquer.
const MOST: f64 = 8.0 * 3600.0;

/// Tout ce qu'on entend dans un long enregistrement, sur une voie et sans les aigus.
pub struct Skim {
    pub(crate) x: Vec<i16>,
}

impl Skim {
    /// `shift` : décalage à ajouter aux instants du fichier. `long` : sa durée, si on la connaît. `told` reçoit la part
    /// déjà lue, et rend faux pour arrêter.
    pub(crate) fn read(src: Box<dyn MediaSource>, shift: f64, long: Option<f64>, told: &mut dyn FnMut(f32) -> bool) -> Result<Skim, String> {
        let (mut x, mut sum, mut n, mut due) = (Vec::<i16>::new(), 0.0f32, 0u32, 0.0f64);
        let (mut skip, mut first, mut stopped, mut next) = (0usize, true, false, 0usize);
        crate::audio::stream(src, None, &mut |f, rate, at| {
            if std::mem::take(&mut first) {
                let late = ((at + shift) * RATE as f64).round();
                skip = (-late).max(0.0) as usize;
                x.resize(late.within(0.0, long.unwrap_or(0.0) * RATE as f64) as usize, 0);
            }
            let each = rate as f64 / RATE as f64;
            for s in f {
                (sum, n, due) = (sum + s[0] + s[1], n + 1, due + 1.0);
                // Un son déjà plus lent que cela se répète.
                while due >= each {
                    due -= each;
                    if skip > 0 {
                        skip -= 1;
                    } else {
                        x.push((sum / (2 * n.max(1)) as f32 * 32767.0) as i16);
                    }
                    if due < each {
                        (sum, n) = (0.0, 0);
                    }
                }
            }
            if x.len() > next {
                next = x.len() + RATE * 20;
                let t = x.len() as f64 / RATE as f64;
                stopped = !told(long.map_or(0.0, |l| (t / l.max(1.0)).min(1.0) as f32));
                return !stopped && t < MOST;
            }
            true
        })?;
        if stopped {
            return Err("Écoute arrêtée".into());
        }
        if x.is_empty() {
            return Err("aucun son dans ce fichier".into());
        }
        if let Some(l) = long {
            x.resize((l.min(MOST) * RATE as f64) as usize, 0);
        }
        Ok(Skim { x })
    }

    /// Celui d'un fichier son.
    pub fn open(path: &Path, told: &mut dyn FnMut(f32) -> bool) -> Result<Skim, String> {
        let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let src = std::fs::File::open(path).map_err(|e| e.to_string());
        src.and_then(|f| Skim::read(Box::new(f), 0.0, None, told)).map_err(|e| format!("Son illisible ({name}) : {e}"))
    }

    pub fn duration(&self) -> f64 {
        self.x.len() as f64 / RATE as f64
    }

    /// Un extrait à faire entendre.
    pub fn sample(&self, from: f64, to: f64) -> crate::audio::Audio {
        const UP: usize = crate::audio::RATE as usize / RATE;
        let at = |t: f64| ((t.max(0.0) * RATE as f64) as usize).min(self.x.len());
        let part = &self.x[at(from)..at(to).max(at(from))];
        let one = |i: usize| {
            let (a, b) = (part[i / UP] as f32, part.get(i / UP + 1).copied().unwrap_or(0) as f32);
            [(a + (b - a) * (i % UP) as f32 / UP as f32) as i16; 2]
        };
        crate::audio::Audio::made((0..part.len() * UP).map(one).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// Celui qui parle le plus longtemps.
    Sermon,
    Talk,
    Song,
    Hush,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Sermon => "Prédication",
            Sort::Talk => "Parole",
            Sort::Song => "Chant, musique",
            Sort::Hush => "Silence",
        }
    }
}

/// Une partie, entre deux instants de l'enregistrement. Elles se suivent sans trou.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub sort: Sort,
    pub from: f64,
    pub to: f64,
}

impl Section {
    pub fn secs(&self) -> f64 {
        self.to - self.from
    }
}

/// Part du temps où l'on entend une voix parler. Une prédication est autour de 0,7, un chant autour de 0,1.
const SPOKEN: f32 = 0.4;
/// De part et d'autre d'un instant, ce qu'on écoute pour savoir si quelqu'un y parle, en secondes.
const AROUND: usize = 20;
/// Une partie plus courte que cela appartient à ce qui l'entoure : un verset chanté, un mot entre deux strophes.
const LEAST: usize = 40;
/// Ce qu'il faut de voix pour la reconnaître.
const UNIT: f64 = 30.0;
/// Écart entre deux voix. La même reste sous 1,3 ; deux personnes sont presque toujours au-delà de 1,6.
const OTHER: f32 = 1.45;
/// Une minute de chant pèse autant que tant de minutes d'une autre voix : un long chant sépare, un refrain non.
const SUNG: f64 = 3.0;
/// Une prédication dure au moins cela.
const PREACHED: f64 = 240.0;

/// Une demi-minute de parole, et la voix qu'on y entend.
struct Unit {
    from: f64,
    to: f64,
    voice: Option<Voice>,
}

const SIZE: usize = 12;
type Voice = [f32; SIZE];

fn apart(a: &Voice, b: &Voice) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt()
}

/// Les parties d'un long enregistrement, dans l'ordre. Au plus une seule est la prédication.
pub fn sections(s: &Skim) -> Vec<Section> {
    let said = talk::find(&s.x.iter().map(|v| *v as f32 / 32768.0).collect::<Vec<_>>(), s.duration());
    let runs = runs(&s.x, &said);
    let mut units = Vec::new();
    for r in runs.iter().filter(|r| r.sort == Sort::Talk) {
        let n = (r.secs() / UNIT).round().max(1.0);
        let at = |i: f64| r.from + r.secs() * i / n;
        units.extend((0..n as usize).map(|i| Unit { from: at(i as f64), to: at(i as f64 + 1.0), voice: None }));
    }
    voices(s, &said, &mut units);
    let sermon = preached(&units).map(|[a, b]| [settle(a, &runs, &said), settle(b, &runs, &said)]);
    // Chacun de ceux qui parlent à la suite a sa partie.
    let mut out: Vec<Section> = Vec::new();
    for r in runs {
        if r.sort != Sort::Talk {
            out.push(r);
            continue;
        }
        let own: Vec<&Unit> = units.iter().filter(|u| u.from >= r.from - 1e-6 && u.to <= r.to + 1e-6).collect();
        let mut from = r.from;
        let mut i = 0;
        for k in 1..own.len() {
            // Une seule demi-minute différente ne suffit pas : une voix change de ton.
            let new = |j: usize| matches!((mean(&own[i..k]), own.get(j).and_then(|u| u.voice)), (Some(a), Some(b)) if apart(&a, &b) > OTHER);
            if new(k) && (k + 1 == own.len() || new(k + 1)) {
                let t = settle(own[k].from, &[], &said);
                out.push(Section { from, to: t, ..r });
                (from, i) = (t, k);
            }
        }
        out.push(Section { from, ..r });
    }
    // Quelques mots entre deux personnes ne font pas une partie.
    for i in (1..out.len()).rev() {
        if out[i].sort == Sort::Talk && out[i - 1].sort == Sort::Talk && out[i].secs().min(out[i - 1].secs()) < UNIT {
            out[i - 1].to = out[i].to;
            out.remove(i);
        }
    }
    if let Some([a, b]) = sermon {
        let mut rest = Vec::new();
        for o in out {
            rest.extend([Section { to: o.to.min(a), ..o }, Section { from: o.from.max(b), ..o }]);
        }
        rest.push(Section { sort: Sort::Sermon, from: a, to: b });
        rest.retain(|o| o.secs() > 1.0);
        rest.sort_by(|a, b| a.from.total_cmp(&b.from));
        out = rest;
        // Un reste de quelques secondes ne mérite pas d'être une partie.
        for i in 1..out.len() {
            out[i].from = out[i - 1].to;
        }
    }
    out
}

/// Ce qu'annoncent les mots entendus dans une partie. Rien quand ils n'en disent pas assez.
fn named(text: &str) -> Option<&'static str> {
    const SIGNS: [(&str, &[&str], &[&str]); 4] = [
        (
            "Prière",
            &["amen", "nous te prions", "nous te remercions", "nous te rendons", "au nom de jésus", "notre père", "prions", "we thank you", "we pray", "in the name of jesus", "in jesus name", "let us pray", "our father", "heavenly father"],
            &["seigneur", "éternel", "bénis", "lord", "bless", "holy spirit", "saint esprit"],
        ),
        ("Offrande", &["offrande", "offrandes", "dîme", "dîmes", "offering", "offerings", "tithe", "tithes"], &["donner", "don", "dons", "giving"]),
        ("Lecture", &["lisons", "chapitre", "verset", "versets", "chapter", "verse", "verses", "scripture reading"], &["évangile", "épître", "psaume", "bible", "psalm", "gospel"]),
        ("Annonces", &["annonce", "annonces", "bienvenue", "announcement", "announcements", "welcome"], &["prochain", "prochaine", "réunion", "programme", "rendez vous", "next", "meeting", "invités", "church"]),
    ];
    let clean: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words = format!(" {} ", clean.split_whitespace().collect::<Vec<_>>().join(" "));
    let count = |l: &[&str]| l.iter().map(|w| words.matches(&format!(" {w} ")).count()).sum::<usize>();
    let all = SIGNS.map(|(name, strong, weak)| (2 * count(strong) + count(weak), name));
    let top = all.iter().map(|a| a.0).max()?;
    let first = all.iter().find(|a| a.0 == top)?;
    // Deux réponses à égalité n'en font pas une.
    (top >= 3 && all.iter().filter(|a| a.0 == top).count() == 1).then_some(first.1)
}

/// Écoute le début et la fin de chaque prise de parole pour dire ce que c'est, en français et en anglais. `told` reçoit
/// le rang de la partie et son nom, et rend faux pour arrêter.
pub fn names(s: &Skim, all: &[Section], told: &mut dyn FnMut(usize, &'static str) -> bool) -> Result<(), String> {
    const HEARD: f64 = 30.0;
    let ear = crate::listen::ready()?;
    for (i, p) in all.iter().enumerate().filter(|(_, p)| p.sort == Sort::Talk) {
        let mut text = String::new();
        let end = if p.secs() > HEARD * 2.0 { Some(p.to - HEARD) } else { None };
        for from in [Some(p.from), end].into_iter().flatten() {
            let a = s.sample(from, (from + HEARD).min(p.to));
            for h in ear.listen(&a, (0.0, a.duration()), &Default::default())? {
                text += " ";
                text += &h.text;
            }
            if !told(i, Sort::Talk.label()) {
                return Ok(());
            }
        }
        if let Some(n) = named(&text)
            && !told(i, n)
        {
            return Ok(());
        }
    }
    Ok(())
}

/// Parole, chant et silence, d'après la part du temps où quelqu'un parle.
fn runs(x: &[i16], said: &[[f64; 2]]) -> Vec<Section> {
    let long = x.len() as f64 / RATE as f64;
    let n = long.ceil() as usize;
    if n == 0 {
        return Vec::new();
    }
    let mut spoken = vec![0.0f32; n];
    for [a, b] in said {
        for (i, v) in spoken.iter_mut().enumerate().take((b.ceil() as usize).min(n)).skip(*a as usize) {
            *v += (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0) as f32;
        }
    }
    let mut sum = vec![0.0f32; n + 1];
    (0..n).for_each(|i| sum[i + 1] = sum[i] + spoken[i]);
    let part = |i: usize| {
        let (a, b) = (i.saturating_sub(AROUND), (i + AROUND + 1).min(n));
        (sum[b] - sum[a]) / (b - a) as f32
    };
    let mut all: Vec<(bool, usize, usize)> = Vec::new();
    for i in 0..n {
        let t = part(i) > SPOKEN;
        match all.last_mut() {
            Some(l) if l.0 == t => l.2 = i + 1,
            _ => all.push((t, i, i + 1)),
        }
    }
    // Les plus courtes se fondent d'abord dans leurs voisines.
    while all.len() > 1 {
        let Some(k) = (0..all.len()).min_by_key(|k| all[*k].2 - all[*k].1).filter(|k| all[*k].2 - all[*k].1 < LEAST) else { break };
        let (a, b) = (k.saturating_sub(1), (k + 1).min(all.len() - 1));
        let t = !all[k].0;
        let whole = (t, all[a].1, all[b].2);
        all.splice(a..=b, [whole]);
    }
    // La limite exacte : là où la parole commence ou s'arrête vraiment.
    for k in 1..all.len() {
        let (lo, hi) = ((all[k].1.saturating_sub(AROUND)).max(all[k - 1].1 + 1), (all[k].1 + AROUND).min(all[k].2 - 1));
        let way = if all[k].0 { -1.0 } else { 1.0 };
        let worth = |c: usize| way * (sum[c] - SPOKEN * c as f32);
        let Some(c) = (lo..=hi).max_by(|a, b| worth(*a).total_cmp(&worth(*b))) else { continue };
        (all[k - 1].2, all[k].1) = (c, c);
    }
    let force = |i: usize| {
        let c = &x[i * RATE..((i + 1) * RATE).min(x.len())];
        10.0 * (c.iter().map(|v| (*v as f32 / 32768.0).powi(2)).sum::<f32>() / c.len().max(1) as f32).max(1e-10).log10()
    };
    let db: Vec<f32> = (0..n).map(force).collect();
    let mut by = db.clone();
    by.sort_by(f32::total_cmp);
    let low = (by[n * 9 / 10] - 35.0).max(-65.0);
    let sort = |t: bool, a: usize, b: usize| match t {
        true => Sort::Talk,
        _ if db[a..b].iter().filter(|v| **v < low).count() * 10 > (b - a) * 7 => Sort::Hush,
        _ => Sort::Song,
    };
    all.into_iter().map(|(t, a, b)| Section { sort: sort(t, a, b), from: a as f64, to: (b as f64).min(long) }).collect()
}

/// Là où l'on chante ou joue, dans un son où quelqu'un parle aussi. Trop court, il ne dit rien de sûr.
pub(crate) fn sung(x: &[f32], said: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if x.len() < 120 * RATE {
        return Vec::new();
    }
    let all = runs(&x.iter().map(|v| (v * 32767.0) as i16).collect::<Vec<_>>(), said);
    let talks = all.iter().any(|r| r.sort == Sort::Talk);
    all.iter().filter(|r| talks && r.sort != Sort::Talk).map(|r| [r.from, r.to]).collect()
}

/// Écoute le timbre de chaque demi-minute, là où quelqu'un parle.
fn voices(s: &Skim, said: &[[f64; 2]], units: &mut [Unit]) {
    let tau = std::f32::consts::TAU;
    let hann: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (tau * (i as f32 + 0.5) / WINDOW as f32).cos()).collect();
    let wheel: Vec<(f32, f32)> = (0..WINDOW / 2).map(|i| (tau * i as f32 / WINDOW as f32).sin_cos()).map(|(s, c)| (c, -s)).collect();
    // Vingt bandes serrées dans les graves, comme l'oreille.
    const BANDS: usize = 20;
    let (mel, hz) = (|f: f32| (1.0 + f / 700.0).ln(), |m: f32| 700.0 * (m.exp() - 1.0));
    let (lo, hi) = (mel(120.0), mel(3800.0));
    let edge: Vec<f32> = (0..BANDS + 2).map(|i| hz(lo + (hi - lo) * i as f32 / (BANDS + 1) as f32) * WINDOW as f32 / RATE as f32).collect();
    let bank: Vec<Vec<f32>> = (0..BANDS)
        .map(|b| (0..=WINDOW / 2).map(|k| k as f32).map(|k| ((k - edge[b]) / (edge[b + 1] - edge[b])).min((edge[b + 2] - k) / (edge[b + 2] - edge[b + 1])).max(0.0)).collect())
        .collect();
    let look = |i: usize| -> (f32, Voice) {
        let mut z: [(f32, f32); WINDOW] = std::array::from_fn(|k| (s.x[i + k] as f32 / 32768.0 * hann[k], 0.0));
        fft(&mut z, &wheel);
        let p: Vec<f32> = z[..=WINDOW / 2].iter().map(|c| c.0 * c.0 + c.1 * c.1).collect();
        let e: Vec<f32> = bank.iter().map(|w| (p.iter().zip(w).map(|(p, w)| p * w).sum::<f32>() + 1e-7).ln()).collect();
        let cos = |k: usize| (0..BANDS).map(|b| e[b] * (std::f32::consts::PI * (k + 1) as f32 * (b as f32 + 0.5) / BANDS as f32).cos()).sum::<f32>();
        (10.0 * (p.iter().sum::<f32>() + 1e-9).log10(), std::array::from_fn(|k| cos(k) * 2.0 / BANDS as f32))
    };
    let cores = std::thread::available_parallelism().map_or(4, |c| c.get()).min(8);
    let size = units.len().div_ceil(cores).max(1);
    let one = |u: &mut Unit| -> Option<Voice> {
        let first = said.partition_point(|p| p[1] <= u.from);
        let parts = said[first..].iter().take_while(|p| p[0] < u.to).map(|p| [p[0].max(u.from), p[1].min(u.to)]);
        let at = parts.flat_map(|p| ((p[0] * RATE as f64) as usize..(p[1] * RATE as f64) as usize).step_by(WINDOW / 2));
        let mut all: Vec<(f32, Voice)> = at.filter(|i| i + WINDOW <= s.x.len()).map(look).collect();
        // Les syllabes fortes : le fond de la salle ne dit rien de la personne.
        let mut db: Vec<f32> = all.iter().map(|a| a.0).collect();
        db.sort_by(f32::total_cmp);
        let top = *db.get(db.len() * 9 / 10)?;
        all.retain(|a| a.0 > top - 18.0);
        let n = all.len() as f32;
        if n < 60.0 {
            return None;
        }
        let m: Voice = std::array::from_fn(|k| all.iter().map(|a| a.1[k]).sum::<f32>() / n);
        u.voice = Some(m);
        Some(std::array::from_fn(|k| all.iter().map(|a| (a.1[k] - m[k]).powi(2)).sum::<f32>() / n))
    };
    let one = &one;
    let spread: Vec<Option<Voice>> = std::thread::scope(|sc| {
        let jobs: Vec<_> = units.chunks_mut(size).map(|c| sc.spawn(move || c.iter_mut().map(one).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    // Ce qui varie beaucoup d'une syllabe à l'autre compte moins.
    let known: Vec<Voice> = spread.into_iter().flatten().collect();
    let wide: Voice = std::array::from_fn(|k| (known.iter().map(|v| v[k]).sum::<f32>() / known.len().max(1) as f32).sqrt().max(1e-3));
    units.iter_mut().filter_map(|u| u.voice.as_mut()).for_each(|v| v.iter_mut().zip(wide).for_each(|(v, w)| *v /= w));
}

fn mean<'a>(all: impl IntoIterator<Item = &'a &'a Unit>) -> Option<Voice> {
    let (mut sum, mut n) = ([0.0; SIZE], 0.0f32);
    for v in all.into_iter().filter_map(|u| u.voice) {
        sum.iter_mut().zip(v).for_each(|(s, v)| *s += v);
        n += 1.0;
    }
    (n > 0.0).then(|| sum.map(|s| s / n))
}

/// Là où une même voix parle le plus longtemps, malgré un refrain ou quelqu'un qui intervient.
fn preached(units: &[Unit]) -> Option<[f64; 2]> {
    // Le meilleur passage si cette voix est celle du prédicateur : son temps compte, celui des autres se retire.
    let best = |v: &Voice| -> (f64, usize, usize) {
        let (mut top, mut now, mut from) = ((0.0, 0, 0), 0.0, 0);
        for (i, u) in units.iter().enumerate() {
            let gap = i.checked_sub(1).map_or(0.0, |k| u.from - units[k].to);
            now -= gap * SUNG;
            if now <= 0.0 {
                (now, from) = (0.0, i);
            }
            let long = u.to - u.from;
            now += if u.voice.is_some_and(|o| apart(v, &o) < OTHER) { long } else { -long };
            if now > top.0 {
                top = (now, from, i);
            }
        }
        top
    };
    let all: Vec<Voice> = units.iter().filter_map(|u| u.voice).collect();
    let mut top = all.iter().map(|v| (best(v), *v)).max_by(|a, b| a.0.0.total_cmp(&b.0.0))?;
    // La voix moyenne de tout ce passage est plus sûre que celle d'une seule demi-minute.
    for _ in 0..3 {
        let (_, a, b) = top.0;
        let own: Vec<&Unit> = units[a..=b].iter().filter(|u| u.voice.is_some_and(|o| apart(&top.1, &o) < OTHER)).collect();
        let Some(v) = mean(&own) else { break };
        top = (best(&v), v);
    }
    let (long, a, b) = top.0;
    (long >= PREACHED).then(|| [units[a].from, units[b].to])
}

/// Une limite se pose dans la plus longue pause des environs : personne n'est coupé au milieu d'un mot.
fn settle(t: f64, runs: &[Section], said: &[[f64; 2]]) -> f64 {
    const NEAR: f64 = 18.0;
    // Contre un chant, elle est déjà juste.
    if runs.iter().any(|r| (r.from - t).abs() < 0.5 || (r.to - t).abs() < 0.5) {
        return t;
    }
    let first = said.partition_point(|s| s[1] < t - NEAR);
    let gaps = said[first..].windows(2).take_while(|w| w[0][1] < t + NEAR).map(|w| (w[1][0] - w[0][1], (w[0][1] + w[1][0]) / 2.0));
    gaps.filter(|g| (g.1 - t).abs() < NEAR).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(t, |g| g.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Audio, wav};

    /// La voix d'un des enregistrements d'essai, à notre cadence et à un niveau normal : l'un d'eux est presque muet.
    fn voice(name: &str) -> Vec<i16> {
        let at = format!("{}/tests/voix/{name}.ogg", env!("CARGO_MANIFEST_DIR"));
        let x = Skim::open(at.as_ref(), &mut |_| true).unwrap().x;
        let top = x.iter().map(|v| v.unsigned_abs()).max().unwrap() as f32;
        x.iter().map(|v| (*v as f32 * 10_000.0 / top) as i16).collect()
    }

    fn speak(v: &[i16], secs: usize) -> Vec<i16> {
        v.iter().copied().cycle().take(secs * RATE).collect()
    }

    /// Des accords tenus, comme une assemblée qui chante.
    fn sing(secs: usize) -> Vec<i16> {
        let one = |i: usize| {
            let t = i as f64 / RATE as f64;
            let root = [220.0, 247.0, 196.0, 262.0][(t / 2.0) as usize % 4];
            ([1.0, 1.25, 1.5, 2.0].iter().map(|k| (t * root * k * std::f64::consts::TAU).sin()).sum::<f64>() * 2500.0) as i16
        };
        (0..secs * RATE).map(one).collect()
    }

    #[test]
    fn the_sermon_is_found_among_songs_and_other_voices() {
        let (a, b) = (voice("francais"), voice("anglais"));
        // Chant, annonces, chant, prédication coupée d'un refrain, puis une autre voix sans rien entre les deux, et un chant.
        let plan = [sing(60), speak(&b, 120), sing(90), speak(&a, 240), sing(45), speak(&a, 150), speak(&b, 90), sing(60)];
        let mut at = vec![0.0];
        plan.iter().for_each(|p| at.push(at.last().unwrap() + p.len() as f64 / RATE as f64));
        let s = Skim { x: plan.concat() };
        let all = sections(&s);
        assert!(all[0].from == 0.0 && (all.last().unwrap().to - s.duration()).abs() < 1e-6, "{all:?}");
        assert!(all.windows(2).all(|w| w[0].to == w[1].from), "{all:?}");
        let found: Vec<&Section> = all.iter().filter(|x| x.sort == Sort::Sermon).collect();
        assert!(found.len() == 1 && (found[0].from - at[3]).abs() < 8.0 && (found[0].to - at[6]).abs() < 20.0, "{all:?} {at:?}");
        let sort = |t: f64| all.iter().find(|x| t < x.to).unwrap().sort;
        assert_eq!([30.0, 120.0, 220.0, 750.0, 830.0].map(sort), [Sort::Song, Sort::Talk, Sort::Song, Sort::Talk, Sort::Song], "{all:?}");
    }

    #[test]
    fn without_a_long_voice_there_is_no_sermon() {
        let none = |x: Vec<i16>| sections(&Skim { x }).iter().all(|s| s.sort != Sort::Sermon);
        assert!(none(vec![]) && none(vec![0; RATE / 3]) && none(vec![0; RATE * 400]) && none(sing(400)));
        assert!(none([sing(60), speak(&voice("francais"), 100), sing(60)].concat()));
        assert_eq!(sections(&Skim { x: vec![0; RATE * 100] }).iter().map(|s| s.sort).collect::<Vec<_>>(), [Sort::Hush]);
    }

    #[test]
    fn a_chorus_in_the_middle_gives_no_short() {
        let v = voice("francais");
        let x = [speak(&v, 100), sing(60), speak(&v, 100)].concat();
        let a = Skim { x }.sample(0.0, 260.0);
        let sung = a.sung();
        assert!(sung.len() == 1 && (sung[0][0] - 100.0).abs() < 8.0 && (sung[0][1] - 160.0).abs() < 8.0, "{sung:?}");
        assert!(Skim { x: sing(200) }.sample(0.0, 200.0).sung().is_empty());
        // Aucun mot écrit pendant le refrain ne se retrouve dans un short.
        let bit = |i: usize| crate::script::Bit { kind: crate::script::Kind::Word, text: format!("{}mot{}", if i % 8 == 0 { "P" } else { "p" }, if i % 8 == 7 { "." } else { "" }), from: i as f64 * 0.5, to: i as f64 * 0.5 + 0.45, said: [i as f64 * 0.5, i as f64 * 0.5 + 0.45] };
        let s = crate::Script { span: [0.0, 260.0], bits: (0..520).map(bit).collect() };
        let all = crate::shorts::find(&s, &a, [15.0, 30.0], &|_| true);
        assert!(!all.is_empty() && all.iter().all(|c| c.to < sung[0][0] + 1.0 || c.from > sung[0][1] - 1.0));
    }

    #[test]
    fn a_few_words_tell_what_it_is() {
        assert_eq!(named("Prions. Seigneur, nous te remercions pour ce jour. Au nom de Jésus, amen."), Some("Prière"));
        assert_eq!(named("Lisons ensemble dans Marc, au chapitre 4, le verset 35."), Some("Lecture"));
        assert_eq!(named("C'est le moment des dîmes et des offrandes."), Some("Offrande"));
        assert_eq!(named("Bienvenue à tous ! Une annonce : la réunion est samedi prochain."), Some("Annonces"));
        assert_eq!(named("Il faisait beau et nous marchions le long du lac."), None);
        assert_eq!(named(""), None);
    }

    #[test]
    fn a_recording_is_read_lightly_and_can_be_stopped() {
        let pcm: Vec<[i16; 2]> = (0..44_100 * 65).map(|i| [((i as f64 / 44_100.0 * 300.0 * std::f64::consts::TAU).sin() * 9000.0) as i16; 2]).collect();
        let f = std::env::temp_dir().join(format!("hetsika-essai-long-{}.wav", std::process::id()));
        std::fs::write(&f, wav(&pcm, 44_100)).unwrap();
        let s = Skim::open(&f, &mut |_| true).unwrap();
        assert!((s.duration() - 65.0).abs() < 0.01 && Audio::length(&f).is_some_and(|l| (l - 65.0).abs() < 0.01));
        let t = 20_000;
        assert!((s.x[t] as f64 - (t as f64 / RATE as f64 * 300.0 * std::f64::consts::TAU).sin() * 9000.0).abs() < 1600.0);
        assert!((s.sample(10.0, 12.0).duration() - 2.0).abs() < 0.01 && s.sample(70.0, 80.0).duration() == 0.0);
        assert!(Skim::open(&f, &mut |_| false).is_err());
        // Une partie en devient un son à part entière, qui se relit depuis un projet.
        let a = Audio::of_part(&f, [20.0, 31.0], "Partie").unwrap();
        assert!((a.duration() - 11.0).abs() < 1e-3 && a.name == "Partie");
        assert!((Audio::decode("x", a.bytes.clone()).unwrap().duration() - 11.0).abs() < 1e-3);
        _ = std::fs::remove_file(&f);
    }
}
