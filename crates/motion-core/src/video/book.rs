//! Ce qui se calcule image par image en tâche de fond : ce qu'on demande, ce qui est prêt, et le fichier
//! qui le garde d'une fois sur l'autre.

use super::index::Bytes;
use super::{guarded, lock};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard};

/// Qui demande : l'aperçu en permanence, un export le temps qu'il dure.
#[derive(Clone, Copy)]
pub enum For {
    Preview = 0,
    Export = 1,
}

pub struct Book {
    magic: &'static [u8; 8],
    /// Nombre d'images du fichier vidéo.
    total: usize,
    file: Option<PathBuf>,
    /// Résultats compressés, par rang d'image.
    done: RwLock<BTreeMap<u32, Arc<[u8]>>>,
    want: Mutex<[BTreeSet<u32>; 2]>,
    /// Image par laquelle commencer : celle qu'on regarde.
    start: AtomicU32,
    busy: AtomicBool,
    stop: AtomicBool,
    error: OnceLock<String>,
}

/// Un calcul tenu par un `Book`.
pub trait Task: Send + Sync + 'static {
    /// Début de la phrase qui annonce un échec.
    const FAULT: &str;

    fn book(&self) -> &Book;

    /// Calcule tout ce qui manque.
    fn pass(&self) -> Result<(), String>;
}

/// Tenue par la vidéo : quand elle disparaît, le calcul s'arrête.
pub struct Handle<T: Task>(pub Arc<T>);

impl<T: Task> std::ops::Deref for Handle<T> {
    type Target = Arc<T>;

    fn deref(&self) -> &Arc<T> {
        &self.0
    }
}

impl<T: Task> Drop for Handle<T> {
    fn drop(&mut self) {
        self.0.book().stop.store(true, Relaxed);
    }
}

/// Demande ces images, en commençant par `start`. Seules celles qui manquent sont calculées.
pub fn need<T: Task>(me: &Arc<T>, who: For, ranks: BTreeSet<u32>, start: Option<u32>) {
    let b = me.book();
    lock(&b.want)[who as usize] = ranks;
    if let Some(n) = start {
        b.first(n);
    }
    if b.more() && !b.busy.swap(true, Relaxed) {
        let me = me.clone();
        std::thread::spawn(move || work(&*me));
    }
}

fn work(t: &impl Task) {
    let b = t.book();
    loop {
        if let Err(e) = guarded(|| t.pass())
            && !b.stopped()
        {
            b.fail(e, t);
        }
        b.busy.store(false, Relaxed);
        // Une demande a pu arriver pendant la fin du calcul.
        if !b.more() || b.busy.swap(true, Relaxed) {
            return;
        }
    }
}

impl Book {
    pub fn new(magic: &'static [u8; 8], total: usize, file: Option<PathBuf>) -> Book {
        let done = file.as_deref().and_then(|f| resume(f, magic, total)).unwrap_or_default();
        Book {
            magic,
            total,
            file,
            done: RwLock::new(done),
            want: Mutex::default(),
            start: AtomicU32::new(0),
            busy: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: OnceLock::new(),
        }
    }

    fn fail<T: Task>(&self, e: String, _: &T) {
        _ = self.error.set(format!("{} : {e}", T::FAULT));
    }

    pub fn known(&self) -> RwLockReadGuard<'_, BTreeMap<u32, Arc<[u8]>>> {
        self.done.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Vrai si quelqu'un attend cette image.
    pub fn wants(&self, n: u32) -> bool {
        lock(&self.want).iter().any(|w| w.contains(&n))
    }

    /// Image à faire en premier, même si le calcul est déjà lancé.
    pub fn first(&self, n: u32) {
        self.start.store(n, Relaxed);
    }

    pub fn start(&self) -> u32 {
        self.start.load(Relaxed)
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.get().map(String::as_str)
    }

    /// Part des images demandées qui est prête. Rien quand il n'y a plus rien à attendre.
    pub fn progress(&self, who: For) -> Option<f32> {
        let want = &lock(&self.want)[who as usize];
        let done = self.known();
        let n = want.iter().filter(|r| done.contains_key(r)).count();
        (n < want.len() && self.error().is_none()).then(|| n as f32 / want.len() as f32)
    }

    fn more(&self) -> bool {
        self.error().is_none() && !self.stopped() && self.missing(0, &HashSet::new()).is_some()
    }

    /// Première image demandée à partir de `from` qui n'est ni prête ni en route.
    pub fn missing(&self, from: u32, sent: &HashSet<u32>) -> Option<u32> {
        let done = self.known();
        let want = lock(&self.want);
        let first = |w: &BTreeSet<u32>| w.range(from..).copied().find(|n| !done.contains_key(n) && !sent.contains(n));
        want.iter().filter_map(first).min()
    }

    pub fn output(&self) -> Option<File> {
        let path = self.file.as_ref()?;
        fs::create_dir_all(path.parent()?).ok()?;
        // Le fichier est repris s'il est sain, refait sinon.
        if resume(path, self.magic, self.total).is_none() {
            let mut head = self.magic.to_vec();
            head.extend((self.total as u32).to_be_bytes());
            fs::write(path, head).ok()?;
        }
        File::options().append(true).open(path).ok()
    }

    pub fn store(&self, out: &mut Option<File>, n: u32, b: Vec<u8>) {
        // D'une seule écriture : un arrêt brutal n'abîme que la dernière.
        let mut rec = Vec::with_capacity(b.len() + 12);
        [n, b.len() as u32, check(&b)].iter().for_each(|v| rec.extend(v.to_be_bytes()));
        rec.extend(&b);
        if out.as_mut().is_some_and(|f| f.write_all(&rec).is_err()) {
            *out = None;
        }
        self.done.write().unwrap_or_else(|e| e.into_inner()).insert(n, b.into());
    }

    /// Les images illisibles prennent le résultat de leur voisine.
    pub fn fill(&self, skipped: Vec<u32>) -> Result<(), String> {
        let mut done = self.done.write().unwrap_or_else(|e| e.into_inner());
        for n in skipped {
            let near = done.range(..n).next_back().or_else(|| done.range(n..).next()).map(|d| d.1.clone());
            done.insert(n, near.ok_or("aucune image ne se laisse décoder")?);
        }
        Ok(())
    }
}

fn check(b: &[u8]) -> u32 {
    b.iter().fold(0x811c_9dc5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

/// Reprend les résultats d'une fois précédente. Une fin abîmée est ignorée, sauf si rien n'est lisible.
pub fn resume(path: &Path, magic: &[u8; 8], total: usize) -> Option<BTreeMap<u32, Arc<[u8]>>> {
    let b = fs::read(path).ok()?;
    let mut r = Bytes(&b);
    if r.take(8)? != magic || r.u32()? as usize != total {
        return None;
    }
    let mut out = BTreeMap::new();
    let mut good = 12;
    while let (Some(n), Some(len), Some(sum)) = (r.u32(), r.u32(), r.u32()) {
        let Some(d) = r.take(len as usize).filter(|d| check(d) == sum) else { break };
        out.insert(n, d.into());
        good += 12 + d.len() as u64;
    }
    if good < b.len() as u64 {
        // Ce qui suivrait une écriture coupée serait illisible.
        File::options().write(true).open(path).and_then(|f| f.set_len(good)).ok()?;
    }
    _ = File::options().append(true).open(path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(out)
}
