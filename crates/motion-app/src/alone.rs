//! Un seul Hetsika à la fois : l'ouvrir de nouveau, ou ouvrir un projet, ramène devant la fenêtre qui est déjà là.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Au-delà, la fenêtre d'avant ne répond plus : mieux vaut en ouvrir une autre que rien.
const PATIENCE: Duration = Duration::from_secs(3);

/// Tenue tant que ce logiciel est ouvert.
pub struct Place {
    dir: PathBuf,
    _lock: File,
}

pub enum Door {
    /// Personne d'autre.
    Free(Place),
    /// La fenêtre déjà ouverte a pris le relais.
    Told,
    /// On ne sait pas, ou elle ne répond pas : on ouvre comme si de rien n'était.
    Unknown,
}

fn call(dir: &Path) -> PathBuf {
    dir.join("appel")
}

/// Prend la place, ou prévient celui qui l'a. `file` : le projet à ouvrir.
pub fn knock(dir: &Path, file: Option<&Path>) -> Door {
    knock_for(dir, file, PATIENCE)
}

fn knock_for(dir: &Path, file: Option<&Path>, patience: Duration) -> Door {
    let open = || {
        fs::create_dir_all(dir)?;
        File::options().write(true).create(true).truncate(false).open(dir.join("ouvert"))
    };
    let Ok(lock) = open() else { return Door::Unknown };
    let since = Instant::now();
    let note = call(dir);
    let mut told = false;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                // Un appel resté sans réponse ne doit pas se rejouer.
                _ = fs::remove_file(&note);
                return Door::Free(Place { dir: dir.into(), _lock: lock });
            }
            Err(TryLockError::Error(_)) => return Door::Unknown,
            Err(TryLockError::WouldBlock) => {}
        }
        if told && !note.exists() {
            return Door::Told;
        }
        if !told {
            let path = file.map(|f| std::path::absolute(f).unwrap_or(f.into()));
            let draft = dir.join(format!("appel-{}", std::process::id()));
            let text = serde_json::to_vec(&path).unwrap_or_default();
            allow_front();
            if fs::write(&draft, text).and_then(|_| fs::rename(&draft, &note)).is_err() {
                _ = fs::remove_file(&draft);
                return Door::Unknown;
            }
            told = true;
        }
        if since.elapsed() > patience {
            _ = fs::remove_file(&note);
            return Door::Unknown;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

impl Place {
    /// Les appels des autres lancements, avec le projet demandé. `wake` réveille l'interface.
    pub fn calls(&self, wake: impl Fn() + Send + 'static) -> Receiver<Option<PathBuf>> {
        let (tx, rx) = channel();
        let note = call(&self.dir);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let Ok(text) = fs::read(&note) else { continue };
                // Effacé, il dit à l'autre qu'on a compris.
                if fs::remove_file(&note).is_err() {
                    continue;
                }
                if tx.send(serde_json::from_slice(&text).unwrap_or(None)).is_err() {
                    return;
                }
                wake();
            }
        });
        rx
    }
}

/// Laisse l'autre fenêtre venir devant : seul le programme qu'on vient de lancer peut le permettre.
#[cfg(windows)]
fn allow_front() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(id: u32) -> i32;
    }
    unsafe { AllowSetForegroundWindow(u32::MAX) };
}
#[cfg(not(windows))]
fn allow_front() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hetsika-seul-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_second_launch_calls_the_first() {
        let d = room("appel");
        let Door::Free(first) = knock(&d, None) else { panic!("la place est libre") };
        let calls = first.calls(|| {});
        assert!(matches!(knock(&d, None), Door::Told));
        assert_eq!(calls.recv_timeout(PATIENCE).unwrap(), None);
        let film = d.join("vœux.motion");
        assert!(matches!(knock(&d, Some(&film)), Door::Told));
        assert_eq!(calls.recv_timeout(PATIENCE).unwrap(), Some(film));
        // Fermée, elle rend sa place.
        drop(first);
        assert!(matches!(knock(&d, None), Door::Free(_)));
        _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_window_that_does_not_answer_blocks_nobody() {
        let d = room("muet");
        let Door::Free(_first) = knock(&d, None) else { panic!("la place est libre") };
        assert!(matches!(knock_for(&d, None, Duration::from_millis(200)), Door::Unknown));
        assert!(!call(&d).exists());
        _ = fs::remove_dir_all(d);
    }
}
