//! Écouter une voix : les mots d'un son, avec leur ponctuation et leurs instants. Sans internet.

mod mel;
mod net;

pub use net::Ear;

use crate::audio::{self, Audio};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// Un mot entendu, et ses instants dans le fichier, en secondes.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub from: f64,
    pub to: f64,
}

/// Une écoute en cours, suivie et arrêtée d'ailleurs.
#[derive(Default)]
pub struct Job {
    stop: AtomicBool,
    done: AtomicU32,
}

impl Job {
    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// Part du son déjà écoutée, de 0 à 1.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.done.load(Relaxed))
    }

    fn reach(&self, x: f64) {
        self.done.store((x as f32).clamp(0.0, 1.0).to_bits(), Relaxed);
    }
}

/// Mémoire qu'il faut pour écouter, en octets.
const ROOM: u64 = 1 << 30;
/// Passage le plus long que le moteur écoute d'un coup, et longueur à partir de laquelle on cherche où couper.
const LONG: f64 = 24.0;
const SHORT: f64 = 10.0;
/// Silence assez long pour ne pas être écouté du tout.
const HUSH: f64 = 1.5;
/// Colonnes de 10 ms.
const HOP: usize = mel::HOP;

/// L'oreille, si l'ordinateur a la place de la porter.
pub(crate) fn ready() -> Result<Ear, String> {
    if free_memory().is_some_and(|m| m < ROOM) {
        return Err("L'ordinateur n'a plus assez de mémoire libre pour écouter. Ferme d'autres logiciels, puis réessaie.".into());
    }
    Ear::load(cores())
}

/// Les mots dits entre deux instants d'un son. Une liste vide veut dire que personne n'y parle.
pub fn listen(a: &Audio, span: (f64, f64), job: &Job) -> Result<Vec<Heard>, String> {
    let ear = ready()?;
    if job.cancelled() {
        return Err("Écoute arrêtée".into());
    }
    ear.listen(a, span, job)
}

/// Mémoire encore disponible, en octets, si le système le dit.
#[cfg(windows)]
fn free_memory() -> Option<u64> {
    #[repr(C)]
    struct Status {
        size: u32,
        load: u32,
        /// Mémoire totale et libre, fichier d'échange compris et libre, puis adresses, libres et réservées.
        sizes: [u64; 7],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(s: *mut Status) -> i32;
    }
    let mut s = Status { size: size_of::<Status>() as u32, load: 0, sizes: [0; 7] };
    // SAFETY : la structure a la forme et la taille attendues par Windows, qui ne fait que la remplir.
    (unsafe { GlobalMemoryStatusEx(&mut s) } != 0).then_some(s.sizes[3])
}

#[cfg(not(windows))]
fn free_memory() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = s.lines().find(|l| l.starts_with("MemAvailable:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024)
}

/// Assez de cœurs pour aller vite, en en laissant à l'interface.
pub fn cores() -> usize {
    let n = std::thread::available_parallelism().map_or(4, |c| c.get());
    if n <= 4 { (n - 1).max(1) } else { (n / 2).min(8) }
}

impl Ear {
    pub fn listen(&self, a: &Audio, span: (f64, f64), job: &Job) -> Result<Vec<Heard>, String> {
        let (from, x) = slow(a, span);
        let level = Level::of(&x);
        let parts = level.passages();
        let total = parts.iter().map(|p| p.len()).sum::<usize>().max(1) as f64;
        job.reach(0.02);
        let (mut out, mut done) = (Vec::new(), 0);
        for p in parts {
            if job.cancelled() {
                return Err("Écoute arrêtée".into());
            }
            let (m, n) = mel::mel(&x[p.clone()]);
            let at = from + p.start as f64 / mel::RATE as f64;
            self.spell(&self.hear(&m, n)?, at, &mut out);
            done += p.len();
            job.reach(0.02 + 0.98 * done as f64 / total);
        }
        for i in 1..out.len() {
            let next = out[i].from;
            let w: &mut Heard = &mut out[i - 1];
            w.to = w.to.min(next).max(w.from);
        }
        out.iter_mut().for_each(|w| level.tighten(w, from));
        if french(&out) {
            out.iter_mut().for_each(|w| w.text = spaced(&w.text));
        }
        Ok(out)
    }

    /// Réunit les morceaux de mots. `at` : début du passage, en secondes.
    fn spell(&self, tokens: &[net::Token], at: f64, out: &mut Vec<Heard>) {
        let base = out.len();
        for t in tokens {
            let piece = &self.pieces[t.id];
            if piece.starts_with('<') && piece.ends_with('>') {
                continue;
            }
            let (from, to) = (at + t.from as f64 * net::STEP, at + t.to as f64 * net::STEP);
            let body = piece.trim_start_matches('▁');
            // Un signe seul termine le mot d'avant.
            let sign = !body.is_empty() && !body.contains(|c: char| c.is_alphanumeric());
            if (piece.starts_with('▁') && !sign) || out.len() == base {
                out.push(Heard { text: String::new(), from, to });
            }
            let w = out.last_mut().unwrap();
            w.text.push_str(body);
            w.to = if sign { w.to } else { to };
        }
        let mut i = 0;
        out.retain(|w| {
            i += 1;
            i <= base || w.text.contains(|c: char| c.is_alphanumeric())
        });
    }
}

/// Le son entre deux instants, sur une voie et à la cadence du moteur, et l'instant où il commence vraiment.
fn slow(a: &Audio, span: (f64, f64)) -> (f64, Vec<f32>) {
    const DOWN: usize = audio::RATE as usize / mel::RATE;
    const HALF: usize = 48;
    let at = |t: f64| ((t.max(0.0) * mel::RATE as f64) as usize).min(a.pcm.len() / DOWN);
    let (from, to) = (at(span.0), at(span.1));
    // Passe-bas : ce que la nouvelle cadence ne peut pas porter deviendrait du bruit.
    let cut = 0.94 / DOWN as f64;
    let mut taps: Vec<f64> = (0..=2 * HALF)
        .map(|k| {
            let x = k as f64 - HALF as f64;
            let a = std::f64::consts::PI * x * cut;
            let sinc = if x == 0.0 { 1.0 } else { a.sin() / a };
            let hann = 0.5 + 0.5 * (std::f64::consts::PI * x / (HALF + 1) as f64).cos();
            sinc * hann
        })
        .collect();
    let sum: f64 = taps.iter().sum();
    taps.iter_mut().for_each(|w| *w /= sum * 65536.0);
    let taps: Vec<f32> = taps.into_iter().map(|w| w as f32).collect();
    let one = |i: usize| -> f32 {
        let c = i * DOWN;
        let first = HALF.saturating_sub(c);
        let pcm = &a.pcm[c + first - HALF.min(c + first)..];
        taps[first..].iter().zip(pcm).map(|(w, s)| w * (s[0] as f32 + s[1] as f32)).sum()
    };
    (from as f64 / mel::RATE as f64, (from..to.max(from)).map(one).collect())
}

/// Niveau d'un son, cent fois par seconde, en décibels.
struct Level {
    db: Vec<f32>,
    /// En dessous, personne ne parle. Prudent : dans le doute, on écoute.
    quiet: f32,
    /// En dessous, un mot n'a pas commencé.
    hush: f32,
}

impl Level {
    fn of(x: &[f32]) -> Level {
        let db: Vec<f32> = x
            .chunks_exact(HOP)
            .map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f32>() / HOP as f32 + 1e-10).log10())
            .collect();
        let mut sorted = db.clone();
        sorted.sort_by(f32::total_cmp);
        let n = sorted.len();
        let (floor, loud, top) = if n == 0 { (0.0, 0.0, -100.0) } else { (sorted[n / 10], sorted[n * 95 / 100], sorted[n - 1]) };
        let quiet = if top < -65.0 { 0.0 } else { (floor + 6.0).min(loud - 30.0).max(-75.0) };
        let hush = (floor + 6.0).max(loud - 35.0).min(loud - 12.0);
        Level { db, quiet, hush }
    }

    /// Coupe le son en passages que le moteur peut écouter, là où la voix se tait. Les longs silences sont laissés de côté.
    fn passages(&self) -> Vec<Range<usize>> {
        let (level, n) = (&self.db, self.db.len());
        let col = |t: f64| (t * 100.0) as usize;
        let mut spans: Vec<Range<usize>> = Vec::new();
        for i in (0..n).filter(|i| level[*i] > self.quiet) {
            match spans.last_mut() {
                Some(s) if i - s.end < col(HUSH) => s.end = i + 1,
                _ => spans.push(i..i + 1),
            }
        }
        // L'attaque et la fin d'un mot sont plus faibles que son milieu.
        let margin = col(0.3);
        let mut out = Vec::new();
        for s in spans {
            let (mut a, b) = (s.start.saturating_sub(margin), (s.end + margin).min(n));
            while b - a > col(LONG) {
                // Le creux le plus net, plutôt vers la fin.
                let calm = |i: usize| {
                    let w = &level[i.saturating_sub(10)..(i + 11).min(n)];
                    w.iter().sum::<f32>() / w.len() as f32 + (a + col(LONG) - i) as f32 * 0.004
                };
                // Il reste toujours de quoi faire un dernier passage qui se comprend.
                let last = (a + col(LONG)).min(b - col(1.0));
                let k = (a + col(SHORT)..last).min_by(|i, j| calm(*i).total_cmp(&calm(*j))).unwrap_or(last);
                out.push(a * HOP..k * HOP);
                a = k;
            }
            out.push(a * HOP..b * HOP);
        }
        out
    }

    /// Après un silence, le moteur place un mot un peu tôt, et le finit un peu tard : on suit la voix. `from` : début du son.
    fn tighten(&self, w: &mut Heard, from: f64) {
        const LEAST: usize = 8;
        let col = |t: f64| ((t - from) * 100.0).round().max(0.0) as usize;
        let (mut a, mut b) = (col(w.from), col(w.to).min(self.db.len()));
        let hushed = |i: usize| self.db[i] <= self.hush;
        while a + LEAST < b && hushed(a) {
            a += 1;
        }
        while a + LEAST < b && hushed(b - 1) {
            b -= 1;
        }
        (w.from, w.to) = (w.from.max(from + a as f64 / 100.0), w.to.min(from + b as f64 / 100.0).max(w.from));
    }
}

/// Vrai si ces mots sont plutôt français qu'anglais.
fn french(words: &[Heard]) -> bool {
    const FR: &str = " le la les de des du un une et est que qui dans pour pas je nous vous il elle on ce à au ne se sur avec ";
    const EN: &str = " the of and to in is that it you we for on are with this was be have not they a i he she ";
    let count = |list: &str| {
        words.iter().filter(|w| list.contains(&format!(" {} ", w.text.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric())))).count()
    };
    count(FR) > count(EN)
}

/// En français, une espace insécable précède « ? », « ! », « : » et « ; ».
fn spaced(w: &str) -> String {
    let mut out = String::with_capacity(w.len() + 2);
    let mut before: Option<char> = None;
    for (i, c) in w.char_indices() {
        let end = w[i + c.len_utf8()..].chars().all(|c| !c.is_alphanumeric());
        if "?!:;".contains(c) && end && before.is_some_and(|b| b.is_alphanumeric() || "»)\"'".contains(b)) {
            out.push('\u{a0}');
        }
        out.push(c);
        before = Some(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ear() -> &'static Ear {
        static ONE: std::sync::OnceLock<Ear> = std::sync::OnceLock::new();
        ONE.get_or_init(|| Ear::load(2).unwrap())
    }

    fn word(text: &str, from: f64, to: f64) -> Heard {
        Heard { text: text.into(), from, to }
    }

    fn tone(level: f32, secs: f64) -> Vec<f32> {
        (0..(secs * 16_000.0) as usize).map(|i| level * (i as f32 * 0.2).sin()).collect()
    }

    #[test]
    fn a_sound_is_slowed_down_without_losing_its_place() {
        // Un clic à 0,5 s reste à 0,5 s, où que commence l'écoute.
        let mut pcm = vec![[0i16; 2]; 48_000];
        pcm[24_000] = [30_000; 2];
        let a = Audio::made(pcm);
        for start in [0.0, 0.3] {
            let (from, x) = slow(&a, (start, 9.0));
            assert_eq!(x.len(), 16_000 - (from * 16_000.0).round() as usize);
            let top = (0..x.len()).max_by(|i, j| x[*i].total_cmp(&x[*j])).unwrap();
            assert!((from + top as f64 / 16_000.0 - 0.5).abs() < 1e-4);
        }
        // Un son grave garde son niveau, un son trop aigu disparaît.
        let wave = |f: f64| {
            let s = |i: usize| ((i as f64 * f * std::f64::consts::TAU / 48_000.0).sin() * 16_000.0) as i16;
            let (_, x) = slow(&Audio::made((0..48_000).map(|i| [s(i); 2]).collect()), (0.0, 1.0));
            x[2000..14_000].iter().fold(0.0f32, |m, v| m.max(v.abs()))
        };
        assert!((wave(440.0) - 16_000.0 / 32_768.0).abs() < 0.01);
        assert!(wave(12_000.0) < 0.002);
    }

    #[test]
    fn long_sounds_are_cut_where_the_voice_rests() {
        // 18 s de voix, 0,4 s de calme, 18 s de voix : on coupe dans le calme.
        let x = [tone(0.3, 18.0), tone(0.004, 0.4), tone(0.3, 18.0)].concat();
        let p = Level::of(&x).passages();
        assert_eq!(p.len(), 2);
        let cut = p[0].end as f64 / 16_000.0;
        assert!((18.0..18.4).contains(&cut), "{cut}");
        assert_eq!((p[0].start, p[1].start), (0, p[0].end));
        // Sans aucun calme, aucun passage n'est trop long, et rien n'est perdu.
        let p = Level::of(&tone(0.3, 100.0)).passages();
        assert!(p.iter().all(|p| (1.0..=24.01).contains(&(p.len() as f64 / 16_000.0))));
        assert_eq!(p.iter().map(|p| p.len()).sum::<usize>(), 1_600_000);
    }

    #[test]
    fn long_silences_are_not_listened_to() {
        let hush = vec![0.0; 16_000 * 60];
        let x = [hush.clone(), tone(0.3, 3.0), hush.clone(), tone(0.3, 2.0), hush.clone()].concat();
        let p = Level::of(&x).passages();
        assert_eq!(p.len(), 2);
        assert!((p[0].start as f64 / 16_000.0 - 59.7).abs() < 0.02);
        assert!(p.iter().map(|p| p.len()).sum::<usize>() < 16_000 * 7);
        assert!(Level::of(&hush).passages().is_empty());
        assert!(Level::of(&[]).passages().is_empty());
    }

    #[test]
    fn pieces_make_words_with_their_signs() {
        let e = ear();
        let id = |s: &str| e.pieces.iter().position(|p| p == s).unwrap_or_else(|| panic!("{s}"));
        let t = |s: &str, from: usize, to: usize| net::Token { id: id(s), from, to };
        let mut out = vec![word("Avant", 0.0, 0.5)];
        e.spell(&[t("▁C", 5, 6), t("'", 6, 6), t("est", 6, 8), t(",", 9, 9), t("▁la", 12, 13), t(".", 14, 15)], 10.0, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].text, "C'est,");
        assert!((out[1].from - 10.4).abs() < 1e-9 && (out[1].to - 10.64).abs() < 1e-9);
        assert_eq!(out[2].text, "la.");
        // Une ponctuation sans mot n'est pas un mot.
        let n = out.len();
        e.spell(&[t(".", 1, 1)], 20.0, &mut out);
        assert_eq!(out.len(), n);
    }

    #[test]
    fn french_signs_get_their_space() {
        assert_eq!(spaced("chance?"), "chance\u{a0}?");
        assert_eq!(spaced("fin."), "fin.");
        assert_eq!(spaced("12:30"), "12:30");
        assert_eq!(spaced("Quoi?!"), "Quoi\u{a0}?!");
        let say = |s: &str| s.split(' ').map(|w| word(w, 0.0, 0.0)).collect::<Vec<_>>();
        assert!(french(&say("Est-ce que nous sommes dans la salle ?")));
        assert!(!french(&say("Are you in the room with this man?")));
    }

    fn clip(name: &str) -> Audio {
        let path = format!("{}/tests/voix/{name}.ogg", env!("CARGO_MANIFEST_DIR"));
        Audio::decode(name, std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn real_voices_are_understood_in_both_languages() {
        for (name, text) in [
            ("francais", "Les voies navigables intérieures peuvent être un excellent thème pour des vacances."),
            ("anglais", "The East African islands are in the Indian Ocean off the eastern coast of Africa."),
        ] {
            let a = clip(name);
            let w = ear().listen(&a, (0.0, a.duration()), &Job::default()).unwrap();
            // Une virgule de plus ou de moins se défend.
            let plain = |s: &str| s.replace(',', "");
            assert_eq!(plain(&w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")), plain(text));
            assert!(w.windows(2).all(|p| p[0].from < p[0].to && p[0].to <= p[1].from), "{w:?}");
            // Le premier mot commence avec la voix, et le dernier finit avec elle.
            let peak: Vec<u16> = a.pcm.chunks(960).map(|c| c.iter().map(|s| s[0].unsigned_abs()).max().unwrap()).collect();
            let top = *peak.iter().max().unwrap();
            let heard: Vec<f64> = (0..peak.len()).filter(|i| peak[*i] > top / 10).map(|i| i as f64 / 50.0).collect();
            assert!((w[0].from - heard[0]).abs() < 0.15, "{} {}", w[0].from, heard[0]);
            assert!((w[w.len() - 1].to - heard[heard.len() - 1]).abs() < 0.3);
        }
    }

    #[test]
    fn only_the_asked_passage_is_heard() {
        let a = clip("francais");
        let all = ear().listen(&a, (0.0, a.duration()), &Job::default()).unwrap();
        let from = all[4].from - 0.05;
        let end = ear().listen(&a, (from, 60.0), &Job::default()).unwrap();
        assert!(end.iter().all(|w| w.from >= from - 0.01));
        let last = |w: &[Heard]| (w[w.len() - 1].text.clone(), (w[w.len() - 1].from * 4.0).round());
        assert_eq!(last(&end), last(&all));
    }

    #[test]
    fn nobody_speaks_in_music_or_silence() {
        let secs = 6;
        let pcm = |f: &dyn Fn(f64) -> f64| (0..48_000 * secs).map(|i| [(f(i as f64 / 48_000.0) * 9000.0) as i16; 2]).collect();
        let chord = |t: f64| [220.0, 277.2, 329.6].iter().map(|f| (t * f * std::f64::consts::TAU).sin()).sum::<f64>() / 3.0;
        let job = Job::default();
        assert_eq!(ear().listen(&Audio::made(pcm(&chord)), (0.0, 6.0), &job), Ok(vec![]));
        assert_eq!(job.progress(), 1.0);
        assert_eq!(ear().listen(&Audio::made(pcm(&|_| 0.0)), (0.0, 6.0), &job), Ok(vec![]));
        assert_eq!(ear().listen(&Audio::made(vec![]), (0.0, 6.0), &job), Ok(vec![]));
    }

    /// Un Mac ne le dit pas simplement, et se débrouille seul quand elle manque.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_free_memory_is_known() {
        assert!(free_memory().is_some_and(|m| m > 1 << 20));
    }

    #[test]
    fn listening_can_be_stopped() {
        let job = Arc::new(Job::default());
        job.cancel();
        let a = Audio::made((0..48_000).map(|i| [((i as f32 * 0.05).sin() * 9000.0) as i16; 2]).collect());
        assert!(ear().listen(&a, (0.0, 1.0), &job).is_err());
    }
}
