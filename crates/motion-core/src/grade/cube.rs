//! Les styles des fichiers « .cube », que donnent DaVinci Resolve, Premiere Pro et les fabricants de caméras.

use std::collections::BTreeMap;
use crate::Within;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Au-delà, le fichier est ramené à cette taille.
const MOST: usize = 65;

/// Une grille de couleurs, le rouge variant le plus vite.
#[derive(Clone, Debug, PartialEq)]
pub struct Cube {
    pub name: String,
    side: usize,
    data: Vec<[u16; 3]>,
}

/// Entre les huit points qui entourent une couleur.
fn grid(side: usize, data: impl Fn(usize) -> [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let u = c.map(|v| v.clamp(0.0, 1.0) * (side - 1) as f32);
    let i = u.map(|v| (v as usize).min(side - 2));
    let t: [f32; 3] = std::array::from_fn(|n| u[n] - i[n] as f32);
    let mut out = [0.0; 3];
    for k in 0..8 {
        let at = [k & 1, k >> 1 & 1, k >> 2];
        let w: f32 = (0..3).map(|n| if at[n] == 1 { t[n] } else { 1.0 - t[n] }).product();
        let p = data((i[0] + at[0]) + (i[1] + at[1]) * side + (i[2] + at[2]) * side * side);
        (0..3).for_each(|n| out[n] += p[n] * w);
    }
    out
}

impl Cube {
    fn pack(name: &str, side: usize, data: &[[f32; 3]]) -> Cube {
        let data = data.iter().map(|c| c.map(|v| (v.within(0.0, 1.0) * 65535.0 + 0.5) as u16)).collect();
        Cube { name: name.into(), side, data }
    }

    /// Lit le texte d'un fichier. `name` : son nom, sans l'extension.
    pub fn read(name: &str, text: &str) -> Result<Cube, String> {
        let bad = || "Ce fichier « .cube » est abîmé ou incomplet.".to_string();
        let (mut one, mut three) = (0usize, 0usize);
        let (mut lo, mut hi) = ([0.0f32; 3], [1.0f32; 3]);
        let mut rows: Vec<[f32; 3]> = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some(first) = line.split_whitespace().next() else { continue };
            let nums = |from: usize| -> Option<Vec<f32>> { line.split_whitespace().skip(from).map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite())).collect() };
            let size = || nums(1).and_then(|v| v.first().map(|v| *v as usize)).ok_or_else(bad);
            let three_of = |v: Option<Vec<f32>>| v.and_then(|v| <[f32; 3]>::try_from(v).ok()).ok_or_else(bad);
            match first {
                "LUT_3D_SIZE" => three = size()?,
                "LUT_1D_SIZE" => one = size()?,
                "DOMAIN_MIN" => lo = three_of(nums(1))?,
                "DOMAIN_MAX" => hi = three_of(nums(1))?,
                "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {
                    let v = nums(1).filter(|v| v.len() == 2).ok_or_else(bad)?;
                    (lo, hi) = ([v[0]; 3], [v[1]; 3]);
                }
                f if f.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) => rows.push(three_of(nums(0))?),
                _ => {}
            }
        }
        if !(one == 0 || (2..=65536).contains(&one)) || !(three == 0 || (2..=256).contains(&three)) || one + three == 0 {
            return Err("Ce fichier ne contient pas de style « .cube ».".into());
        }
        if rows.len() != one + three.pow(3) || (0..3).any(|n| hi[n] - lo[n] < 1e-6) {
            return Err(bad());
        }
        let (line, cube) = rows.split_at(one);
        let plain = lo == [0.0; 3] && hi == [1.0; 3];
        if one == 0 && plain && three <= MOST {
            return Ok(Cube::pack(name, three, cube));
        }
        // Une courbe avant la grille, une autre étendue ou une grille énorme : tout devient une grille simple.
        let at = |c: [f32; 3]| {
            let mut c: [f32; 3] = std::array::from_fn(|n| ((c[n] - lo[n]) / (hi[n] - lo[n])).clamp(0.0, 1.0));
            if one > 0 {
                c = std::array::from_fn(|n| {
                    let u = c[n] * (one - 1) as f32;
                    let i = (u as usize).min(one - 2);
                    line[i][n] + (line[i + 1][n] - line[i][n]) * (u - i as f32)
                });
            }
            if three > 0 { grid(three, |i| cube[i], c) } else { c }
        };
        let n = MOST;
        let all: Vec<[f32; 3]> = (0..n * n * n).map(|i| at([i % n, i / n % n, i / n / n].map(|v| v as f32 / (n - 1) as f32))).collect();
        Ok(Cube::pack(name, n, &all))
    }

    /// Le même style, écrit pour les autres logiciels.
    pub fn text(&self) -> String {
        use std::fmt::Write;
        let mut out = format!("TITLE \"{}\"\nLUT_3D_SIZE {}\n", self.name.replace(['"', '\n', '\r'], " "), self.side);
        for c in &self.data {
            let [r, g, b] = c.map(|v| v as f32 / 65535.0);
            _ = writeln!(out, "{r:.6} {g:.6} {b:.6}");
        }
        out
    }

    /// Une grille faite d'un calcul.
    pub fn of(name: &str, side: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> Cube {
        let n = side.within(2, MOST);
        let all: Vec<[f32; 3]> = (0..n * n * n).map(|i| f([i % n, i / n % n, i / n / n].map(|v| v as f32 / (n - 1) as f32))).collect();
        Cube::pack(name, n, &all)
    }

    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        grid(self.side, |i| self.data[i].map(|v| v as f32 / 65535.0), c)
    }

    /// Toujours le même numéro pour le même contenu : importé deux fois, un style n'est rangé qu'une.
    pub fn id(&self) -> u64 {
        // Le même contenu a toujours le même numéro.
        let mut h = 0xcbf29ce484222325u64 ^ self.side as u64;
        for v in self.data.iter().flatten() {
            h = (h ^ *v as u64).wrapping_mul(0x100000001b3);
        }
        // Les fichiers projet gardent les nombres jusqu'à cette taille sans les arrondir.
        h & ((1 << 53) - 1)
    }
}

#[derive(Serialize, Deserialize)]
struct Written {
    name: String,
    side: usize,
    data: String,
}

impl Serialize for Cube {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = self.data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        Written { name: self.name.clone(), side: self.side, data: STANDARD.encode(bytes) }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Cube {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Cube, D::Error> {
        let w = Written::deserialize(d)?;
        let bad = || serde::de::Error::custom("style de couleurs illisible");
        let bytes = STANDARD.decode(&w.data).map_err(|_| bad())?;
        if !(2..=MOST).contains(&w.side) || bytes.len() != w.side.pow(3) * 6 {
            return Err(bad());
        }
        let data = bytes.chunks_exact(6).map(|c| std::array::from_fn(|n| u16::from_le_bytes([c[2 * n], c[2 * n + 1]]))).collect();
        Ok(Cube { name: w.name, side: w.side, data })
    }
}

/// Styles rencontrés depuis l'ouverture du logiciel : un calque copié dans un autre projet y retrouve le sien.
static MET: std::sync::Mutex<BTreeMap<u64, std::sync::Arc<Cube>>> = std::sync::Mutex::new(BTreeMap::new());

/// Se souvient de ces styles.
pub fn meet(all: &BTreeMap<u64, std::sync::Arc<Cube>>) {
    let mut met = MET.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().for_each(|(id, c)| _ = met.entry(*id).or_insert_with(|| c.clone()));
}

pub fn met(id: u64) -> Option<std::sync::Arc<Cube>> {
    MET.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_file_is_read_as_other_programs_write_it() {
        let text = "\u{feff}# fait ailleurs\r\nTITLE \"Essai\"\r\n\r\nLUT_3D_SIZE 2\r\nDOMAIN_MIN 0 0 0\r\nDOMAIN_MAX 1.0 1.0 1.0\r\n0 0 0\r\n1 0 0\r\n0 0.5 0\r\n1 0.5 0\r\n0 0 1\r\n1 0 1\r\n0 0.5 1\r\n1 0.5 1\r\n";
        let c = Cube::read("Essai", text).unwrap();
        assert!(far(c.at([0.3, 0.8, 0.6]), [0.3, 0.4, 0.6]) < 1e-3);
        let again = Cube::read("Essai", &c.text()).unwrap();
        assert_eq!((again.id(), again.side), (c.id(), 2));
        let kept: Cube = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(kept, c);
    }

    #[test]
    fn curves_and_other_ranges_become_a_plain_grid() {
        let one = Cube::read("Courbe", "LUT_1D_SIZE 3\n0 0 0\n0.7 0.5 0.3\n1 1 1\n").unwrap();
        assert!(far(one.at([0.5; 3]), [0.7, 0.5, 0.3]) < 1e-3);
        let mut wide = String::from("LUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n");
        (0..8).for_each(|i| wide += &format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2));
        assert!(far(Cube::read("Large", &wide).unwrap().at([0.8; 3]), [0.4; 3]) < 1e-3);
    }

    #[test]
    fn a_broken_file_is_refused_with_words() {
        for t in ["", "bonjour", "LUT_3D_SIZE 2\n0 0 0\n", "LUT_3D_SIZE 99999\n", "LUT_3D_SIZE 2\nnan 0 0\n", "LUT_3D_SIZE x\n", "LUT_3D_SIZE 2\n0 0\n"] {
            assert!(Cube::read("x", t).is_err(), "{t}");
        }
        for t in [r#"{"name":"a","side":2,"data":"AAAA"}"#, r#"{"name":"a","side":9999999,"data":""}"#, r#"{"name":"a","side":0,"data":""}"#] {
            assert!(serde_json::from_str::<Cube>(t).is_err());
        }
    }
}
