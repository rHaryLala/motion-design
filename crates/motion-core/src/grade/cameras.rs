//! Le point de départ de chaque appareil : ramener son image, selon le profil choisi au tournage, au même rendu
//! ordinaire. Les styles se posent ensuite par-dessus, et donnent la même chose d'un appareil à l'autre.
//!
//! Les profils « log » suivent les formules publiées par les marques. Les autres sont des réglages à l'œil, à retoucher.

use super::{Recipe, Step, Tone};
use crate::model::{Vec2, vec2};

pub struct Profile {
    pub name: &'static str,
    pub about: &'static str,
    make: fn(&mut Recipe),
}

pub struct Camera {
    pub name: &'static str,
    /// Comment l'appareil nomme ce réglage dans ses menus.
    pub menu: &'static str,
    pub profiles: &'static [Profile],
}

/// Correction de départ : elle passe avant toutes les autres.
pub fn base(camera: usize, profile: usize) -> Step {
    let c = &CAMERAS[camera];
    let mut s = Step::new(&format!("{} · {}", c.name, c.profiles[profile].name));
    (c.profiles[profile].make)(&mut s.recipe);
    s
}

/// L'appareil et le profil d'une correction de départ.
pub fn known(name: &str) -> Option<(usize, usize)> {
    let (c, p) = name.split_once(" · ")?;
    let c = CAMERAS.iter().position(|k| k.name == c)?;
    Some((c, CAMERAS[c].profiles.iter().position(|k| k.name == p)?))
}

/// Une image « log » redevenue ordinaire. `open` rend la lumière d'une valeur enregistrée, 0,18 pour un gris moyen.
fn log(open: fn(f32) -> f32) -> Vec<Vec2> {
    let white = open(1.0);
    let end = |v: f32| {
        let l = open(v).max(0.0);
        let l = l * (1.0 + l / (white * white)) / (1.0 + l);
        let e = if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        // Un peu de contraste, autour du gris moyen.
        let k = e.clamp(0.0, 1.0);
        (k + 0.35 * k * (1.0 - k) * (k - 0.43)).clamp(0.0, 1.0)
    };
    let most = end(1.0);
    (0..=16).map(|i| i as f32 / 16.0).map(|v| vec2(v, end(v) / most)).collect()
}

fn slog3(v: f32) -> f32 {
    let c = v * 1023.0;
    if c >= 171.210_3 { 10f32.powf((c - 420.0) / 261.5) * 0.19 - 0.01 } else { (c - 95.0) * 0.01125 / (171.210_3 - 95.0) }
}
fn slog2(v: f32) -> f32 {
    let y = (v * 1023.0 - 64.0) / 876.0;
    0.9 * 219.0 / 155.0 * (10f32.powf((y - 0.646_596) / 0.432_699) - 0.037_584)
}
fn clog(v: f32) -> f32 {
    let y = (v * 1023.0 - 64.0) / 876.0;
    0.9 * (10f32.powf((y - 0.073_059_7) / 0.529_136) - 1.0) / 10.1596
}
fn clog3(v: f32) -> f32 {
    0.9 * if v > 0.152_778_9 { (10f32.powf((v - 0.122_405_37) / 0.367_268_45) - 1.0) / 14.98325 } else { (v - 0.125_122_19) / 1.975_479_8 }
}
fn nlog(v: f32) -> f32 {
    let c = v * 1023.0;
    if c < 452.0 { (c / 650.0).powi(3) - 0.0075 } else { ((c - 619.0) / 150.0).exp() }
}

/// Les rouges de Canon tirent la peau vers le rose : un rien vers l'orange.
fn canon(r: &mut Recipe) {
    r.curves.hue = vec![vec2(0.0, 0.52), vec2(0.06, 0.508), vec2(0.17, 0.5), vec2(0.6, 0.5), vec2(0.92, 0.51)];
    r.curves.hue_sat = vec![vec2(0.0, 0.46), vec2(0.12, 0.5), vec2(0.6, 0.5), vec2(0.93, 0.48)];
}
/// La peau de Sony tire vers le jaune et le vert.
fn sony(r: &mut Recipe) {
    r.tone.tint = 0.045;
    r.curves.hue = vec![vec2(0.0, 0.5), vec2(0.09, 0.485), vec2(0.16, 0.49), vec2(0.3, 0.51), vec2(0.6, 0.5)];
    r.curves.hue_sat = vec![vec2(0.05, 0.51), vec2(0.17, 0.45), vec2(0.33, 0.46), vec2(0.6, 0.5)];
}
/// Les jaunes et les verts de Nikon sont un peu vifs.
fn nikon(r: &mut Recipe) {
    r.tone.tint = 0.025;
    r.curves.hue_sat = vec![vec2(0.03, 0.5), vec2(0.16, 0.46), vec2(0.33, 0.45), vec2(0.6, 0.49)];
}
/// Rendu de la marque : contraste et couleurs déjà poussés, qu'on détend pour laisser de la place au style.
fn strong(r: &mut Recipe) {
    (r.tone.contrast, r.tone.highs, r.tone.lows) = (-0.06, -0.22, 0.14);
}
fn soft(r: &mut Recipe) {
    (r.tone.contrast, r.tone.highs, r.tone.vibrance) = (0.14, -0.1, 0.22);
}
/// Des couleurs saturées par l'appareil lui-même.
fn vivid(r: &mut Recipe) {
    strong(r);
    (r.tone.contrast, r.tone.sat) = (-0.14, -0.2);
}

const LOG: &str = "Une image grise et délavée sur l'appareil. Expose bien : un log trop sombre donne du grain.";
const STANDARD: &str = "Le réglage d'origine, si tu n'as rien changé";
const VIVID: &str = "Couleurs et contraste poussés par l'appareil";

pub const CAMERAS: [Camera; 8] = [
    Camera { name: "Canon EOS 6D", menu: "Style d'image", profiles: &[
        Profile { name: "Standard", about: STANDARD, make: |r| (canon(r), strong(r)).1 },
        Profile { name: "Neutre", about: "« Neutre » ou « Fidèle », pour garder de quoi étalonner", make: |r| (canon(r), soft(r)).1 },
        Profile { name: "Paysage", about: "Verts et bleus poussés par l'appareil", make: |r| (canon(r), vivid(r)).1 },
        Profile { name: "Plat", about: "« Neutre » avec le contraste au plus bas", make: |r| {
            canon(r);
            r.curves.light = vec![vec2(0.0, 0.0), vec2(0.12, 0.07), vec2(0.28, 0.22), vec2(0.5, 0.52), vec2(0.75, 0.81), vec2(1.0, 1.0)];
            (r.tone.highs, r.tone.sat, r.tone.vibrance) = (-0.08, 0.08, 0.2);
        } },
        Profile { name: "CineStyle", about: "Le style gratuit de Technicolor, si tu l'as installé dans l'appareil", make: |r| {
            canon(r);
            r.curves.light = vec![vec2(0.0, 0.0), vec2(0.07, 0.01), vec2(0.2, 0.09), vec2(0.35, 0.27), vec2(0.5, 0.5), vec2(0.7, 0.78), vec2(0.88, 0.95), vec2(1.0, 1.0)];
            (r.tone.sat, r.tone.vibrance) = (0.14, 0.2);
        } },
    ] },
    Camera { name: "Sony Alpha 6000", menu: "Modes créatifs", profiles: &[
        Profile { name: "Standard", about: STANDARD, make: |r| (sony(r), strong(r)).1 },
        Profile { name: "Neutre", about: "« Neutre », pour garder de quoi étalonner", make: |r| (sony(r), soft(r)).1 },
        Profile { name: "Éclatant", about: VIVID, make: |r| (sony(r), vivid(r)).1 },
        Profile { name: "Plat", about: "« Neutre » avec contraste et saturation au plus bas", make: |r| {
            sony(r);
            r.curves.light = vec![vec2(0.0, 0.0), vec2(0.12, 0.065), vec2(0.28, 0.21), vec2(0.5, 0.52), vec2(0.75, 0.82), vec2(1.0, 1.0)];
            (r.tone.highs, r.tone.sat, r.tone.vibrance) = (-0.1, 0.2, 0.22);
        } },
    ] },
    Camera { name: "Nikon série D", menu: "Picture Control", profiles: &[
        Profile { name: "Standard", about: STANDARD, make: |r| (nikon(r), strong(r)).1 },
        Profile { name: "Neutre", about: "« Neutre », pour garder de quoi étalonner", make: |r| (nikon(r), soft(r)).1 },
        Profile { name: "Saturé", about: VIVID, make: |r| (nikon(r), vivid(r)).1 },
        Profile { name: "Uniforme", about: "« Uniforme » (Flat), sur les Nikon qui l'ont : D750, D810, D850, D500, D7200, D7500, D5500, D5600…", make: |r| {
            nikon(r);
            r.curves.light = vec![vec2(0.0, 0.0), vec2(0.15, 0.075), vec2(0.35, 0.265), vec2(0.55, 0.54), vec2(0.78, 0.83), vec2(1.0, 1.0)];
            (r.tone.sat, r.tone.vibrance) = (0.24, 0.2);
        } },
    ] },
    Camera { name: "Canon récent", menu: "Canon Log", profiles: &[
        Profile { name: "C-Log", about: LOG, make: |r| (r.curves.light, r.tone.sat) = (log(clog), 0.16) },
        Profile { name: "C-Log 3", about: LOG, make: |r| (r.curves.light, r.tone.sat) = (log(clog3), 0.2) },
    ] },
    Camera { name: "Sony récent", menu: "Profil d'image", profiles: &[
        Profile { name: "S-Log2", about: LOG, make: |r| (r.curves.light, r.tone.sat) = (log(slog2), 0.24) },
        Profile { name: "S-Log3", about: LOG, make: |r| (r.curves.light, r.tone.sat) = (log(slog3), 0.28) },
    ] },
    Camera { name: "Nikon récent", menu: "N-Log", profiles: &[
        Profile { name: "N-Log", about: LOG, make: |r| (r.curves.light, r.tone.sat) = (log(nlog), 0.3) },
    ] },
    Camera { name: "Drone DJI", menu: "Couleur", profiles: &[
        Profile { name: "Normal", about: STANDARD, make: |r| {
            strong(r);
            r.curves.hue_sat = vec![vec2(0.05, 0.5), vec2(0.3, 0.44), vec2(0.6, 0.46), vec2(0.9, 0.5)];
        } },
        Profile { name: "D-Cinelike", about: "L'image douce de DJI", make: |r| {
            r.curves.light = vec![vec2(0.0, 0.0), vec2(0.15, 0.085), vec2(0.35, 0.29), vec2(0.55, 0.56), vec2(0.78, 0.84), vec2(1.0, 1.0)];
            (r.tone.sat, r.tone.vibrance) = (0.14, 0.2);
        } },
    ] },
    Camera { name: "Téléphone", menu: "Vidéo", profiles: &[
        Profile { name: "Standard", about: "Un téléphone accentue déjà le contraste, les couleurs et le ciel", make: |r| {
            r.tone = Tone { contrast: -0.1, highs: -0.28, lows: -0.08, sat: -0.08, ..Tone::default() };
            r.curves.hue_sat = vec![vec2(0.05, 0.5), vec2(0.3, 0.45), vec2(0.58, 0.44), vec2(0.9, 0.5)];
        } },
    ] },
];

#[cfg(test)]
mod tests {
    use super::super::color::{cooked, luma};
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn a_log_picture_gets_its_middle_gray_back() {
        // Valeurs publiées pour une charte grise à 18 %.
        for (open, gray) in [(slog3 as fn(f32) -> f32, 420.0), (slog2, 347.0), (clog, 351.0), (clog3, 351.0), (nlog, 372.0)] {
            let l = open(gray / 1023.0);
            assert!((l - 0.18).abs() < 0.006, "{gray} : {l}");
            let v = super::super::color::curve(&log(open), gray / 1023.0);
            assert!((0.38..0.5).contains(&v), "{gray} → {v}");
        }
    }

    #[test]
    fn every_camera_keeps_its_steps_of_gray_in_order() {
        for (c, cam) in CAMERAS.iter().enumerate() {
            for p in 0..cam.profiles.len() {
                let s = base(c, p);
                assert_eq!(known(&s.name), Some((c, p)));
                let gray = |v: f32| cooked(std::slice::from_ref(&s.recipe), &BTreeMap::new(), [v; 3]);
                let all: Vec<_> = (0..=100).map(|i| gray(i as f32 / 100.0)).collect();
                assert!(all.windows(2).all(|w| luma(w[1]) >= luma(w[0]) - 1e-3), "{}", s.name);
                assert!(luma(all[0]) < 0.02 && luma(all[100]) > 0.93, "{} : {:?} {:?}", s.name, all[0], all[100]);
                let far = all.iter().map(|g| g.iter().fold(0.0f32, |a, v| a.max((v - g[1]).abs()))).fold(0.0, f32::max);
                assert!(far < 0.035, "{} teinte les gris de {far}", s.name);
            }
        }
        assert_eq!(known("Correction 1"), None);
        assert_eq!(known("Canon EOS 6D · Rien"), None);
    }
}
