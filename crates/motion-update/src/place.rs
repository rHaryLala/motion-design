//! Les versions rangées à part du programme installé, chacune avec sa fiche. Une version n'a de fiche qu'une fois
//! complète, et n'est plus lancée si elle n'a pas su s'ouvrir deux fois de suite.

use crate::{Version, pack::inside};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const TRIES: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Card {
    /// Fichier à lancer, dans le dossier de la version.
    pub program: String,
    pub notes: String,
    /// Lancements dont on n'a pas su s'ils avaient abouti.
    pub tries: u32,
    pub works: bool,
}

#[derive(Clone)]
pub struct Shelf(pub PathBuf);

impl Shelf {
    pub fn dir(&self, v: Version) -> PathBuf {
        self.0.join(v.to_string())
    }

    fn file(&self, v: Version) -> PathBuf {
        self.0.join(format!("{v}.json"))
    }

    pub fn card(&self, v: Version) -> Option<Card> {
        serde_json::from_slice(&std::fs::read(self.file(v)).ok()?).ok()
    }

    /// Écrit la fiche d'un coup : une coupure ne la laisse jamais à moitié.
    pub fn write(&self, v: Version, c: &Card) -> std::io::Result<()> {
        let draft = self.0.join(format!("{v}.fiche"));
        std::fs::write(&draft, serde_json::to_vec(c)?)?;
        std::fs::File::options().write(true).open(&draft)?.sync_all()?;
        std::fs::rename(draft, self.file(v))
    }

    fn all(&self) -> Vec<Version> {
        let names = std::fs::read_dir(&self.0).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        let mut all: Vec<Version> = names.filter_map(|n| Version::read(n.strip_suffix(".json")?)).collect();
        all.sort();
        all
    }

    /// Le programme de cette version, s'il est là et qu'il sait s'ouvrir.
    pub fn program(&self, v: Version) -> Option<PathBuf> {
        let c = self.card(v)?;
        let p = self.dir(v).join(&c.program);
        ((c.works || c.tries < TRIES) && inside(&c.program) && p.is_file()).then_some(p)
    }

    /// Cette version ne s'est pas ouverte : inutile de la proposer encore.
    pub fn failed(&self, v: Version) -> bool {
        self.card(v).is_some_and(|c| !c.works && c.tries >= TRIES)
    }

    /// La plus récente à lancer à la place de celle-ci.
    pub fn best(&self, now: Version) -> Option<(Version, PathBuf)> {
        self.all().into_iter().rev().take_while(|v| *v > now).find_map(|v| Some((v, self.program(v)?)))
    }

    /// On va lancer cette version. Faux si on ne peut pas le noter : mieux vaut alors ne pas s'y risquer.
    pub fn begin(&self, v: Version) -> bool {
        self.card(v).is_some_and(|c| c.works || self.write(v, &Card { tries: c.tries + 1, ..c }).is_ok())
    }

    /// La version `now` marche : on le note et on efface les plus anciennes, et sa propre copie quand c'est le programme
    /// installé qui est en marche. Vrai la première fois.
    pub fn settle(&self, now: Version, installed: bool) -> bool {
        let first = self.card(now).filter(|c| !c.works);
        if let Some(c) = &first {
            _ = self.write(now, &Card { works: true, tries: 0, ..c.clone() });
        }
        for e in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let (name, path) = (e.file_name().to_string_lossy().into_owned(), e.path());
            let v = [".json", ".fiche", ".part", ".pose"].iter().find_map(|s| name.strip_suffix(s)).or(Some(&name)).and_then(Version::read);
            let useless = v.is_some_and(|v| v < now || (installed && v == now) || (self.failed(v) && path.is_dir()));
            if useless {
                erase(&path);
            }
        }
        first.is_some()
    }
}

/// Efface un fichier ou un dossier, s'il est là.
pub fn erase(p: &Path) {
    _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::room;

    fn put(s: &Shelf, v: Version) -> PathBuf {
        std::fs::create_dir_all(s.dir(v)).unwrap();
        std::fs::write(s.dir(v).join("P"), b"x").unwrap();
        s.write(v, &Card { program: "P".into(), notes: String::new(), tries: 0, works: false }).unwrap();
        s.dir(v).join("P")
    }

    #[test]
    fn the_newest_version_takes_over() {
        let s = Shelf(room("rayon"));
        let (a, b) = (Version(1, 2, 0), Version(1, 10, 0));
        assert!(s.best(Version(1, 0, 0)).is_none());
        put(&s, a);
        let p = put(&s, b);
        assert_eq!(s.best(Version(1, 0, 0)), Some((b, p)));
        // Un programme installé plus récent garde la main.
        assert!(s.best(b).is_none() && s.best(Version(2, 0, 0)).is_none());
        // Sans fiche, ou sans programme, elle ne compte pas.
        std::fs::remove_file(s.dir(b).join("P")).unwrap();
        assert_eq!(s.best(Version(1, 0, 0)).unwrap().0, a);
        std::fs::remove_file(s.0.join("1.2.0.json")).unwrap();
        assert!(s.best(Version(1, 0, 0)).is_none());
    }

    #[test]
    fn a_version_that_never_opens_is_left_aside() {
        let s = Shelf(room("rayon-panne"));
        let (now, v) = (Version(1, 0, 0), Version(1, 1, 0));
        put(&s, v);
        for _ in 0..2 {
            assert_eq!(s.best(now).unwrap().0, v);
            assert!(s.begin(v));
        }
        assert!(s.best(now).is_none() && s.failed(v));
        // Sa place est rendue, mais on se souvient d'elle.
        s.settle(now, true);
        assert!(!s.dir(v).exists() && s.failed(v));
    }

    #[test]
    fn a_version_that_opens_stays_and_older_ones_go() {
        let s = Shelf(room("rayon-marche"));
        let (old, v) = (Version(1, 1, 0), Version(1, 2, 0));
        put(&s, old);
        put(&s, v);
        std::fs::write(s.0.join("1.1.0.part"), b"x").unwrap();
        std::fs::write(s.0.join("1.3.0.part"), b"x").unwrap();
        std::fs::write(s.0.join("note.txt"), b"x").unwrap();
        s.begin(v);
        assert!(s.settle(v, false), "la première fois");
        assert!(!s.settle(v, false));
        for _ in 0..5 {
            assert!(s.begin(v));
        }
        assert_eq!(s.best(Version(1, 0, 0)).unwrap().0, v);
        assert!(!s.dir(old).exists() && s.card(old).is_none() && !s.0.join("1.1.0.part").exists());
        assert!(s.0.join("1.3.0.part").exists() && s.0.join("note.txt").exists());
        // Installée à son tour, sa copie ne sert plus.
        assert!(!s.settle(v, true) && !s.dir(v).exists() && s.card(v).is_none());
    }
}
