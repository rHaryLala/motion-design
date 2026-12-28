//! De quoi essayer : des fichiers sans motif, un dossier vide, un petit serveur.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};

pub fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 32) as u8 }).collect()
}

pub fn room(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("motion-maj-{}-{name}", std::process::id()));
    _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub struct Served {
    pub base: String,
    sent: Arc<AtomicU64>,
}

impl Served {
    /// `cuts` : réponses qui s'arrêtent au milieu, par rang. `ranges` : sait donner un morceau.
    pub fn new(files: Vec<(String, Vec<u8>)>, cuts: &[usize], ranges: bool) -> Served {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", door.local_addr().unwrap());
        let sent = Arc::new(AtomicU64::new(0));
        let (total, cuts, rank, files) = (sent.clone(), cuts.to_vec(), Arc::new(AtomicUsize::new(0)), Arc::new(files));
        std::thread::spawn(move || {
            for c in door.incoming().flatten() {
                let (total, cuts, rank, files) = (total.clone(), cuts.clone(), rank.clone(), files.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let mut c = c;
                    loop {
                        let mut head = Vec::new();
                        loop {
                            let mut l = String::new();
                            if r.read_line(&mut l).unwrap_or(0) == 0 {
                                return;
                            }
                            if l.trim().is_empty() {
                                break;
                            }
                            head.push(l.trim().to_string());
                        }
                        let path = head[0].split(' ').nth(1).unwrap();
                        let Some((_, b)) = files.iter().find(|f| f.0 == path) else {
                            _ = c.write_all(b"HTTP/1.1 404 Rien\r\nContent-Length: 0\r\n\r\n");
                            continue;
                        };
                        let range = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(String::from)).filter(|_| ranges);
                        let (code, part) = match range.as_deref().and_then(|r| r.split_once('-')) {
                            Some((a, z)) => (206, &b[a.parse().unwrap()..=z.parse().unwrap()]),
                            None => (200, &b[..]),
                        };
                        _ = write!(c, "HTTP/1.1 {code} Ok\r\nContent-Length: {}\r\n\r\n", part.len());
                        let cut = cuts.contains(&rank.fetch_add(1, SeqCst));
                        let part = if cut { &part[..part.len() / 2] } else { part };
                        total.fetch_add(part.len() as u64, SeqCst);
                        _ = c.write_all(part);
                        if cut {
                            return;
                        }
                    }
                });
            }
        });
        Served { base, sent }
    }

    pub fn sent(&self) -> u64 {
        self.sent.load(SeqCst)
    }
}
