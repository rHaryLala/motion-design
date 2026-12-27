//! « Mes sons » : les fichiers son que la personne garde sous la main d'un projet à l'autre. Le logiciel en
//! range une copie dans son dossier ; un projet qui en utilise un garde le sien.

use crate::app::{data_dir, is_sound, is_video};
use crate::doc::Drag;
use motion_core::{Audio, Sfx};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Ce qu'une tuile montre d'un son.
pub struct Shape {
    /// Hauteur de l'onde, de 0 à 1, à intervalles réguliers.
    pub bars: Vec<f32>,
    pub secs: f64,
}

impl Shape {
    pub fn of(a: &Audio) -> Shape {
        const BARS: usize = 34;
        let secs = a.duration();
        let step = secs / BARS as f64;
        let bars: Vec<f32> = (0..BARS).map(|i| a.peak(i as f64 * step, (i + 1) as f64 * step)).collect();
        // Un son discret se lit aussi bien qu'un son fort.
        let top = bars.iter().fold(0.05f32, |m, v| m.max(*v));
        Shape { bars: bars.into_iter().map(|v| v / top).collect(), secs }
    }
}

pub struct Mine {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
}

#[derive(Default)]
pub struct State {
    pub list: Vec<Mine>,
    /// Le dossier a été lu.
    pub seen: bool,
    next: u64,
    /// Ondes déjà dessinées ; une erreur pour un fichier devenu illisible.
    pub shapes: HashMap<Drag, Result<Shape, String>>,
    /// Son qu'on écoute, depuis quand, et sa durée.
    pub ear: Option<(Drag, Instant, f64)>,
}

impl State {
    /// Ajoute un fichier déjà rangé dans le dossier, à sa place dans l'ordre alphabétique.
    pub fn insert(&mut self, path: PathBuf) -> Drag {
        if let Some(m) = self.list.iter().find(|m| m.path == path) {
            return Drag::Mine(m.id);
        }
        self.next += 1;
        let name = pretty(&path);
        let key = name.to_lowercase();
        let at = self.list.iter().position(|m| m.name.to_lowercase() > key).unwrap_or(self.list.len());
        self.list.insert(at, Mine { id: self.next, path, name });
        Drag::Mine(self.next)
    }

    pub fn get(&self, id: u64) -> Option<&Mine> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn name(&self, d: Drag) -> String {
        match d {
            Drag::Mine(id) => self.get(id).map_or(d.label(), |m| m.name.clone()),
            _ => d.label(),
        }
    }
}

pub fn dir() -> PathBuf {
    data_dir().unwrap_or_else(std::env::temp_dir).join("sons")
}

/// Sons d'un dossier, sans ses sous-dossiers.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let list = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut v: Vec<PathBuf> = list.filter(|p| p.is_file() && is_sound(p)).collect();
    v.sort();
    v
}

/// Au-delà, on a sans doute lâché le mauvais dossier.
const MANY: usize = 300;

/// Tous les sons de ces fichiers et de ces dossiers, sous-dossiers compris. Une vidéo ne compte que choisie elle-même.
pub fn gather(from: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut left: Vec<(PathBuf, u8)> = from.iter().rev().map(|p| (p.clone(), 0)).collect();
    while let Some((p, deep)) = left.pop() {
        if out.len() >= MANY {
            break;
        }
        if p.is_dir() {
            out.extend(files(&p));
            if deep < 4 {
                let dirs = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path());
                left.extend(dirs.filter(|d| d.is_dir() && !d.is_symlink()).map(|d| (d, deep + 1)));
            }
        } else if is_sound(&p) || deep == 0 && is_video(&p) {
            out.push(p);
        }
    }
    out.truncate(MANY);
    out
}

/// Nom lisible d'un fichier : « boum_de_cinema.wav » devient « boum de cinema ».
fn pretty(p: &Path) -> String {
    let s = p.file_stem().unwrap_or_default().to_string_lossy().replace('_', " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { "Son".into() } else { s }
}

/// Lit un son. D'une vidéo, on ne prend que le son.
pub fn read(p: &Path) -> Result<Arc<Audio>, String> {
    let name = pretty(p);
    if is_video(p) {
        return Audio::of_film(p, &name).map(Arc::new);
    }
    let bytes = std::fs::read(p).map_err(|e| format!("Impossible de lire {} : {e}", p.display()))?;
    Audio::decode(&name, bytes).map(Arc::new)
}

/// Range une copie de `from` dans `dir`, après avoir vérifié qu'elle se lit. Le même fichier n'y va qu'une fois ;
/// un autre du même nom prend un numéro.
pub fn keep(dir: &Path, from: &Path) -> Result<(PathBuf, Shape), String> {
    let a = read(from)?;
    let bad = |e: std::io::Error| format!("Impossible de garder {} : {e}", a.name);
    std::fs::create_dir_all(dir).map_err(bad)?;
    let (stem, ext) = (from.file_stem().unwrap_or_default(), from.extension().unwrap_or_default());
    let (stem, mut ext) = (stem.to_string_lossy(), ext.to_string_lossy());
    if is_video(from) {
        ext = "aac".into();
    }
    for n in 1.. {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let to = dir.join(name);
        if !to.exists() {
            // D'abord à côté : une copie interrompue ne doit pas passer pour un son.
            let tmp = dir.join("copie.tmp");
            std::fs::write(&tmp, &a.bytes).and_then(|_| std::fs::rename(&tmp, &to)).map_err(bad)?;
            return Ok((to, Shape::of(&a)));
        }
        if std::fs::read(&to).is_ok_and(|b| b == a.bytes) {
            return Ok((to, Shape::of(&a)));
        }
    }
    unreachable!()
}

/// Sons du logiciel, dans l'ordre de l'onglet.
pub fn groups() -> impl Iterator<Item = (&'static str, Vec<Drag>)> {
    ["Passages", "Impacts", "Montées", "Petits sons"].into_iter().map(|g| {
        (g, Sfx::ALL.into_iter().filter(|s| s.group() == g).map(Drag::Sfx).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::audio::wav;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mes-sons-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("pack/graves")).unwrap();
        let tone = |v: i16| wav(&vec![[v; 2]; 4_800], 48_000);
        std::fs::write(d.join("pack/Boum.wav"), tone(900)).unwrap();
        std::fs::write(d.join("pack/graves/Boum.wav"), tone(500)).unwrap();
        std::fs::write(d.join("pack/graves/abîmé.mp3"), b"rien de sonore").unwrap();
        std::fs::write(d.join("pack/lisez-moi.txt"), b"licence").unwrap();
        d
    }

    #[test]
    fn a_whole_folder_is_kept_once_with_distinct_names() {
        let d = folder("copie");
        let found = gather(&[d.join("pack")]);
        assert_eq!(found.len(), 3, "{found:?}");
        let home = d.join("sons");
        let kept: Vec<_> = found.iter().map(|f| keep(&home, f)).collect();
        assert_eq!(kept.iter().filter(|k| k.is_ok()).count(), 2);
        assert_eq!(kept.iter().filter(|k| k.as_ref().is_err_and(|e| e.contains("abîmé"))).count(), 1);
        // Une seconde fois : rien de plus.
        found.iter().for_each(|f| _ = keep(&home, f));
        let names: Vec<_> = files(&home).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Boum (2).wav", "Boum.wav"]);
        // Les fichiers de la personne ne bougent pas.
        assert!(found.iter().all(|f| f.exists()));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_video_is_kept_as_a_sound() {
        let d = folder("film");
        let film = Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/iphone.mov");
        // Celles d'un dossier restent où elles sont ; celle qu'on choisit donne son son.
        assert_eq!(gather(&[film.parent().unwrap().into()]), Vec::<PathBuf>::new());
        assert_eq!(gather(&[film.clone()]), [film.clone()]);
        let (kept, shape) = keep(&d.join("sons"), &film).unwrap();
        assert_eq!(kept.file_name().unwrap(), "iphone.aac");
        assert!((read(&kept).unwrap().duration() - shape.secs).abs() < 1e-6);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn my_sounds_are_listed_in_alphabetical_order_without_doubles() {
        let mut s = State::default();
        let b = s.insert("sons/boum__sec.wav".into());
        let a = s.insert("sons/Aïe.mp3".into());
        assert_eq!(s.insert("sons/boum__sec.wav".into()), b);
        assert_eq!(s.list.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Aïe", "boum sec"]);
        assert_eq!((s.name(a), s.name(Drag::Sfx(Sfx::Pop))), ("Aïe".into(), "Pop".into()));
    }

    #[test]
    fn a_quiet_sound_is_drawn_as_tall_as_a_loud_one() {
        let shape = |v: i16| Shape::of(&Audio::decode("x", wav(&vec![[v; 2]; 9_600], 48_000)).unwrap());
        assert!((shape(4_000).bars[10] - 1.0).abs() < 0.01 && shape(0).bars.iter().all(|v| *v == 0.0));
        assert!((shape(4_000).secs - 0.2).abs() < 1e-6);
    }

    #[test]
    fn every_built_in_sound_is_in_the_tab() {
        assert_eq!(groups().map(|g| g.1.len()).sum::<usize>(), Sfx::ALL.len());
    }
}
