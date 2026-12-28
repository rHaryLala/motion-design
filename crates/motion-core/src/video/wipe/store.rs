//! Les morceaux déjà peints, gardés sur le disque : ceux d'un long passage ne tiendraient pas en mémoire. Un fichier
//! dont la fin manque n'est pas repris.

use super::super::index::Bytes;
use super::super::lock;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, RwLock};

const MAGIC: &[u8; 8] = b"MDWIPE02";
/// Ce que porte le premier morceau, et celui qui dit que tout y est.
const HEAD: u32 = u32::MAX;
const END: u32 = u32::MAX - 1;

enum Chunk {
    Ram(Arc<[u8]>),
    Disk { at: u64, len: u32, sum: u32 },
}

/// Un fichier ouvert, et où s'arrête ce qu'on y a écrit.
type Disk = Mutex<(File, u64)>;

pub struct Store {
    disk: Option<Disk>,
    all: RwLock<BTreeMap<u32, Chunk>>,
}

fn check(b: &[u8]) -> u32 {
    b.iter().fold(0x811c_9dc5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

fn record(n: u32, b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() + 12);
    [n, b.len() as u32, check(b)].iter().for_each(|v| out.extend(v.to_be_bytes()));
    out.extend(b);
    out
}

impl Store {
    /// Un nouveau fichier. Sans fichier, ou s'il ne s'écrit pas, tout reste en mémoire.
    pub fn new(path: Option<&Path>, head: &[u8]) -> Store {
        let disk = path.and_then(|p| {
            fs::create_dir_all(p.parent()?).ok()?;
            let mut f = File::options().read(true).write(true).create(true).truncate(true).open(p).ok()?;
            let mut b = MAGIC.to_vec();
            b.extend(record(HEAD, head));
            f.write_all(&b).ok()?;
            Some(Mutex::new((f, b.len() as u64)))
        });
        Store { disk, all: RwLock::default() }
    }

    /// Un fichier de passage dans ce dossier, qui s'efface tout seul dès qu'on ne s'en sert plus, même si le logiciel
    /// s'arrête d'un coup. Rien s'il ne se crée pas.
    pub fn aside(dir: &Path) -> Option<Store> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(dir).ok()?;
        let path = dir.join(format!("passage-{}-{}.part", std::process::id(), COUNT.fetch_add(1, Relaxed)));
        let mut how = File::options();
        how.read(true).write(true).create(true).truncate(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut how, 0x0400_0000); // FILE_FLAG_DELETE_ON_CLOSE
        let f = how.open(&path).ok()?;
        #[cfg(not(windows))]
        fs::remove_file(&path).ok()?;
        Some(Store { disk: Some(Mutex::new((f, 0))), all: RwLock::default() })
    }

    /// Reprend un fichier fini, avec ce que portait son premier morceau.
    pub fn open(path: &Path) -> Option<(Store, Vec<u8>)> {
        let mut f = File::options().read(true).append(true).open(path).ok()?;
        let total = f.metadata().ok()?.len();
        let mut magic = [0; 8];
        f.read_exact(&mut magic).ok()?;
        if &magic != MAGIC {
            return None;
        }
        let (mut at, mut head, mut all) = (8u64, None, BTreeMap::new());
        loop {
            let mut b = [0; 12];
            f.read_exact(&mut b).ok()?;
            let mut r = Bytes(&b);
            let (n, len, sum) = (r.u32()?, r.u32()?, r.u32()?);
            at += 12;
            match n {
                END => break,
                HEAD => {
                    let mut b = vec![0; usize::try_from(len).ok().filter(|l| *l as u64 <= total - at)?];
                    f.read_exact(&mut b).ok()?;
                    head = Some(b).filter(|b| check(b) == sum);
                }
                _ => {
                    all.insert(n, Chunk::Disk { at, len, sum });
                    f.seek(SeekFrom::Current(len as i64)).ok()?;
                }
            }
            at += len as u64;
        }
        // Il vient de servir : ce n'est pas lui qu'il faudra jeter en premier.
        _ = f.set_modified(std::time::SystemTime::now());
        Some((Store { disk: Some(Mutex::new((f, at))), all: RwLock::new(all) }, head?))
    }

    /// Faux si ce morceau n'a pas pu aller sur le disque : il reste en mémoire.
    pub fn put(&self, n: u32, b: Vec<u8>) -> bool {
        let sum = check(&b);
        let kept = self.write(n, &b).map(|at| Chunk::Disk { at, len: b.len() as u32, sum });
        let far = kept.is_some();
        self.all.write().unwrap_or_else(|e| e.into_inner()).insert(n, kept.unwrap_or_else(|| Chunk::Ram(b.into())));
        far
    }

    /// Place prise en mémoire, en octets.
    pub fn weight(&self) -> usize {
        let all = self.all.read().unwrap_or_else(|e| e.into_inner());
        all.values().map(|c| if let Chunk::Ram(b) = c { b.len() } else { 0 }).sum()
    }

    /// Tout y est : le fichier pourra resservir. Rien n'est promis s'il en manque une partie.
    pub fn finish(&self) {
        let whole = self.all.read().unwrap_or_else(|e| e.into_inner()).values().all(|c| matches!(c, Chunk::Disk { .. }));
        if whole {
            self.write(END, &[]);
        }
    }

    fn write(&self, n: u32, b: &[u8]) -> Option<u64> {
        let mut d = lock(self.disk.as_ref()?);
        let at = d.1;
        d.0.seek(SeekFrom::Start(at)).ok()?;
        d.0.write_all(&record(n, b)).ok()?;
        d.1 = at + 12 + b.len() as u64;
        Some(at + 12)
    }

    pub fn has(&self, n: u32) -> bool {
        self.all.read().unwrap_or_else(|e| e.into_inner()).contains_key(&n)
    }

    pub fn get(&self, n: u32) -> Option<Arc<[u8]>> {
        let all = self.all.read().unwrap_or_else(|e| e.into_inner());
        match all.get(&n)? {
            Chunk::Ram(b) => Some(b.clone()),
            Chunk::Disk { at, len, sum } => {
                let mut b = vec![0; *len as usize];
                let mut d = lock(self.disk.as_ref()?);
                d.0.seek(SeekFrom::Start(*at)).ok()?;
                d.0.read_exact(&mut b).ok()?;
                (check(&b) == *sum).then(|| b.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passing_file_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("motion-passage-{}", std::process::id()));
        let (s, t) = (Store::aside(&dir).unwrap(), Store::aside(&dir).unwrap());
        assert!(s.put(3, vec![7; 900]) && t.put(3, vec![8; 20]) && s.put(1, vec![9; 5]));
        assert_eq!((s.get(3).unwrap().as_ref(), t.get(3).unwrap().as_ref(), s.get(1).unwrap().as_ref()), (&[7; 900][..], &[8; 20][..], &[9; 5][..]));
        assert_eq!((s.weight(), Store::new(None, b"").put(1, vec![1]), s.has(2)), (0, false, false));
        drop((s, t));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pieces_come_back_and_a_cut_file_does_not() {
        let dir = std::env::temp_dir().join(format!("motion-efface-{}", std::process::id()));
        let path = dir.join("a.efface");
        let s = Store::new(Some(&path), b"entete");
        (0..50u32).for_each(|n| assert!(s.put(n, vec![n as u8; 100 + n as usize])));
        assert_eq!(s.get(7).unwrap().as_ref(), &[7; 107]);
        assert!(s.get(50).is_none() && !s.has(50));
        // Arrêté en route : on refera tout.
        assert!(Store::open(&path).is_none());
        s.finish();
        let (t, head) = Store::open(&path).unwrap();
        assert_eq!(head, b"entete");
        assert_eq!(t.get(49).unwrap().as_ref(), &[49; 149]);
        // Un morceau abîmé n'est pas montré.
        let mut b = fs::read(&path).unwrap();
        b[8 + 12 + 6 + 12 + 3] ^= 1;
        fs::write(&path, &b).unwrap();
        let (t, _) = Store::open(&path).unwrap();
        assert!(t.get(0).is_none() && t.get(1).is_some());
        fs::write(&path, &b[..b.len() - 30]).unwrap();
        assert!(Store::open(&path).is_none());
        // Sans fichier, tout reste en mémoire.
        let s = Store::new(None, b"");
        s.put(3, vec![1, 2]);
        assert_eq!(s.get(3).unwrap().as_ref(), &[1, 2]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
