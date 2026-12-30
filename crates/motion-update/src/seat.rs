//! Prendre la place du programme installé avant d'ouvrir la moindre fenêtre. Windows reconnaît un logiciel à
//! l'emplacement de son programme : ouvert depuis le dossier des versions, il aurait une deuxième icône dans la barre des
//! tâches, à côté de celle qu'on a épinglée. L'ancien programme reste à portée tant que le nouveau n'a pas montré qu'il
//! s'ouvre.

use crate::place::{Shelf, erase};
use crate::{HOME, Version, front, slide};
use std::ffi::{OsStr, OsString};
use std::io::Result;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(end);
    PathBuf::from(name)
}

/// L'ancien programme, gardé le temps d'être sûr du nouveau.
pub fn former(exe: &Path) -> PathBuf {
    beside(exe, ".ancien")
}

/// Met `me` à la place de `exe`, même si celui-ci finit à peine de se fermer.
fn sit(me: &Path, exe: &Path) -> Result<()> {
    let (draft, kept) = (beside(exe, ".neuf"), former(exe));
    let ready = std::fs::copy(me, &draft).and_then(|_| std::fs::File::options().write(true).open(&draft)?.sync_all());
    let done = ready.and_then(|_| slide(exe, &kept)).and_then(|_| slide(&draft, exe).inspect_err(|_| _ = slide(&kept, exe)));
    if done.is_err() {
        erase(&draft);
    }
    done
}

fn start(exe: &Path, args: &[OsString]) -> Result<Child> {
    let child = Command::new(exe).args(args).env_remove(HOME).spawn()?;
    front(child.id());
    Ok(child)
}

/// Installe `me`, la version `v`, à la place de `exe`, et l'ouvre de là. Rend la main une fois qu'elle marche, ou qu'elle
/// est fermée. Une erreur : rien n'a changé, et rien n'est ouvert.
pub fn take(shelf: &Shelf, v: Version, me: &Path, exe: &Path, args: &[OsString]) -> Result<()> {
    sit(me, exe)?;
    let back = || slide(&former(exe), exe);
    let mut child = start(exe, args).inspect_err(|_| _ = back())?;
    let works = || shelf.card(v).is_none_or(|c| c.works);
    let end = loop {
        if works() {
            erase(&former(exe));
            return Ok(());
        }
        if let Some(end) = child.try_wait()? {
            break end;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // Fermée juste après avoir marché.
    if works() {
        erase(&former(exe));
        return Ok(());
    }
    if back().is_ok() && !end.success() {
        _ = start(exe, args);
    }
    Ok(())
}

/// Où est vraiment installé le logiciel, quand `exe` n'est qu'une version rangée à part : épinglée de là, par exemple.
pub fn home(shelf: &Shelf, exe: PathBuf, listed: impl FnOnce(&OsStr) -> Option<PathBuf>) -> PathBuf {
    if !exe.starts_with(&shelf.0) {
        return exe;
    }
    exe.file_name().and_then(listed).filter(|p| p.is_file() && !p.starts_with(&shelf.0)).unwrap_or(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Card;
    use crate::testing::room;
    use std::time::Instant;

    const V: Version = Version(9, 9, 9);
    const NAME: &str = if cfg!(windows) { "P.exe" } else { "P" };

    /// Ce programme d'essai, lancé par les essais ci-dessous comme le serait le logiciel. Note d'où il est ouvert.
    #[test]
    fn acts() {
        let Some(d) = std::env::var_os("SIEGE").map(PathBuf::from) else { return };
        let me = std::env::current_exe().unwrap();
        let old = std::fs::read(&me).unwrap().ends_with(b"ancien");
        let shelf = Shelf(d.join("versions"));
        let place = if me.starts_with(&shelf.0) { "versions" } else { "installe" };
        let line = format!("{place} {}\n", if old { "ancien" } else { "neuf" });
        use std::io::Write;
        std::fs::File::options().append(true).create(true).open(d.join("journal")).unwrap().write_all(line.as_bytes()).unwrap();
        if place == "versions" {
            take(&shelf, V, &me, &d.join("installe").join(NAME), &std::env::args_os().skip(1).collect::<Vec<_>>()).unwrap();
        } else if !old {
            if d.join("panne").exists() {
                std::process::exit(3);
            }
            shelf.settle(V, true);
        }
        std::process::exit(0);
    }

    /// Une version neuve prête, lancée de son dossier comme le fait l'ancien programme.
    fn play(name: &str, broken: bool) -> (PathBuf, Vec<String>) {
        let d = room(name);
        let me = std::env::current_exe().unwrap();
        let shelf = Shelf(d.join("versions"));
        std::fs::create_dir_all(shelf.dir(V)).unwrap();
        std::fs::create_dir(d.join("installe")).unwrap();
        let (new, exe) = (shelf.dir(V).join(NAME), d.join("installe").join(NAME));
        std::fs::copy(&me, &new).unwrap();
        std::fs::copy(&me, &exe).unwrap();
        std::io::Write::write_all(&mut std::fs::File::options().append(true).open(&exe).unwrap(), b"ancien").unwrap();
        shelf.write(V, &Card { program: NAME.into(), notes: String::new(), tries: 1, works: false }).unwrap();
        if broken {
            std::fs::write(d.join("panne"), b"").unwrap();
        }
        let end = Command::new(new).args(["seat::tests::acts", "--exact"]).env("SIEGE", &d).env(HOME, &exe).status().unwrap();
        assert!(end.success());
        // Le programme remis en place s'ouvre de son côté.
        let since = Instant::now();
        let read = || std::fs::read_to_string(d.join("journal")).unwrap_or_default().lines().map(String::from).collect::<Vec<_>>();
        while broken && read().len() < 3 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let lines = read();
        (d, lines)
    }

    #[test]
    fn a_new_version_opens_from_the_installed_place() {
        let (d, lines) = play("siege", false);
        assert_eq!(lines, ["versions neuf", "installe neuf"]);
        let exe = d.join("installe").join(NAME);
        assert!(!std::fs::read(&exe).unwrap().ends_with(b"ancien"));
        assert_eq!(std::fs::read_dir(d.join("installe")).unwrap().count(), 1);
    }

    #[test]
    fn a_version_that_does_not_open_gives_the_place_back() {
        let (d, lines) = play("siege-panne", true);
        assert_eq!(lines, ["versions neuf", "installe neuf", "installe ancien"]);
        assert!(std::fs::read(d.join("installe").join(NAME)).unwrap().ends_with(b"ancien"));
        assert_eq!(std::fs::read_dir(d.join("installe")).unwrap().count(), 1);
    }

    #[test]
    fn a_place_that_cannot_be_taken_changes_nothing() {
        let d = room("siege-refus");
        let exe = d.join(NAME);
        std::fs::write(&exe, b"ancien").unwrap();
        assert!(take(&Shelf(d.join("versions")), V, &d.join("absent"), &exe, &[]).is_err());
        assert!(std::fs::read(&exe).unwrap() == b"ancien" && std::fs::read_dir(&d).unwrap().count() == 1);
    }

    #[test]
    fn a_version_pinned_from_its_folder_finds_the_real_place() {
        let d = room("siege-epingle");
        let (shelf, real) = (Shelf(d.join("versions")), d.join(NAME));
        let aside = shelf.dir(V).join(NAME);
        std::fs::write(&real, b"x").unwrap();
        assert_eq!(home(&shelf, aside.clone(), |n| Some(d.join(n))), real);
        assert_eq!(home(&shelf, aside.clone(), |_| None), aside);
        assert_eq!(home(&shelf, real.clone(), |_| panic!("déjà la bonne")), real);
    }
}
