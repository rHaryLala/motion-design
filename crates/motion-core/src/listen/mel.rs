//! Le son tel que le moteur d'écoute le lit : l'énergie de 128 bandes, cent fois par seconde.

use crate::rhythm::{WINDOW, fft};

/// Cadence attendue.
pub const RATE: usize = 16_000;
/// Avance entre deux colonnes.
pub const HOP: usize = 160;
pub const BANDS: usize = 128;
const HANN: usize = 400;
const BINS: usize = WINDOW / 2 + 1;

/// Colonnes de 128 bandes, rangées bande par bande, centrées et ramenées à la même échelle. Le nombre de colonnes suit.
pub fn mel(x: &[f32]) -> (Vec<f32>, usize) {
    let n = x.len() / HOP;
    let mut out = vec![0.0f32; n * BANDS];
    if n < 2 {
        return (out, n);
    }
    let tau = std::f32::consts::TAU;
    let wheel: Vec<(f32, f32)> =
        (0..WINDOW / 2).map(|i| (tau * i as f32 / WINDOW as f32).sin_cos()).map(|(s, c)| (c, -s)).collect();
    let pad = (WINDOW - HANN) / 2;
    let mut hann = [0.0f32; WINDOW];
    for (i, w) in hann[pad..pad + HANN].iter_mut().enumerate() {
        *w = 0.5 - 0.5 * (tau * i as f32 / (HANN - 1) as f32).cos();
    }
    let bank = bank();
    // Les aigus de la voix, plus faibles, sont relevés.
    let at = |i: isize| match i {
        0 => x[0],
        i if i < 0 || i as usize >= x.len() => 0.0,
        i => x[i as usize] - 0.97 * x[i as usize - 1],
    };
    for k in 0..n {
        let from = (k * HOP) as isize - WINDOW as isize / 2;
        let mut z: [(f32, f32); WINDOW] = std::array::from_fn(|i| (at(from + i as isize) * hann[i], 0.0));
        fft(&mut z, &wheel);
        for (b, (first, w)) in bank.iter().enumerate() {
            let e: f32 = z[*first..].iter().zip(w).map(|(c, w)| (c.0 * c.0 + c.1 * c.1) * w).sum();
            out[b * n + k] = (e + 2f32.powi(-24)).ln();
        }
    }
    for row in out.chunks_exact_mut(n) {
        let mean = row.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
        let var = row.iter().map(|v| (*v as f64 - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
        row.iter_mut().for_each(|v| *v = ((*v as f64 - mean) / (var.sqrt() + 1e-5)) as f32);
    }
    (out, n)
}

/// Filtres en triangle, serrés dans les graves comme l'oreille : première fréquence, puis poids.
fn bank() -> Vec<(usize, Vec<f32>)> {
    let step = 6.4f64.ln() / 27.0;
    let mel = |f: f64| if f >= 1000.0 { 15.0 + (f / 1000.0).ln() / step } else { f * 3.0 / 200.0 };
    let hz = |m: f64| if m >= 15.0 { 1000.0 * (step * (m - 15.0)).exp() } else { m * 200.0 / 3.0 };
    let top = mel(RATE as f64 / 2.0);
    let edge = |i: usize| hz(top * i as f64 / (BANDS + 1) as f64);
    let freq = |k: usize| k as f64 * RATE as f64 / WINDOW as f64;
    (0..BANDS)
        .map(|b| {
            let (a, c, d) = (edge(b), edge(b + 1), edge(b + 2));
            let w = |k: usize| ((freq(k) - a) / (c - a)).min((d - freq(k)) / (d - c)).max(0.0) * 2.0 / (d - a);
            let first = (0..BINS).find(|k| w(*k) > 0.0).unwrap_or(0);
            (first, (first..BINS).map(|k| w(k) as f32).take_while(|w| *w > 0.0).collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_values_the_engine_was_trained_with() {
        let x: Vec<f32> = (0..RATE)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let tau = std::f64::consts::TAU;
                (0.3 * (tau * (200.0 + 900.0 * t) * t).sin() * (0.2 + t) + 0.05 * (tau * 3100.0 * t).sin()) as f32
            })
            .collect();
        let (m, n) = mel(&x);
        assert_eq!((m.len(), n), (12_800, 100));
        // Calculées par l'original, `nemo128.onnx`.
        let known = [(0, 0, 6.6469), (5, 10, 0.4522), (20, 50, -0.5561), (40, 99, 0.7581), (64, 33, -0.6671), (90, 70, -0.11)];
        for (b, k, v) in known {
            assert!((m[b * n + k] - v).abs() < 1e-3, "{b} {k} : {} au lieu de {v}", m[b * n + k]);
        }
    }

    #[test]
    fn almost_no_sound_is_not_a_problem() {
        assert_eq!(mel(&[]).1, 0);
        assert_eq!(mel(&[0.1; 200]).1, 1);
        assert!(mel(&vec![0.0; 1600]).0.iter().all(|v| v.is_finite()));
    }
}
