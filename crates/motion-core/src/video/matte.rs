//! Personnes détourées dans une vidéo : un masque par image montrée, calculé en tâche de fond.
//! Les masques servent dès qu'ils arrivent, et un fichier les garde d'une fois sur l'autre.

use super::color;
use super::decode::{Planes, Reader};
use super::index::{Bytes, Index, Tint};
use super::light::key;
use super::{SLACK, guarded, lock, threads};
use crate::cut::{Brain, Mask, Net};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use rten::ThreadPool;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
#[cfg(test)]
use tiny_skia::Pixmap;

const MAGIC: &[u8; 8] = b"MDCOUPE1";
/// Écart de temps en dessous duquel deux images se ressemblent assez pour partager un masque.
const CLOSE: f64 = 0.12;
/// Masques dépliés gardés sous la main.
const RECENT: usize = 8;

/// Qui demande des masques : l'aperçu en permanence, un export le temps qu'il dure.
#[derive(Clone, Copy)]
pub enum For {
    Preview = 0,
    Export = 1,
}

/// Façon de reconnaître le sujet d'une image.
#[derive(Clone, Copy)]
pub enum Sight {
    Net,
    #[cfg(test)]
    Fake(fn(&Pixmap) -> Mask),
}

pub struct Matte {
    path: PathBuf,
    index: Arc<Index>,
    tint: Tint,
    sight: Sight,
    file: Option<PathBuf>,
    /// Masques compressés, par rang d'image.
    done: RwLock<BTreeMap<u32, Arc<[u8]>>>,
    want: Mutex<[BTreeSet<u32>; 2]>,
    /// Image par laquelle commencer : celle qu'on regarde.
    start: AtomicU32,
    busy: AtomicBool,
    stop: AtomicBool,
    error: OnceLock<String>,
    recent: Mutex<Vec<(u32, Arc<Mask>)>>,
}

/// Tenue par la vidéo : quand elle disparaît, le calcul s'arrête.
pub struct Handle(Arc<Matte>);

impl std::ops::Deref for Handle {
    type Target = Arc<Matte>;

    fn deref(&self) -> &Arc<Matte> {
        &self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

impl Matte {
    pub fn new(path: &Path, index: Arc<Index>, tint: Tint, sight: Sight, dir: Option<&Path>) -> Handle {
        let file = dir.map(|d| d.join(format!("{:016x}.decoupe", key(path))));
        let done = file.as_deref().and_then(|f| resume(f, index.len())).unwrap_or_default();
        Handle(Arc::new(Matte {
            path: path.into(),
            index,
            tint,
            sight,
            file,
            done: RwLock::new(done),
            want: Mutex::default(),
            start: AtomicU32::new(0),
            busy: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: OnceLock::new(),
            recent: Mutex::default(),
        }))
    }

    fn known(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<u32, Arc<[u8]>>> {
        self.done.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Demande ces images, en commençant par `start`. Seules celles qui manquent sont calculées.
    pub fn need(self: &Arc<Self>, who: For, ranks: BTreeSet<u32>, start: Option<u32>) {
        lock(&self.want)[who as usize] = ranks;
        if let Some(n) = start {
            self.start.store(n, Relaxed);
        }
        if self.error().is_none() && self.missing(0, &HashSet::new()).is_some() && !self.busy.swap(true, Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || me.work());
        }
    }

    /// Image à faire en premier, même si le calcul est déjà lancé.
    pub fn first(&self, n: u32) {
        self.start.store(n, Relaxed);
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

    /// Masque qui convient à l'image de rang `n` : le sien, ou celui d'une voisine s'il n'est pas prévu.
    fn near(&self, n: usize) -> Option<u32> {
        let (n, done) = (n as u32, self.known());
        if done.contains_key(&n) {
            return Some(n);
        }
        if lock(&self.want).iter().any(|w| w.contains(&n)) {
            return None;
        }
        let (a, b) = (done.range(..n).next_back().map(|d| *d.0), done.range(n..).next().map(|d| *d.0));
        let gap = |m: &u32| (self.index.pts(*m as usize) - self.index.pts(n as usize)).abs();
        [a, b].into_iter().flatten().filter(|m| gap(m) < CLOSE).min_by(|a, b| gap(a).total_cmp(&gap(b)))
    }

    /// Vrai si attendre n'apporterait rien de plus.
    pub fn settled(&self, n: usize) -> bool {
        self.near(n).is_some() || self.error().is_some()
    }

    pub fn mask(&self, n: usize) -> Option<Arc<Mask>> {
        let n = self.near(n)?;
        if let Some(m) = lock(&self.recent).iter().find(|m| m.0 == n) {
            return Some(m.1.clone());
        }
        let b = self.known().get(&n)?.clone();
        let m = Arc::new(unfold(&b)?);
        let mut recent = lock(&self.recent);
        recent.push((n, m.clone()));
        if recent.len() > RECENT {
            recent.remove(0);
        }
        Some(m)
    }

    /// Première image demandée à partir de `from` qui n'est ni prête ni en route.
    fn missing(&self, from: u32, sent: &HashSet<u32>) -> Option<u32> {
        let done = self.known();
        let want = lock(&self.want);
        let first = |w: &BTreeSet<u32>| w.range(from..).copied().find(|n| !done.contains_key(n) && !sent.contains(n));
        want.iter().filter_map(first).min()
    }

    fn work(&self) {
        loop {
            if let Err(e) = guarded(|| self.pass())
                && !self.stop.load(Relaxed)
            {
                _ = self.error.set(format!("Détourage impossible : {e}"));
            }
            self.busy.store(false, Relaxed);
            // Une demande a pu arriver pendant la fin du calcul.
            let more = self.error().is_none() && !self.stop.load(Relaxed) && self.missing(0, &HashSet::new()).is_some();
            if !more || self.busy.swap(true, Relaxed) {
                return;
            }
        }
    }

    fn pass(&self) -> Result<(), String> {
        let brain = match self.sight {
            Sight::Net => Some(Brain::load(Net::Person)?),
            #[cfg(test)]
            Sight::Fake(_) => None,
        };
        let mut reader = Reader::new(&self.path, self.index.clone(), threads())?;
        // Un cœur reste à l'interface. Chaque image en cours occupe près de 200 Mo.
        let lanes = threads().saturating_sub(1).clamp(1, 5);
        let mut skipped: Vec<u32> = Vec::new();
        std::thread::scope(|sc| {
            let (mut give, mut take) = (Vec::new(), Vec::new());
            for _ in 0..lanes {
                let (tx, jobs) = sync_channel::<(u32, Planes)>(1);
                let (done, rx) = sync_channel::<Result<(u32, Mask), String>>(1);
                give.push(tx);
                take.push(rx);
                let brain = brain.as_ref();
                sc.spawn(move || {
                    let pool = Arc::new(ThreadPool::with_num_threads(1));
                    for (n, p) in jobs {
                        let r = guarded(|| self.see(&p, brain, &pool)).map(|m| (n, m));
                        if done.send(r).is_err() {
                            return;
                        }
                    }
                });
            }
            let writer = sc.spawn(move || {
                let mut out = self.output();
                // L'image d'avant telle que vue, et la dernière, qui attend la suivante pour être lissée.
                let (mut old, mut last): (Option<(u32, Mask)>, Option<(u32, Mask)>) = (None, None);
                for lane in take.iter().cycle() {
                    let Ok(r) = lane.recv() else { break };
                    let new = r?;
                    if let Some(l) = last.take() {
                        self.store(&mut out, l.0, &self.steady(old.as_ref(), &l, Some(&new)));
                        old = Some(l);
                    }
                    last = Some(new);
                }
                if let Some(l) = last {
                    self.store(&mut out, l.0, &self.steady(old.as_ref(), &l, None));
                }
                Ok::<_, String>(())
            });
            let mut sent: HashSet<u32> = HashSet::new();
            let (mut from, mut lane) = (self.start.load(Relaxed), 0);
            let mut asked = from;
            'all: while !self.stop.load(Relaxed) {
                // On regarde ailleurs : la suite se fait là.
                let start = self.start.load(Relaxed);
                if start != asked {
                    (from, asked) = (start, start);
                }
                let Some(n) = self.missing(from, &sent) else {
                    if from == 0 {
                        break;
                    }
                    from = 0;
                    continue;
                };
                sent.insert(n);
                from = n + 1;
                reader.seek(n as usize, SLACK)?;
                loop {
                    let Some((m, p)) = reader.next()? else {
                        skipped.push(n);
                        break;
                    };
                    let m = m as u32;
                    if m < n {
                        continue;
                    }
                    if m > n {
                        // Image abîmée : elle prendra le masque d'une voisine.
                        skipped.push(n);
                        if !sent.insert(m) {
                            break;
                        }
                    }
                    from = m + 1;
                    if give[lane].send((m, p)).is_err() {
                        break 'all;
                    }
                    lane = (lane + 1) % lanes;
                    break;
                }
            }
            drop(give);
            writer.join().map_err(|_| "calcul interrompu")?
        })?;
        if self.stop.load(Relaxed) {
            return Err("abandon".into());
        }
        let mut done = self.done.write().unwrap_or_else(|e| e.into_inner());
        for n in skipped {
            let near = done.range(..n).next_back().or_else(|| done.range(n..).next()).map(|d| d.1.clone());
            done.insert(n, near.ok_or("aucune image ne se laisse décoder")?);
        }
        Ok(())
    }

    fn see(&self, p: &Planes, brain: Option<&Brain>, pool: &Arc<ThreadPool>) -> Result<Mask, String> {
        let shrink = (p.w.max(p.h) as f32 / 736.0).log2().floor().max(0.0) as u32;
        let img = color::to_rgba(p, self.tint, self.index.track.turn, shrink).ok_or("image vide")?;
        match (self.sight, brain) {
            (Sight::Net, Some(b)) => b.mask(&img, Some(pool)).map(|mut m| {
                drop_islands(&mut m);
                m
            }),
            #[cfg(test)]
            (Sight::Fake(f), _) => Ok(f(&img)),
            _ => Err("outil absent".into()),
        }
    }

    /// Retire les tremblements : un point qui change une seule image prend la valeur de ses voisines.
    fn steady(&self, old: Option<&(u32, Mask)>, l: &(u32, Mask), new: Option<&(u32, Mask)>) -> Mask {
        let near = |a: u32, b: u32| {
            let gap = self.index.pts(b as usize) - self.index.pts(a as usize);
            gap > 0.0 && gap < CLOSE
        };
        let mut out = l.1.clone();
        if let (Some(a), Some(b)) = (old, new)
            && near(a.0, l.0)
            && near(l.0, b.0)
            && a.1.data.len() == b.1.data.len()
            && a.1.data.len() == out.data.len()
        {
            for (c, (a, b)) in out.data.iter_mut().zip(a.1.data.iter().zip(&b.1.data)) {
                if a.abs_diff(*b) < 26 && c.abs_diff(*a) > 25 && c.abs_diff(*b) > 25 {
                    *c = ((*a as u16 + *b as u16) / 2) as u8;
                }
            }
        }
        // Un voile à peine visible sur le fond, ou un sujet à peine troué, n'apporte rien.
        for c in &mut out.data {
            *c = ((*c as i32 - 10) * 255 / 235).clamp(0, 255) as u8;
        }
        out
    }

    fn output(&self) -> Option<File> {
        let path = self.file.as_ref()?;
        fs::create_dir_all(path.parent()?).ok()?;
        // Le fichier est repris s'il est sain, refait sinon.
        if resume(path, self.index.len()).is_none() {
            let mut head = MAGIC.to_vec();
            head.extend((self.index.len() as u32).to_be_bytes());
            fs::write(path, head).ok()?;
        }
        File::options().append(true).open(path).ok()
    }

    fn store(&self, out: &mut Option<File>, n: u32, m: &Mask) {
        let b = fold(m);
        // D'une seule écriture : un arrêt brutal n'abîme que la dernière.
        let mut rec = Vec::with_capacity(b.len() + 12);
        [n, b.len() as u32, check(&b)].iter().for_each(|v| rec.extend(v.to_be_bytes()));
        rec.extend(&b);
        if out.as_mut().is_some_and(|f| f.write_all(&rec).is_err()) {
            *out = None;
        }
        self.done.write().unwrap_or_else(|e| e.into_inner()).insert(n, b.into());
    }
}

/// Retire ce qui n'est pas le sujet : un reflet, un objet pris pour quelqu'un, même relié par un filet.
fn drop_islands(m: &mut Mask) {
    const SEEN: u8 = 40;
    const SURE: u8 = 230;
    let (w, h) = (m.w, m.h);
    let around = |i: usize| {
        let x = i % w;
        [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (i >= w, i.wrapping_sub(w)), (i + w < w * h, i + w)]
            .into_iter()
            .filter_map(|(ok, j)| ok.then_some(j))
    };
    // Les parties franches, amincies : les filets cèdent, chaque morceau garde son cœur.
    let r = (w.min(h) / 170).max(1);
    let solid: Vec<bool> = m.data.iter().map(|v| *v >= 128).collect();
    let row: Vec<bool> = (0..w * h)
        .map(|i| solid[i - (i % w).min(r)..=i + (w - 1 - i % w).min(r)].iter().all(|s| *s))
        .collect();
    let core: Vec<bool> =
        (0..w * h).map(|i| ((i / w).saturating_sub(r)..=(i / w + r).min(h - 1)).all(|y| row[y * w + i % w])).collect();
    let mut group = vec![0u32; w * h];
    let mut count = 0;
    let mut todo = VecDeque::new();
    for i in 0..w * h {
        if !core[i] || group[i] != 0 {
            continue;
        }
        count += 1;
        group[i] = count;
        let mut near = vec![i];
        while let Some(i) = near.pop() {
            todo.push_back(i);
            for j in around(i).filter(|j| core[*j]) {
                if group[j] == 0 {
                    group[j] = count;
                    near.push(j);
                }
            }
        }
    }
    if count == 0 {
        return;
    }
    // Les bords, les cheveux et les filets vont au morceau le plus proche.
    while let Some(i) = todo.pop_front() {
        for j in around(i) {
            if m.data[j] > 0 && group[j] == 0 {
                group[j] = group[i];
                todo.push_back(j);
            }
        }
    }
    // Par morceau : sa surface, et la part dont le réseau est sûr.
    let mut spots = vec![(0usize, 0usize); count as usize + 1];
    for (v, g) in m.data.iter().zip(&group).filter(|(v, _)| **v >= SEEN) {
        spots[*g as usize].0 += 1;
        spots[*g as usize].1 += (*v > SURE) as usize;
    }
    // Une personne est sûre à plus de 85 %, même petite au loin ; un reflet, à 65 % au plus.
    let main = spots[1..].iter().map(|s| s.0).max().unwrap_or(0);
    let stays = |(size, sure): (usize, usize)| size * 3 > main || size * 60 > main && sure * 4 > size * 3;
    for (v, g) in m.data.iter_mut().zip(&group) {
        if *g == 0 || !stays(spots[*g as usize]) {
            *v = 0;
        }
    }
}

fn check(b: &[u8]) -> u32 {
    b.iter().fold(0x811c_9dc5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

fn fold(m: &Mask) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::fast());
    let head = [(m.w as u16).to_be_bytes(), (m.h as u16).to_be_bytes()].concat();
    // Écrire en mémoire ne peut pas échouer.
    _ = e.write_all(&head).and_then(|_| e.write_all(&m.data));
    e.finish().unwrap_or_default()
}

fn unfold(b: &[u8]) -> Option<Mask> {
    let mut v = Vec::new();
    ZlibDecoder::new(b).read_to_end(&mut v).ok()?;
    let mut r = Bytes(&v);
    let (w, h) = (r.u16()? as usize, r.u16()? as usize);
    let data = r.take(w * h).filter(|d| !d.is_empty())?.to_vec();
    Some(Mask { w, h, data })
}

/// Reprend les masques d'une fois précédente. Une fin abîmée est ignorée, sauf si rien n'est lisible.
fn resume(path: &Path, total: usize) -> Option<BTreeMap<u32, Arc<[u8]>>> {
    let b = fs::read(path).ok()?;
    let mut r = Bytes(&b);
    if r.take(8)? != MAGIC || r.u32()? as usize != total {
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

#[cfg(test)]
mod tests {
    use super::super::{Shot, Video};
    use super::*;
    use crate::cut::{Cut, CutMode};
    use crate::export::{self, Progress, Settings};
    use crate::model::*;
    use std::time::{Duration, Instant};

    /// Chaque image d'essai porte son numéro en bandes claires et sombres, dans sa moitié basse.
    fn number(p: &Pixmap) -> u32 {
        let bit = |i: u32| p.pixel((2 * i + 1) * p.width() / 16, p.height() * 3 / 4).unwrap().green() > 128;
        (0..8).fold(0, |n, i| n << 1 | bit(i) as u32)
    }

    /// Un masque uni dont l'opacité dit de quelle image il vient.
    fn signed(p: &Pixmap) -> Mask {
        let v = 60 + 3 * number(p) as u8;
        Mask { w: 40, h: 24, data: vec![v; 40 * 24] }
    }

    fn signature(m: &Mask) -> u32 {
        let v = m.data[0] as f32 * 235.0 / 255.0 + 10.0;
        ((v - 60.0) / 3.0).round() as u32
    }

    fn file(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos").join(name)
    }

    fn open(name: &str, look: fn(&Pixmap) -> Mask) -> Video {
        Video::open(&file(name)).unwrap().seen_by(look)
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("motion-decoupe-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&d);
        d
    }

    fn finish(v: &Video) {
        let since = Instant::now();
        while v.people_progress(For::Preview).is_some() {
            assert!(since.elapsed().as_secs() < 20, "{:?}", v.people_progress(For::Preview));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(v.people_error(), None);
    }

    fn matte(v: &Video) -> &Arc<Matte> {
        v.file.as_ref().unwrap().matte.get().unwrap()
    }

    #[test]
    fn every_picture_gets_its_own_mask() {
        let dir = folder("chacune");
        for name in ["images-b.mp4", "fragments.mp4", "ecran.mkv", "iphone.mov"] {
            let v = open(name, signed);
            v.find_people(For::Preview, (0..60).collect(), Some(25), Some(&dir));
            finish(&v);
            (0..60).for_each(|n| assert_eq!(signature(&matte(&v).mask(n).unwrap()), n as u32, "{name}"));
        }
        _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn only_missing_pictures_are_worked_out() {
        static SEEN: AtomicU32 = AtomicU32::new(0);
        fn look(p: &Pixmap) -> Mask {
            SEEN.fetch_add(1, Relaxed);
            signed(p)
        }
        let dir = folder("manquantes");
        let v = open("images-b.mp4", look);
        let go = |v: &Video, r: std::ops::Range<u32>| {
            v.find_people(For::Preview, r.collect(), None, Some(&dir));
            finish(v);
            SEEN.swap(0, Relaxed)
        };
        assert_eq!(go(&v, 0..20), 20);
        // Passage déplacé, puis une image sur deux, puis rien de neuf.
        assert_eq!(go(&v, 10..30), 10);
        assert_eq!(go(&v, 5..25), 0);
        // Rouverte plus tard : le dossier a tout gardé.
        let again = open("images-b.mp4", look);
        assert_eq!(go(&again, 0..30), 0);
        assert_eq!(signature(&matte(&again).mask(17).unwrap()), 17);

        // Une fin de fichier abîmée ne coûte que ce qu'elle a perdu.
        let f = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let b = fs::read(&f).unwrap();
        fs::write(&f, &b[..b.len() - 5]).unwrap();
        assert_eq!(go(&open("images-b.mp4", look), 0..30), 1);
        assert_eq!(go(&open("images-b.mp4", look), 0..30), 0);
        fs::write(&f, b"autre chose").unwrap();
        assert_eq!(go(&open("images-b.mp4", look), 0..30), 30);
        _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn small_islands_go_away_but_not_a_second_person() {
        let mut m = Mask { w: 100, h: 60, data: vec![0; 6000] };
        let mut block = |v: u8, x0: usize, y0: usize, w: usize, h: usize| {
            (0..w * h).for_each(|i| m.data[(y0 + i / w) * 100 + x0 + i % w] = v);
        };
        block(250, 10, 10, 40, 50);
        block(250, 70, 30, 10, 20);
        block(250, 60, 2, 4, 4);
        // Un reflet : assez grand, mais jamais sûr.
        block(180, 85, 5, 10, 20);
        // Un filet le relie au sujet, et un voile l'entoure.
        block(150, 50, 15, 35, 2);
        block(20, 95, 5, 3, 20);
        // Un cheveu relié au sujet reste.
        block(90, 50, 20, 6, 1);
        let before = m.data.clone();
        drop_islands(&mut m);
        let at = |x: usize, y: usize| m.data[y * 100 + x];
        assert_eq!((at(61, 3), at(90, 10), at(80, 15), at(96, 10)), (0, 0, 0, 0));
        assert_eq!((at(75, 40), at(55, 20), at(20, 20)), (250, 90, 250));
        let same = |x0: usize, y0: usize, w: usize, h: usize| (0..w * h).all(|i| {
            let i = (y0 + i / w) * 100 + x0 + i % w;
            before[i] == m.data[i]
        });
        assert!(same(10, 10, 40, 50) && same(70, 30, 10, 20) && same(50, 20, 6, 1));
        // Sans rien de franc, on ne touche à rien.
        let mut faint = Mask { w: 20, h: 20, data: vec![60; 400] };
        drop_islands(&mut faint);
        assert_eq!(faint.data, [60; 400]);
        let mut none = Mask { w: 4, h: 4, data: vec![0; 16] };
        drop_islands(&mut none);
        assert_eq!(none.data, [0; 16]);
    }

    #[test]
    fn a_flicker_of_one_picture_is_smoothed() {
        fn look(p: &Pixmap) -> Mask {
            let n = number(p);
            // Un trou d'une seule image, et un sujet qui sort pour de bon.
            let v = if n == 10 || n >= 20 { 0 } else { 255 };
            Mask { w: 8, h: 8, data: vec![v; 64] }
        }
        let v = open("images-b.mp4", look);
        v.find_people(For::Preview, (0..40).collect(), None, None);
        finish(&v);
        let at = |n: usize| matte(&v).mask(n).unwrap().data[0];
        assert_eq!([9, 10, 11, 19, 20, 21].map(at), [255, 255, 255, 255, 0, 0]);
    }

    /// Une scène verte où la vidéo, sans son fond, laisse tout voir sauf sa moitié basse.
    fn project(v: Video, end: f64) -> Project {
        let mut p = Project::empty("essai", 160, 96);
        let mut s = Scene::new(1, "scène", end, Fill::solid(Color::hex(0x00C800)));
        s.transition.kind = TransitionKind::Cut;
        let cut = Cut { mode: CutMode::Auto, ..Cut::default() };
        let size = vec2(160.0, 96.0).into();
        let look = PhotoLook::default();
        let kind = Kind::Image(ImageProps { asset: 50, size, radius: 0.0, look, video: Some(Take::default()), cut });
        let mut l = Layer::new(2, "vidéo", kind, 0.0, end);
        l.pos = vec2(80.0, 48.0).into();
        (l.enter, l.exit) = (None, None);
        s.layers.push(l);
        p.scenes.push(s);
        p.next_id = 100;
        p.videos.insert(50, Arc::new(v));
        p
    }

    fn slow(p: &Pixmap) -> Mask {
        std::thread::sleep(Duration::from_millis(30));
        let data = (0..160 * 96).map(|i| if i / 160 >= 48 { 255 } else { 0 }).collect();
        assert!(number(p) < 60);
        Mask { w: 160, h: 96, data }
    }

    #[test]
    fn an_export_waits_for_every_mask() {
        let dir = folder("export");
        fs::create_dir_all(&dir).unwrap();
        let p = project(open("images-b.mp4", slow), 2.0);
        let (out, set) = (dir.join("x.mp4"), Settings { side: 96, fps: 30, ..Settings::default() });
        let prog = Progress::default();
        let most = AtomicU32::new(0);
        std::thread::scope(|sc| {
            let job = sc.spawn(|| export::run(&p, &set, &out, &prog));
            while !job.is_finished() {
                most.fetch_max(prog.cutting.load(Relaxed), Relaxed);
                std::thread::sleep(Duration::from_millis(2));
            }
            job.join().unwrap().unwrap();
        });
        // L'attente se voit, puis s'efface.
        assert!(most.load(Relaxed) > 300 && prog.cutting.load(Relaxed) == 0, "{most:?}");
        let made = Video::open(&out).unwrap();
        for i in 0..60 {
            let a = made.picture(Shot::from(i as f64 / 30.0), 1.0).unwrap();
            let top = a.image.pixel(80, 12).unwrap();
            assert!(top.green() > 170 && top.red() < 40, "image {i} : {top:?}");
            assert_eq!(number(&a.image), i);
        }
        // Une image seule attend aussi la sienne.
        let q = project(open("images-b.mp4", slow), 2.0);
        export::snapshot(&q, 17.0 / 30.0, &set, &dir.join("x.png")).unwrap();
        let img = tiny_skia::Pixmap::load_png(dir.join("x.png")).unwrap();
        assert!(img.pixel(80, 12).unwrap().green() > 170);
        assert_eq!((number(&img), matte(&q.videos[&50]).known().len()), (17, 1));
        _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelling_does_not_wait_for_the_masks() {
        let dir = folder("abandon");
        fs::create_dir_all(&dir).unwrap();
        let p = project(open("images-b.mp4", slow), 2.0);
        let prog = Progress::default();
        let since = Instant::now();
        std::thread::scope(|sc| {
            let job = sc.spawn(|| export::run(&p, &Settings::default(), &dir.join("x.mp4"), &prog));
            std::thread::sleep(Duration::from_millis(100));
            prog.cancel.store(true, Relaxed);
            assert_eq!(job.join().unwrap().unwrap_err(), export::CANCELLED);
        });
        assert!(since.elapsed() < Duration::from_millis(400), "{:?}", since.elapsed());
        assert!(!dir.join("x.mp4").exists());
        // Le calcul s'arrête aussi : il ne reste personne pour l'attendre.
        std::thread::sleep(Duration::from_millis(400));
        let n = matte(&p.videos[&50]).known().len();
        assert!(n < 45, "{n}");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(matte(&p.videos[&50]).known().len(), n);
        _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_plain_colour_leaves_a_video_without_waiting() {
        let v = Video::open(&file("images-b.mp4")).unwrap();
        let cut = Cut { mode: CutMode::Key, key: Color::hex(0xE61E1E), ..Cut::default() };
        for t in [0.0, 1.0] {
            let whole = v.picture(t, 1.0).unwrap();
            let a = v.picture_cut(t, 1.0, &cut).unwrap();
            // Le coin rouge part, les bandes grises restent telles quelles.
            assert_eq!(a.image.pixel(8, 8).unwrap().alpha(), 0, "{:?}", whole.image.pixel(8, 8));
            assert_eq!(number(&a.image), number(&whole.image));
            assert_eq!(a.image.pixel(150, 72), whole.image.pixel(150, 72));
        }
        assert!(crate::want::wanted().is_empty());
    }

    #[test]
    fn the_preview_knows_what_it_is_waiting_for() {
        let v = open("images-b.mp4", slow);
        let cut = Cut { mode: CutMode::Auto, ..Cut::default() };
        _ = crate::want::wanted();
        v.find_people(For::Preview, (0..60).collect(), None, None);
        let a = v.picture_cut(1.9, 1.0, &cut).unwrap();
        assert_eq!(a.image.pixel(80, 12).unwrap().alpha(), 255);
        let want = crate::want::wanted();
        assert!(want.len() == 1 && !want[0].ready());
        finish(&v);
        assert!(want[0].ready());
        assert_eq!(v.picture_cut(1.9, 1.0, &cut).unwrap().image.pixel(80, 12).unwrap().alpha(), 0);
        assert!(crate::want::wanted().is_empty());
    }

    #[test]
    fn a_failure_is_told_and_stops_the_export() {
        fn look(_: &Pixmap) -> Mask {
            panic!("essai")
        }
        let p = project(open("images-b.mp4", look), 1.0);
        let out = std::env::temp_dir().join("motion-jamais.mp4");
        let e = export::run(&p, &Settings::default(), &out, &Progress::default()).unwrap_err();
        assert!(e.contains("Détourage impossible"), "{e}");
        // L'image reste entière plutôt que d'attendre pour rien.
        let cut = Cut { mode: CutMode::Auto, ..Cut::default() };
        _ = crate::want::wanted();
        assert!(p.videos[&50].picture_cut(0.0, 1.0, &cut).is_some() && crate::want::wanted().is_empty());
    }
}
