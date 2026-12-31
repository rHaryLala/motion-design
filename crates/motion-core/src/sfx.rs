//! Bruitages du logiciel : le SFX Kit de Wyzowl (CC0 1.0), rangé par `tools/bruitages.py`,
//! et enrichi de sons de bank-sfx (CC0 1.0) par `tools/bruitages_riches.py`. Chaque son connaît son
//! moment fort, celui qui doit tomber juste sur l'image.

use crate::Within;
use crate::audio::Audio;
use crate::kit::KIT;

const RATE: f32 = 48_000.0;
/// Crête la plus haute d'un bruitage.
const TOP: f32 = 0.88;
/// Le kit est réglé pour passer sous une voix. Ici, le volume part de plus haut, et se baisse à la main.
const GAIN: f32 = 2.24;

/// Un son du kit, tel que rangé.
pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// Instant de son moment fort, en secondes.
    pub hit: f64,
    /// Mots anglais qui aident à le trouver.
    pub words: &'static str,
    pub bytes: &'static [u8],
}

/// Un bruitage : sa place dans le kit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sfx(u16);

/// Ceux que les modèles et les transitions posent d'eux-mêmes, sous un nom qui dit leur rôle.
#[allow(non_upper_case_globals)]
impl Sfx {
    pub const Whoosh: Sfx = Sfx::named("whoosh-medium-hard");
    pub const LongWhoosh: Sfx = Sfx::named("whoosh-slow-hard");
    pub const Whip: Sfx = Sfx::named("whoosh-fast-hard");
    pub const Glitch: Sfx = Sfx::named("digital-glitch-clear");
    pub const Impact: Sfx = Sfx::named("impact-deep-firm");
    pub const Punch: Sfx = Sfx::named("impact-heavy-firm");
    pub const Drop: Sfx = Sfx::named("boom-drop-strong");
    pub const Metal: Sfx = Sfx::named("cinematic-metal-big");
    pub const Riser: Sfx = Sfx::named("riser-2s-strong");
    pub const LongRiser: Sfx = Sfx::named("riser-4s-strong");
    pub const Suck: Sfx = Sfx::named("reverse-whoosh-medium-strong");
    pub const Click: Sfx = Sfx::named("click-mouse-firm");
    pub const Pop: Sfx = Sfx::named("pop-medium-in");
    pub const Key: Sfx = Sfx::named("keyboard-letter-firm");
    pub const Ding: Sfx = Sfx::named("tone-ding-mid");
    pub const Fire: Sfx = Sfx::named("feu");
    pub const Page: Sfx = Sfx::named("props-page-turn");
    pub const Tear: Sfx = Sfx::named("props-tape");
    pub const Shutter: Sfx = Sfx::named("mechanical-shutter-heavy");
}

/// Un bruitage prêt à jouer, en 48 kHz stéréo.
pub struct Take {
    pub frames: Vec<[f32; 2]>,
    /// Instant de son moment fort, en secondes.
    pub hit: f64,
}

impl Sfx {
    /// Cherché pendant la compilation : un nom qui n'existe pas l'arrête.
    const fn named(id: &str) -> Sfx {
        let id = id.as_bytes();
        let mut i = 0;
        while i < KIT.len() {
            let b = KIT[i].id.as_bytes();
            let mut k = 0;
            while k < b.len() && k < id.len() && b[k] == id[k] {
                k += 1;
            }
            if k == b.len() && k == id.len() {
                return Sfx(i as u16);
            }
            i += 1;
        }
        panic!("bruitage inconnu")
    }

    /// Tous, dans l'ordre de l'onglet.
    pub fn all() -> impl Iterator<Item = Sfx> {
        (0..KIT.len() as u16).map(Sfx)
    }

    fn entry(self) -> &'static Entry {
        &KIT[self.0 as usize]
    }

    pub fn label(self) -> &'static str {
        self.entry().name
    }

    /// Nom que portait, avant la version 1.9.1, le son qu'une transition posait au même endroit.
    pub fn former(self) -> Option<&'static str> {
        let old = [
            (Sfx::Whoosh, "Whoosh"),
            (Sfx::LongWhoosh, "Whoosh long"),
            (Sfx::Whip, "Balayage"),
            (Sfx::Glitch, "Glitch"),
            (Sfx::Impact, "Impact"),
            (Sfx::Pop, "Pop"),
            (Sfx::Shutter, "Déclic photo"),
            (Sfx::Page, "Papier déchiré"),
            (Sfx::Tear, "Papier déchiré"),
        ];
        old.into_iter().find(|o| o.0 == self).map(|o| o.1)
    }

    pub fn group(self) -> &'static str {
        self.entry().group
    }

    /// Vrai si chaque mot cherché commence un mot de son nom, de son rayon ou de sa description.
    pub fn answers(self, asked: &str) -> bool {
        let e = self.entry();
        let own = plain(&format!("{} {} {}", e.name, e.group, e.words));
        plain(asked).split_whitespace().all(|w| own.split_whitespace().any(|o| o.starts_with(w)))
    }

    pub fn render(self) -> Take {
        let e = self.entry();
        let mut frames = Audio::frames_of(e.bytes).expect("bruitage du logiciel");
        frames.iter_mut().flatten().for_each(|x| *x *= GAIN);
        limit(&mut frames);
        Take { frames, hit: e.hit }
    }
}

/// Texte sans accent, sans majuscule ni ponctuation, pour chercher.
fn plain(s: &str) -> String {
    let one = |c: char| match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c if c.is_alphanumeric() => c,
        _ => ' ',
    };
    s.to_lowercase().chars().map(one).collect()
}

/// Force ressentie du passage le plus fort, sur un dixième de seconde, en décibels. L'oreille entend mal les
/// graves et mieux les aigus : pondération K de la norme UIT-R BS.1770.
pub fn loudness(v: &[[f32; 2]]) -> f32 {
    let mut out = vec![0.0f32; v.len()];
    for c in 0..2 {
        let (mut a, mut b) = ([0.0f64; 4], [0.0f64; 4]);
        for (o, x) in out.iter_mut().zip(v) {
            let y = biquad(&mut a, x[c] as f64, [1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]);
            let y = biquad(&mut b, y, [1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]);
            *o += (y * y) as f32;
        }
    }
    let n = (RATE / 10.0) as usize;
    let mut sum: f64 = 0.0;
    let mut best: f64 = 1e-12;
    for i in 0..out.len() {
        sum += out[i] as f64;
        if i >= n {
            sum -= out[i - n] as f64;
        }
        best = best.max(sum / n as f64);
    }
    -0.691 + 10.0 * best.log10() as f32
}

fn biquad(z: &mut [f64; 4], x: f64, b: [f64; 3], a: [f64; 2]) -> f64 {
    let y = b[0] * x + b[1] * z[0] + b[2] * z[1] - a[0] * z[2] - a[1] * z[3];
    *z = [x, z[0], y, z[2]];
    y
}

/// Retient les crêtes en douceur : la baisse de volume commence un peu avant elles.
fn limit(v: &mut [[f32; 2]]) {
    let ahead = (0.0015 * RATE) as usize;
    let want: Vec<f32> = v.iter().map(|s| (TOP / s[0].abs().max(s[1].abs()).max(1e-9)).min(1.0)).collect();
    let back = 1.0 - (-1.0 / (0.06 * RATE)).exp();
    // Le plus bas de ce qui arrive, puis une moyenne sur la même durée : le volume est juste à la crête.
    let mut low = vec![1.0f32; v.len()];
    let mut g = 1.0f32;
    for i in 0..v.len() {
        let next = want[i..(i + ahead + 1).min(v.len())].iter().fold(1.0f32, |a, b| a.min(*b));
        g = if next < g { next } else { g + (next - g) * back };
        low[i] = g;
    }
    let mut sum = ahead as f32;
    for i in 0..v.len() {
        sum += low[i] - if i >= ahead { low[i - ahead] } else { 1.0 };
        let k = sum / ahead as f32;
        v[i] = v[i].map(|x| (x * k).within(-TOP, TOP));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::FAMILIES;

    /// Ceux que le logiciel pose tout seul.
    const CAST: [Sfx; 19] = [
        Sfx::Whoosh, Sfx::LongWhoosh, Sfx::Whip, Sfx::Glitch, Sfx::Impact, Sfx::Punch, Sfx::Drop, Sfx::Metal, Sfx::Riser, Sfx::LongRiser,
        Sfx::Suck, Sfx::Click, Sfx::Pop, Sfx::Key, Sfx::Ding, Sfx::Fire, Sfx::Page, Sfx::Tear, Sfx::Shutter,
    ];

    #[test]
    fn every_sound_is_readable_clean_and_strikes_inside() {
        for s in Sfx::all() {
            let t = s.render();
            let name = s.label();
            assert!(t.frames.iter().flatten().all(|x| x.is_finite() && x.abs() <= TOP), "{name}");
            // Pas de claquement à la fin, et de quoi entendre.
            let last = t.frames[t.frames.len() - 1];
            assert!(last.iter().all(|x| x.abs() < 0.02), "{name} : {last:?}");
            assert!((-30.0..=-6.0).contains(&loudness(&t.frames)), "{name} : {}", loudness(&t.frames));
            assert!(t.hit < t.frames.len() as f64 / RATE as f64, "{name}");
            // Le son existe autour de son moment fort.
            let at = (t.hit * RATE as f64) as usize;
            let near = &t.frames[at.saturating_sub(960)..(at + 9600).min(t.frames.len())];
            assert!(near.iter().flatten().any(|x| x.abs() > 0.02), "{name}");
        }
    }

    #[test]
    fn every_sound_has_its_own_name_and_its_shelf() {
        let mut names: Vec<_> = Sfx::all().map(Sfx::label).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!((names.len(), n), (n, 321));
        for s in Sfx::all() {
            assert_eq!(FAMILIES.iter().filter(|f| f.1.contains(&s.group())).count(), 1, "{}", s.label());
        }
        for g in FAMILIES.iter().flat_map(|f| f.1) {
            assert!(Sfx::all().any(|s| s.group() == *g), "{g}");
        }
    }

    #[test]
    fn a_sound_is_found_in_french_or_english_without_accents() {
        let found = |w: &str| Sfx::all().filter(|s| s.answers(w)).map(Sfx::label).collect::<Vec<_>>();
        assert!(found("reussite").contains(&"Réussite, carillon"));
        assert!(found("PIÈCE tombe") == ["Pièce qui tombe"]);
        assert!(found("applause").len() >= 2 && found("clavier").len() >= 15);
        assert!(found("zzz").is_empty());
        assert_eq!(found("").len(), Sfx::all().count());
    }

    #[test]
    fn sounds_placed_by_the_software_are_loud_enough() {
        for s in CAST {
            let l = loudness(&s.render().frames);
            assert!((-20.0..=-7.0).contains(&l), "{} : {l}", s.label());
        }
    }

    /// Un petit haut-parleur ne rend rien sous 300 Hz : un impact fait seulement de graves y disparaît.
    #[test]
    fn hits_and_passages_are_heard_on_a_phone() {
        let phone = |v: &[[f32; 2]]| {
            let (w, q) = (std::f64::consts::TAU * 300.0 / RATE as f64, std::f64::consts::FRAC_1_SQRT_2);
            let (c, a) = (w.cos(), w.sin() / (2.0 * q));
            let (b, d) = ([(1.0 + c) / 2.0 / (1.0 + a), -(1.0 + c) / (1.0 + a), (1.0 + c) / 2.0 / (1.0 + a)], [-2.0 * c / (1.0 + a), (1.0 - a) / (1.0 + a)]);
            let mut out = v.to_vec();
            for side in 0..2 {
                for _ in 0..2 {
                    let mut z = [0.0; 4];
                    out.iter_mut().for_each(|x| x[side] = biquad(&mut z, x[side] as f64, b, d) as f32);
                }
            }
            out
        };
        for s in Sfx::all().filter(|s| ["Souffles", "Gestes vifs", "Aspirations", "Montées et descentes", "Chocs", "Cinéma", "Graves"].contains(&s.group())) {
            let t = s.render().frames;
            let lost = loudness(&t) - loudness(&phone(&t));
            assert!(lost < 13.0, "{} perd {lost:.1} dB", s.label());
        }
    }
}
