//! Le journal des erreurs : quand quelque chose casse, l'endroit exact est noté, sur cet ordinateur seulement.

use crate::app::data_dir;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Un journal plus long repart de zéro.
const MOST: u64 = 200 << 10;

pub fn file() -> Option<PathBuf> {
    Some(data_dir()?.join("journal.txt"))
}

/// Note toutes les erreurs du logiciel, y compris celles qu'il évite.
pub fn listen() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |e| {
        usual(e);
        let name = std::thread::current().name().unwrap_or("fond").to_string();
        if let Some(f) = file() {
            note(&f, &format!("[{name}] {e}"));
        }
    }));
}

fn note(f: &Path, text: &str) {
    let long = f.metadata().map_or(0, |m| m.len()) > MOST;
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let open = std::fs::OpenOptions::new().create(true).write(true).append(!long).truncate(long).open(f);
    if let Ok(mut f) = open {
        _ = writeln!(f, "{when} · Hetsika {} · {} · {text}", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_add_up_and_a_long_log_starts_again() {
        let f = std::env::temp_dir().join(format!("journal-{}.txt", std::process::id()));
        note(&f, "un");
        note(&f, "deux");
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(s.lines().count() == 2 && s.contains("un") && s.contains("deux"));
        std::fs::write(&f, vec![b'x'; MOST as usize + 1]).unwrap();
        note(&f, "trois");
        assert_eq!(std::fs::read_to_string(&f).unwrap().lines().count(), 1);
        _ = std::fs::remove_file(f);
    }
}
