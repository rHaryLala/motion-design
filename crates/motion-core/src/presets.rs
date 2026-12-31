//! Animations toutes prêtes : entrée, sortie et boucle, sur le calque entier
//! ou étalées ligne par ligne, mot par mot, lettre par lettre.

use crate::anim::Ease;
use crate::model::Dir;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Preset {
    Fade,
    Blur,
    Slide,
    Reveal,
    Whip,
    ZoomIn,
    ZoomOut,
    Pop,
    Bounce,
    Spin,
    Flip,
    Turn,
    Wipe,
    Typewriter,
    Tracking,
    Draw,
    Flash,
}

impl Preset {
    pub const ALL: [Preset; 17] = [
        Preset::Blur,
        Preset::Reveal,
        Preset::Slide,
        Preset::Fade,
        Preset::Whip,
        Preset::Flash,
        Preset::Pop,
        Preset::ZoomIn,
        Preset::ZoomOut,
        Preset::Bounce,
        Preset::Spin,
        Preset::Flip,
        Preset::Turn,
        Preset::Wipe,
        Preset::Typewriter,
        Preset::Tracking,
        Preset::Draw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Fade => "Fondu",
            Preset::Blur => "Flou vers net",
            Preset::Slide => "Glissement",
            Preset::Reveal => "Dévoilement",
            Preset::Whip => "Balayage",
            Preset::ZoomIn => "Zoom avant",
            Preset::ZoomOut => "Zoom arrière",
            Preset::Pop => "Pop",
            Preset::Bounce => "Rebond",
            Preset::Spin => "Rotation",
            Preset::Flip => "Bascule 3D",
            Preset::Turn => "Pivot 3D",
            Preset::Wipe => "Volet",
            Preset::Typewriter => "Machine à écrire",
            Preset::Tracking => "Espacement",
            Preset::Draw => "Tracé",
            Preset::Flash => "Flash blanc",
        }
    }

    pub fn has_direction(self) -> bool {
        use Preset::*;
        matches!(self, Slide | Reveal | Whip | Bounce | Wipe | Flip | Turn | Spin)
    }

    /// Le mouvement est assez rapide pour mériter un flou de mouvement.
    pub fn wants_motion_blur(self) -> bool {
        matches!(self, Preset::Whip)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Whole,
    Line,
    Word,
    Letter,
}

impl Unit {
    pub const ALL: [(Unit, &'static str); 4] = [
        (Unit::Whole, "Tout"),
        (Unit::Line, "Lignes"),
        (Unit::Word, "Mots"),
        (Unit::Letter, "Lettres"),
    ];
}

/// Une entrée ou une sortie.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    pub preset: Preset,
    /// Durée totale en secondes, du premier mouvement au dernier.
    pub dur: f32,
    /// Attente avant de commencer (entrée uniquement).
    #[serde(default)]
    pub delay: f32,
    #[serde(default)]
    pub unit: Unit,
    /// 0 = tout ensemble, 1 = vraiment l'un après l'autre.
    pub stagger: f32,
    #[serde(default)]
    pub dir: Dir,
    /// Amplitude, 1 = normale.
    pub amount: f32,
    /// Départ doux et long freinage. Faux dans les projets d'avant, qui partent d'un coup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub glide: bool,
}

impl Motion {
    pub fn new(preset: Preset, dur: f32) -> Motion {
        let unit = if preset == Preset::Typewriter { Unit::Letter } else { Unit::Whole };
        Motion { preset, dur, delay: 0.0, unit, stagger: 0.6, dir: Dir::Up, amount: 1.0, glide: false }
    }
    /// Fluide : départ doux, long freinage.
    pub fn smooth(mut self) -> Motion {
        self.glide = true;
        self
    }
    pub fn by(mut self, unit: Unit, stagger: f32) -> Motion {
        (self.unit, self.stagger) = (unit, stagger);
        self
    }
    pub fn dir(mut self, dir: Dir) -> Motion {
        self.dir = dir;
        self
    }
    pub fn delay(mut self, d: f32) -> Motion {
        self.delay = d;
        self
    }
    pub fn amount(mut self, a: f32) -> Motion {
        self.amount = a;
        self
    }

    /// Progression 0..1 de l'élément `i` sur `n`, quand `t` secondes se sont écoulées.
    pub fn progress(&self, t: f32, i: usize, n: usize) -> f32 {
        let dur = self.dur.max(1e-3);
        let s = if n > 1 { self.stagger.clamp(0.0, 0.98) } else { 0.0 };
        let own = dur * (1.0 - s);
        let start = if n > 1 { dur * s * i as f32 / (n - 1) as f32 } else { 0.0 };
        ((t - start) / own).clamp(0.0, 1.0)
    }

    /// Quand un mouvement fluide en est au même point qu'un mouvement d'avant à `part` de sa durée.
    fn later(&self, part: f32) -> f32 {
        let moves = !matches!(self.preset, Preset::Typewriter | Preset::Flash | Preset::Fade | Preset::Tracking | Preset::Bounce | Preset::Wipe | Preset::Draw);
        if !moves {
            return part;
        }
        let goal = match self.preset {
            Preset::Pop => 0.8,
            // De face, une bascule se lit avant d'être finie.
            Preset::Flip => 0.7,
            _ => Ease::OutExpo.apply(part),
        };
        (0..=100).map(|i| i as f32 / 100.0).find(|p| Ease::Glide.apply(*p) >= goal).unwrap_or(1.0)
    }

    /// Instant de l'entrée, en secondes après son départ, où le premier de ses `n` éléments est là pour l'œil :
    /// c'est là qu'un bruitage doit tomber. Une sortie compte à rebours depuis la fin.
    pub fn lands(&self, n: usize) -> f32 {
        // Mesuré sur les images : la moitié du calque est en place (voir tests/bruitages.rs).
        let part = match self.preset {
            Preset::Typewriter => 0.0,
            // Le blanc jaillit tout de suite : c'est lui qu'on remarque.
            Preset::Flash => 0.05,
            Preset::Flip => 0.22,
            Preset::Pop => 0.34,
            // Le premier contact avec le sol.
            Preset::Bounce => 0.364,
            Preset::Slide | Preset::ZoomIn | Preset::Blur | Preset::Reveal => 0.4,
            Preset::ZoomOut | Preset::Turn | Preset::Fade | Preset::Tracking => 0.48,
            Preset::Spin | Preset::Wipe | Preset::Whip => 0.52,
            Preset::Draw => 0.66,
        };
        let part = if self.glide { self.later(part) } else { part };
        let s = if n > 1 { self.stagger.clamp(0.0, 0.98) } else { 0.0 };
        self.dur * (1.0 - s) * part
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoopPreset {
    Pulse,
    Float,
    Swing,
    Spin,
    Blink,
    Shake,
    Wave,
    /// Chaque lettre devient blanche à son tour, puis reprend sa couleur.
    Light,
}

impl LoopPreset {
    pub const ALL: [LoopPreset; 8] = [
        LoopPreset::Float,
        LoopPreset::Pulse,
        LoopPreset::Swing,
        LoopPreset::Spin,
        LoopPreset::Blink,
        LoopPreset::Shake,
        LoopPreset::Wave,
        LoopPreset::Light,
    ];

    /// Vrai si chaque lettre a son propre moment.
    pub fn by_letter(self) -> bool {
        matches!(self, LoopPreset::Wave | LoopPreset::Light)
    }

    pub fn label(self) -> &'static str {
        match self {
            LoopPreset::Pulse => "Pulsation",
            LoopPreset::Float => "Flottement",
            LoopPreset::Swing => "Balancement",
            LoopPreset::Spin => "Tourner",
            LoopPreset::Blink => "Clignoter",
            LoopPreset::Shake => "Tremblement",
            LoopPreset::Wave => "Vague de lettres",
            LoopPreset::Light => "Lettres qui s'allument",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoopMotion {
    pub preset: LoopPreset,
    /// Cycles par seconde.
    pub speed: f32,
    pub amount: f32,
    /// Avance au départ, en part de cycle : elle cale la répétition sur la musique.
    #[serde(default)]
    pub phase: f32,
    /// Nombre de tours avant de s'arrêter. 0 : sans fin.
    #[serde(default, skip_serializing_if = "is_none")]
    pub times: u32,
}

fn is_none(n: &u32) -> bool {
    *n == 0
}

impl LoopMotion {
    pub fn new(preset: LoopPreset) -> LoopMotion {
        let speed = match preset {
            LoopPreset::Float => 0.3,
            LoopPreset::Swing | LoopPreset::Pulse => 0.5,
            LoopPreset::Spin => 0.1,
            LoopPreset::Blink => 1.0,
            LoopPreset::Shake => 3.0,
            LoopPreset::Wave => 0.6,
            LoopPreset::Light => 1.0,
        };
        LoopMotion { preset, speed, amount: 1.0, phase: 0.0, times: 0 }
    }
}

/// Partie visible d'un élément pendant un dévoilement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    /// Le cadre de la ligne (ou du calque) : l'élément glisse derrière un bord invisible.
    Frame,
    /// Une part du cadre, comptée depuis un bord.
    Part { from: Dir, amount: f32 },
}

/// Transformation d'un élément (lettre, mot, ligne ou calque) à un instant donné.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fx {
    /// Décalage en pixels du projet.
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
    /// Degrés.
    pub rz: f32,
    pub rx: f32,
    pub ry: f32,
    pub alpha: f32,
    pub blur: f32,
    pub clip: Option<Clip>,
    /// Écartement supplémentaire depuis le centre, en part de la position.
    pub spread: f32,
    /// Portion du contour dessinée.
    pub draw: f32,
    /// 1 = entièrement blanc, en gardant la forme.
    pub flash: f32,
}

impl Default for Fx {
    fn default() -> Self {
        Fx {
            dx: 0.0,
            dy: 0.0,
            sx: 1.0,
            sy: 1.0,
            rz: 0.0,
            rx: 0.0,
            ry: 0.0,
            alpha: 1.0,
            blur: 0.0,
            clip: None,
            spread: 0.0,
            draw: 1.0,
            flash: 0.0,
        }
    }
}

impl Fx {
    pub fn and(mut self, o: Fx) -> Fx {
        self.dx += o.dx;
        self.dy += o.dy;
        self.sx *= o.sx;
        self.sy *= o.sy;
        self.rz += o.rz;
        self.rx += o.rx;
        self.ry += o.ry;
        self.alpha *= o.alpha;
        self.blur += o.blur;
        self.clip = self.clip.or(o.clip);
        self.spread += o.spread;
        self.draw *= o.draw;
        self.flash = self.flash.max(o.flash);
        self
    }
}

/// Dimensions utiles pour doser une animation.
#[derive(Clone, Copy, Debug)]
pub struct Extent {
    /// Taille de l'élément animé.
    pub w: f32,
    pub h: f32,
    /// Distance d'un glissement normal.
    pub step: f32,
    /// Hauteur du cadre de dévoilement.
    pub frame_h: f32,
    pub frame_w: f32,
    /// Distance pour sortir complètement de l'image.
    pub screen: f32,
}

/// État d'un élément pour une progression d'entrée `p` (0 = absent, 1 = en place).
/// Une sortie est la même animation, avec `p` qui redescend.
pub fn preset_fx(m: &Motion, p: f32, ext: Extent, exit: bool) -> Fx {
    let mut fx = Fx::default();
    if p >= 1.0 {
        return fx;
    }
    // `p` redescend de 1 à 0 en sortie : la même courbe accélère alors vers la fin.
    let ease = |e: Ease| e.apply(p);
    let e = ease(if m.glide { Ease::Glide } else { Ease::OutExpo });
    // Un mouvement fluide apparaît aussi en douceur.
    let seen = |k: f32| {
        let p = (p * if m.glide { (k * 0.7).max(1.0) } else { k }).min(1.0);
        if m.glide { p * p * (3.0 - 2.0 * p) } else { p }
    };
    let inv = 1.0 - e;
    // À l'entrée, « vers le haut » veut dire que l'élément vient du bas.
    let d = m.dir.vec();
    let sign = if exit { 1.0 } else { -1.0 };
    let a = m.amount;
    match m.preset {
        Preset::Fade => fx.alpha = seen(1.0),
        Preset::Blur => {
            fx.alpha = seen(1.6);
            fx.blur = inv * ext.step * 0.32 * a;
            fx.dx = sign * d.x * inv * ext.step * 0.35 * a;
            fx.dy = sign * d.y * inv * ext.step * 0.35 * a;
        }
        Preset::Slide => {
            fx.dx = sign * d.x * inv * ext.step * a;
            fx.dy = sign * d.y * inv * ext.step * a;
            // Un grand trajet part de loin : inutile de le faire apparaître en transparence.
            let far = a.max(1.0).powi(2);
            // Même ordre de calcul qu'avant, pour les mêmes images au pixel près.
            fx.alpha = if m.glide { seen(2.5 * far) } else { (p * 2.5 * far).min(1.0) };
        }
        Preset::Reveal => {
            fx.dx = sign * d.x * inv * ext.frame_w;
            fx.dy = sign * d.y * inv * ext.frame_h;
            fx.clip = Some(Clip::Frame);
        }
        Preset::Whip => {
            fx.dx = sign * d.x * inv * ext.screen * a;
            fx.dy = sign * d.y * inv * ext.screen * a;
        }
        Preset::ZoomIn => {
            let s = 1.0 - inv * (0.7 * a).min(1.0);
            (fx.sx, fx.sy) = (s, s);
            fx.alpha = seen(2.0);
        }
        Preset::ZoomOut => {
            let s = 1.0 + inv * 1.6 * a;
            (fx.sx, fx.sy) = (s, s);
            fx.alpha = seen(2.5);
        }
        Preset::Pop => {
            // Fluide, il dépasse à peine sa taille.
            let s = if m.glide { e + 0.06 * e * (e * std::f32::consts::PI).sin() } else { ease(Ease::Back).max(0.0) };
            (fx.sx, fx.sy) = (s, s);
            fx.alpha = seen(4.0);
        }
        Preset::Bounce => {
            let k = 1.0 - ease(Ease::Bounce);
            fx.dx = sign * d.x * k * ext.step * 2.5 * a;
            fx.dy = sign * -d.y * k * ext.step * 2.5 * a;
            fx.alpha = seen(4.0);
        }
        Preset::Spin => {
            let turn = if d.x + d.y > 0.0 { 1.0 } else { -1.0 };
            fx.rz = turn * inv * 120.0 * a;
            let s = 1.0 - inv * 0.6;
            (fx.sx, fx.sy) = (s, s);
            fx.alpha = seen(2.0);
        }
        Preset::Flip => {
            // Vers le haut ou le bas : bascule autour de l'axe horizontal.
            if d.y != 0.0 {
                fx.rx = -d.y * inv * 95.0 * a;
            } else {
                fx.ry = -d.x * inv * 95.0 * a;
            }
            fx.alpha = seen(3.0);
        }
        Preset::Turn => {
            if d.y != 0.0 {
                fx.rx = d.y * inv * 60.0 * a;
            } else {
                fx.ry = d.x * inv * 60.0 * a;
            }
            fx.dx = sign * d.x * inv * ext.step * 2.0;
            fx.dy = sign * d.y * inv * ext.step * 2.0;
            fx.alpha = seen(2.0);
        }
        Preset::Wipe => {
            let from = match m.dir {
                Dir::Up => Dir::Down,
                Dir::Down => Dir::Up,
                Dir::Left => Dir::Right,
                Dir::Right => Dir::Left,
            };
            // En sortie, le volet se referme dans le même sens.
            let from = if exit { m.dir } else { from };
            fx.clip = Some(Clip::Part { from, amount: ease(Ease::Smooth) });
        }
        Preset::Typewriter => fx.alpha = if p > 0.0 { 1.0 } else { 0.0 },
        Preset::Tracking => {
            fx.spread = inv * 0.45 * a;
            fx.alpha = seen(1.0);
        }
        Preset::Draw => fx.draw = ease(Ease::Smooth),
        Preset::Flash => {
            fx.alpha = (p * 12.0).min(1.0);
            fx.flash = 1.0 - Ease::Smooth.apply(((p - 0.3) / 0.7).max(0.0));
        }
    }
    fx
}

/// État d'une boucle à l'instant `t`. `i` décale la vague de lettres.
/// `i` : rang de la lettre, parmi `n`.
pub fn loop_fx(m: &LoopMotion, t: f32, i: usize, n: usize, step: f32) -> Fx {
    use std::f32::consts::TAU;
    let mut fx = Fx::default();
    let ph = t * m.speed + m.phase;
    let wave = (ph * TAU).sin();
    let a = m.amount;
    match m.preset {
        LoopPreset::Pulse => {
            let s = 1.0 + 0.04 * a * wave;
            (fx.sx, fx.sy) = (s, s);
        }
        LoopPreset::Float => {
            fx.dy = wave * step * 0.14 * a;
            fx.rz = (ph * TAU * 0.5).sin() * 0.8 * a;
        }
        LoopPreset::Swing => fx.rz = wave * 4.0 * a,
        LoopPreset::Spin => fx.rz = ph * 360.0 * if a < 0.0 { -1.0 } else { 1.0 },
        LoopPreset::Blink => fx.alpha = if ph.fract() < 0.5 { 1.0 } else { 1.0 - a.clamp(0.0, 1.0) },
        LoopPreset::Shake => {
            fx.dx = ((ph * 7.3).sin() + (ph * 12.9).sin()) * step * 0.02 * a;
            fx.dy = ((ph * 9.1).sin() + (ph * 15.7).sin()) * step * 0.02 * a;
            fx.rz = ((ph * 8.3).sin() + (ph * 11.1).sin()) * 0.4 * a;
        }
        LoopPreset::Wave => fx.dy = (ph * TAU - i as f32 * 0.55).sin() * step * 0.12 * a,
        LoopPreset::Light => {
            // Une lettre s'allume d'un coup, et s'éteint pendant que les deux suivantes s'allument.
            let turn = 1.0 / n.max(1) as f32;
            let x = ph - i as f32 * turn;
            let last = m.times > 0 && x >= m.times as f32;
            let u = (if n > 1 { x.rem_euclid(1.0) / turn } else { x.rem_euclid(1.0) * 5.0 }).max(0.0);
            if x >= 0.0 && !last {
                let v = if u < 0.12 { u / 0.12 } else { 1.0 - ((u - 1.0) / 1.6).clamp(0.0, 1.0) };
                fx.flash = v * v * (3.0 - 2.0 * v) * a.clamp(0.0, 1.0);
            }
        }
    }
    fx
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXT: Extent =
        Extent { w: 100.0, h: 50.0, step: 40.0, frame_h: 60.0, frame_w: 100.0, screen: 1920.0 };

    #[test]
    fn every_preset_ends_exactly_in_place() {
        for p in Preset::ALL {
            for exit in [false, true] {
                let m = Motion::new(p, 1.0);
                assert_eq!(preset_fx(&m, 1.0, EXT, exit), Fx::default(), "{p:?}");
                // Et sans saut visible juste avant.
                let near = preset_fx(&m, 0.995, EXT, exit);
                assert!(near.dx.abs() < 8.0 && near.dy.abs() < 8.0, "{p:?} {near:?}");
            }
        }
    }

    #[test]
    fn letters_light_up_one_after_another_then_stop() {
        let m = LoopMotion { speed: 2.0, times: 2, ..LoopMotion::new(LoopPreset::Light) };
        let lit = |t: f32| (0..5).map(|i| loop_fx(&m, t, i, 5, 40.0).flash).collect::<Vec<_>>();
        // Un tour dure une demi-seconde : chaque lettre a son dixième.
        for (i, t) in [(0, 0.05), (1, 0.15), (4, 0.45), (0, 0.55), (4, 0.95)] {
            let v = lit(t);
            assert!(v[i] == 1.0 && v.iter().filter(|x| **x > 0.9).count() == 1, "{t} {v:?}");
        }
        // Celle d'avant s'éteint déjà.
        assert!((0.1..0.99).contains(&lit(0.25)[1]), "{:?}", lit(0.25));
        assert_eq!(lit(1.5), [0.0; 5]);
        // Un calque d'un seul morceau s'allume d'un coup.
        assert_eq!(loop_fx(&m, 0.03, 0, 1, 40.0).flash, 1.0);
        assert_eq!(serde_json::to_string(&LoopMotion::new(LoopPreset::Wave)).unwrap().contains("times"), false);
    }

    #[test]
    fn every_preset_hides_the_element_at_the_start() {
        for p in Preset::ALL {
            let fx = preset_fx(&Motion::new(p, 1.0), 0.0, EXT, false);
            let hidden = fx.alpha == 0.0
                || fx.draw == 0.0
                || fx.dy.abs() >= EXT.frame_h
                || matches!(fx.clip, Some(Clip::Part { amount, .. }) if amount == 0.0);
            assert!(hidden, "{p:?} {fx:?}");
        }
    }

    #[test]
    fn upward_motion_enters_from_below_and_leaves_above() {
        let m = Motion::new(Preset::Slide, 1.0).dir(Dir::Up);
        assert!(preset_fx(&m, 0.1, EXT, false).dy > 0.0);
        assert!(preset_fx(&m, 0.1, EXT, true).dy < 0.0);
        let b = Motion::new(Preset::Blur, 1.0).dir(Dir::Up);
        assert!(preset_fx(&b, 0.1, EXT, false).dy > 0.0);
        assert!(preset_fx(&b, 0.1, EXT, true).dy < 0.0);
    }

    #[test]
    fn stagger_starts_items_one_after_another_and_ends_on_time() {
        let m = Motion::new(Preset::Fade, 2.0).by(Unit::Word, 0.8);
        assert!(m.progress(0.2, 0, 5) > 0.0);
        assert_eq!(m.progress(0.2, 4, 5), 0.0);
        assert!((m.progress(2.0, 4, 5) - 1.0).abs() < 1e-5);
        assert!(m.progress(1.0, 1, 5) > m.progress(1.0, 3, 5));
    }

    /// Aucune image ne saute : le plus grand pas d'un mouvement fluide est bien plus court que celui d'avant.
    #[test]
    fn a_smooth_motion_starts_and_stops_gently() {
        let ext = Extent { w: 400.0, h: 100.0, step: 90.0, frame_h: 100.0, frame_w: 400.0, screen: 1900.0 };
        for preset in [Preset::Slide, Preset::Reveal, Preset::Whip, Preset::Turn, Preset::Blur] {
            let steps = |m: Motion| {
                let y = |i: i32| preset_fx(&m, i as f32 / 48.0, ext, false).dy;
                (0..48).map(|i| (y(i + 1) - y(i)).abs() / y(0).abs()).collect::<Vec<f32>>()
            };
            let (old, new) = (steps(Motion::new(preset, 0.8)), steps(Motion::new(preset, 0.8).smooth()));
            assert!(old[0] > 0.12 && new[0] < 0.02, "{preset:?} part d'un coup : {} {}", old[0], new[0]);
            assert!(new[47] < 0.002 && new.iter().fold(0.0f32, |a, b| a.max(*b)) < 0.075, "{preset:?} {new:?}");
            // La vitesse change peu d'une image à l'autre.
            assert!(new.windows(2).all(|w| (w[1] - w[0]).abs() < 0.02), "{preset:?} {new:?}");
        }
        let json = serde_json::to_string(&Motion::new(Preset::Slide, 0.8)).unwrap();
        assert!(!json.contains("glide"), "un ancien projet s'enregistre comme avant");
    }
}
