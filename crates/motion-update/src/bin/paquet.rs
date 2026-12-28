//! Prépare une mise à jour, voir `tools/mac.sh`, `tools/windows.sh` et `.github/workflows/publier.yml`.
//!
//! `paquet liste <dossiers…>` : la liste des grosses données, pour `tools/donnees.txt`
//! `paquet faire <version> <programme ou application> <fichier à lancer> <paquet>` : depuis la racine du projet
//! `paquet annonce <version> <nouveautés> <mac=paquet> <windows=paquet>` : le texte de l'annonce
//! `HETSIKA_INSTALLE=<programme installé> paquet chercher <version> <dossier>` : la mise à jour que recevrait cette version

use motion_update::net::{News, Pack};
use motion_update::{State, Updater, Version, pack};
use std::fs::File;
use std::path::{Path, PathBuf};

const LIST: &str = "tools/donnees.txt";

type Out = Result<(), Box<dyn std::error::Error>>;

fn main() -> Out {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(|s| &s[..]).collect();
    match args[..] {
        ["liste", ref dirs @ ..] => list(dirs),
        ["faire", v, source, program, to] => {
            let v = Version::read(v).ok_or("version ?")?;
            pack::make(Path::new(source), program, v, &known()?, Path::new(to))?;
            println!("{to} : {:.1} Mo", std::fs::metadata(to)?.len() as f64 / 1e6);
            Ok(())
        }
        ["annonce", v, notes, ref packs @ ..] => {
            let v = Version::read(v).ok_or("version ?")?;
            let one = |p: &&str| -> Result<_, Box<dyn std::error::Error>> {
                let (system, file) = p.split_once('=').ok_or("système=paquet")?;
                let name = Path::new(file).file_name().ok_or("paquet ?")?.to_string_lossy().into_owned();
                Ok((system.to_string(), Pack { name, size: std::fs::metadata(file)?.len(), sha256: pack::digest(File::open(file)?)? }))
            };
            let packs = packs.iter().map(one).collect::<Result<_, _>>()?;
            let news = News { version: v.to_string(), notes: std::fs::read_to_string(notes)?.trim().into(), packs };
            println!("{}", serde_json::to_string_pretty(&news)?);
            Ok(())
        }
        ["chercher", v, dir] => seek(Version::read(v).ok_or("version ?")?, dir),
        _ => Err("voir le début de paquet.rs".into()),
    }
}

/// Cherche, télécharge et prépare la mise à jour, avec les mêmes moyens que le logiciel. Échoue s'il n'y en a pas.
fn seek(v: Version, dir: &str) -> Out {
    let u = Updater::new(dir.into(), || {}).at(v);
    u.look();
    loop {
        match u.state() {
            State::Quiet | State::Looking | State::Coming(..) => std::thread::sleep(std::time::Duration::from_millis(100)),
            State::Ready(new, notes) => {
                println!("depuis {v} : la version {new} est prête. {notes}");
                return Ok(());
            }
            s => return Err(format!("depuis {v} : {s:?}").into()),
        }
    }
}

/// Une ligne par fichier d'au moins 32 Ko : son empreinte, puis son nom.
fn list(dirs: &[&str]) -> Out {
    println!("# Données que tout programme installé contient déjà : une mise à jour ne les transporte pas. N'y ajoute rien :");
    println!("# un ancien programme n'aurait pas la nouvelle donnée. Fait une fois, à la version 1.0.0, par `paquet liste`.");
    for d in dirs {
        let mut all: Vec<PathBuf> = std::fs::read_dir(d)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>()?;
        all.sort();
        for f in all.iter().filter(|f| f.is_file()) {
            if std::fs::metadata(f)?.len() >= 32 * 1024 {
                println!("{} {}", pack::digest(File::open(f)?)?, f.display());
            }
        }
    }
    Ok(())
}

/// Les fichiers de la liste qui n'ont pas changé depuis.
fn known() -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let mut all = Vec::new();
    for l in std::fs::read_to_string(LIST)?.lines().filter(|l| !l.starts_with('#')) {
        let (sum, f) = l.split_once(' ').ok_or("liste illisible")?;
        if File::open(f).and_then(pack::digest).is_ok_and(|s| s == sum) {
            all.push(f.into());
        } else {
            eprintln!("{f} a changé : la mise à jour le transportera");
        }
    }
    Ok(all)
}
