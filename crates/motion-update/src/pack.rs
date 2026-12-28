//! Un paquet de mise à jour : la nouvelle version, moins les grosses données que le programme en place contient déjà
//! (le moteur d'écoute, les outils de détourage, les polices, les photos).
//!
//! `MDPAQUET`, la longueur du sommaire (4 octets), le sommaire (JSON), puis tout ce qui est nouveau, comprimé à la suite.

use crate::{Fail, Version};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

const MAGIC: &[u8; 8] = b"MDPAQUET";
/// Ce qu'on retient du début d'une donnée pour la retrouver dans un programme.
const HEAD: usize = 32;
/// En dessous, la reprendre ne ferait rien gagner.
const LEAST: usize = 32 * 1024;
const BLOCK: usize = 1 << 20;

#[derive(Serialize, Deserialize)]
struct Contents {
    version: String,
    /// Fichier à lancer.
    program: String,
    files: Vec<Entry>,
    /// Données reprises du programme en place, par empreinte.
    data: BTreeMap<String, Known>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    sha256: String,
    run: bool,
    parts: Vec<Part>,
}

#[derive(Serialize, Deserialize)]
enum Part {
    New(u64),
    Known(String),
}

#[derive(Serialize, Deserialize)]
struct Known {
    size: u64,
    head: String,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Empreinte de ce que donne `r`.
pub fn digest(mut r: impl Read) -> std::io::Result<String> {
    let (mut h, mut b) = (Sha256::new(), vec![0; BLOCK]);
    loop {
        match r.read(&mut b)? {
            0 => return Ok(hex(&h.finalize())),
            n => h.update(&b[..n]),
        }
    }
}

/// Un chemin qui reste dans le dossier où on le pose.
pub fn inside(p: &str) -> bool {
    !p.is_empty() && Path::new(p).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Tous les fichiers d'un dossier, ou le fichier lui-même.
fn files(p: &Path) -> std::io::Result<Vec<PathBuf>> {
    if !std::fs::symlink_metadata(p)?.is_dir() {
        return Ok(vec![p.into()]);
    }
    let mut all = Vec::new();
    for e in std::fs::read_dir(p)? {
        all.extend(files(&e?.path())?);
    }
    all.sort();
    Ok(all)
}

// ---------------------------------------------------------------- fabriquer

/// Met `source`, un programme ou un dossier d'application, dans le paquet `to`. `known` : les données que tout programme
/// en place contient, sous forme de fichiers. `program` : le fichier à lancer, vu du dossier qui contient `source`.
pub fn make(source: &Path, program: &str, version: Version, known: &[PathBuf], to: &Path) -> std::io::Result<()> {
    let home = source.parent().unwrap_or(Path::new(""));
    let mut old: Vec<(String, Vec<u8>)> = Vec::new();
    for k in known {
        let b = std::fs::read(k)?;
        if b.len() >= LEAST {
            old.push((digest(&b[..])?, b));
        }
    }
    let mut contents = Contents { version: version.to_string(), program: program.into(), files: Vec::new(), data: BTreeMap::new() };
    let mut body = ZlibEncoder::new(Vec::new(), Compression::best());
    for f in files(source)? {
        let b = std::fs::read(&f)?;
        let mut found: Vec<(usize, usize, &str)> = Vec::new();
        for (sum, k) in &old {
            found.extend(memchr::memmem::find_iter(&b, k).map(|at| (at, k.len(), &sum[..])));
        }
        found.sort();
        let (mut parts, mut at) = (Vec::new(), 0);
        for (start, len, sum) in found {
            // Une donnée contenue dans une autre est déjà prise.
            if start < at {
                continue;
            }
            if start > at {
                body.write_all(&b[at..start])?;
                parts.push(Part::New((start - at) as u64));
            }
            contents.data.entry(sum.into()).or_insert_with(|| Known { size: len as u64, head: hex(&b[start..start + HEAD]) });
            parts.push(Part::Known(sum.into()));
            at = start + len;
        }
        if at < b.len() {
            body.write_all(&b[at..])?;
            parts.push(Part::New((b.len() - at) as u64));
        }
        let path = f.strip_prefix(home).map_err(std::io::Error::other)?;
        let path = path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        contents.files.push(Entry { run: path == program, path, sha256: digest(&b[..])?, parts });
    }
    if !contents.files.iter().any(|f| f.run) {
        return Err(std::io::Error::other(format!("{program} n'est pas dans {}", source.display())));
    }
    let list = serde_json::to_vec(&contents)?;
    let mut out = File::create(to)?;
    out.write_all(MAGIC)?;
    out.write_all(&(list.len() as u32).to_le_bytes())?;
    out.write_all(&list)?;
    out.write_all(&body.finish()?)?;
    out.sync_all()
}

// ---------------------------------------------------------------- ouvrir

/// Fichiers où chercher les données d'un programme : lui-même et, dans une application Mac, son dossier de données.
pub fn sources(exe: &Path) -> Vec<PathBuf> {
    let beside = exe.parent().and_then(Path::parent).map(|d| d.join("Resources")).filter(|d| d.is_dir());
    let mut all = beside.and_then(|d| files(&d).ok()).unwrap_or_default();
    all.push(exe.into());
    all
}

/// Reconstitue la version du paquet dans le dossier `to`, qui ne doit pas exister. Rend le chemin du programme à lancer,
/// vu de ce dossier. `go` répond faux pour abandonner.
pub fn open(pack: &Path, sources: &[PathBuf], to: &Path, version: Version, go: &dyn Fn() -> bool) -> Result<String, Fail> {
    let bad = |s: &str| Fail::Bad(s.into());
    let mut r = BufReader::new(File::open(pack)?);
    let mut start = [0; 12];
    r.read_exact(&mut start)?;
    let len = u32::from_le_bytes([start[8], start[9], start[10], start[11]]);
    if &start[..8] != MAGIC || len > 4 << 20 {
        return Err(bad("ce n'est pas une mise à jour"));
    }
    let mut list = vec![0; len as usize];
    r.read_exact(&mut list)?;
    let c: Contents = serde_json::from_slice(&list).map_err(|_| bad("sommaire illisible"))?;
    if Version::read(&c.version) != Some(version) || !c.files.iter().any(|f| f.path == c.program) || !c.files.iter().all(|f| inside(&f.path)) {
        return Err(bad("sommaire inattendu"));
    }
    let places = find(&c.data, sources, go)?;
    let mut body = ZlibDecoder::new(r);
    std::fs::create_dir_all(to)?;
    let mut b = vec![0; BLOCK];
    for f in &c.files {
        let path = to.join(&f.path);
        std::fs::create_dir_all(path.parent().unwrap_or(to))?;
        let mut h = Sha256::new();
        let mut out = File::options().write(true).create_new(true).open(&path)?;
        for p in &f.parts {
            let mut copy = |from: &mut dyn Read, mut left: u64| -> Result<(), Fail> {
                while left > 0 {
                    if !go() {
                        return Err(Fail::Stopped);
                    }
                    let n = left.min(BLOCK as u64) as usize;
                    from.read_exact(&mut b[..n]).map_err(|_| bad("contenu incomplet"))?;
                    h.update(&b[..n]);
                    out.write_all(&b[..n])?;
                    left -= n as u64;
                }
                Ok(())
            };
            match p {
                Part::New(n) => copy(&mut body, *n)?,
                Part::Known(k) => {
                    let ((from, at), size) = places.get(k).zip(c.data.get(k)).ok_or_else(|| bad("donnée inconnue")).map(|(p, k)| (p, k.size))?;
                    let mut from = File::open(from)?;
                    from.seek(SeekFrom::Start(*at))?;
                    copy(&mut from, size)?;
                }
            }
        }
        if hex(&h.finalize()) != f.sha256 {
            return Err(bad("un fichier ne correspond pas"));
        }
        #[cfg(unix)]
        if f.run {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        // Une coupure de courant juste après ne doit pas laisser un fichier vide.
        out.sync_all()?;
    }
    Ok(c.program)
}

type Places = HashMap<String, (PathBuf, u64)>;

/// Où se trouve chaque donnée demandée, vérifiée.
fn find(data: &BTreeMap<String, Known>, sources: &[PathBuf], go: &dyn Fn() -> bool) -> Result<Places, Fail> {
    let mut places = Places::new();
    for s in sources {
        let missing: Vec<(&String, &Known)> = data.iter().filter(|(k, _)| !places.contains_key(*k)).collect();
        if missing.is_empty() {
            break;
        }
        let Ok(len) = std::fs::metadata(s).map(|m| m.len()) else { continue };
        let mut f = File::open(s)?;
        for (sum, at) in heads(&mut f, &missing, go)? {
            let size = data[&sum].size;
            if places.contains_key(&sum) || at + size > len {
                continue;
            }
            f.seek(SeekFrom::Start(at))?;
            if digest((&mut f).take(size))? == sum {
                places.insert(sum, (s.clone(), at));
            }
            if !go() {
                return Err(Fail::Stopped);
            }
        }
    }
    match data.keys().all(|k| places.contains_key(k)) {
        true => Ok(places),
        false => Err(Fail::Bad("le programme en place est trop ancien".into())),
    }
}

/// Endroits d'un fichier où une de ces données pourrait commencer.
fn heads(f: &mut File, data: &[(&String, &Known)], go: &dyn Fn() -> bool) -> Result<Vec<(String, u64)>, Fail> {
    let finders: Vec<_> = data
        .iter()
        .filter_map(|(sum, k)| {
            let head: Option<Vec<u8>> = (0..HEAD).map(|i| u8::from_str_radix(k.head.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
            Some((*sum, memchr::memmem::Finder::new(&head?).into_owned()))
        })
        .collect();
    let mut out = Vec::new();
    let (mut b, mut kept, mut at) = (vec![0; 8 * BLOCK], 0, 0u64);
    loop {
        if !go() {
            return Err(Fail::Stopped);
        }
        let n = f.read(&mut b[kept..])?;
        if n == 0 {
            return Ok(out);
        }
        let end = kept + n;
        for (sum, finder) in &finders {
            out.extend(finder.find_iter(&b[..end]).map(|i| (sum.to_string(), at + i as u64)));
        }
        // Un début à cheval sur deux morceaux : on garde de quoi le voir, sans revoir un début entier.
        let keep = end.min(HEAD - 1);
        b.copy_within(end - keep..end, 0);
        at += (end - keep) as u64;
        kept = keep;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{noise, room};

    fn all(d: &Path) -> Vec<(String, Vec<u8>)> {
        files(d).unwrap().iter().map(|f| (f.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(f).unwrap())).collect()
    }

    /// Deux grosses données, l'ancien programme qui les contient, et le nouveau.
    fn scene(d: &Path) -> (Vec<PathBuf>, PathBuf, PathBuf) {
        let (a, b) = (noise(1, 300_000), noise(2, 9_000_000));
        let known = [d.join("a.bin"), d.join("b.bin")];
        std::fs::write(&known[0], &a).unwrap();
        std::fs::write(&known[1], &b).unwrap();
        std::fs::create_dir_all(d.join("ancien")).unwrap();
        std::fs::create_dir_all(d.join("neuf")).unwrap();
        let (old, new) = (d.join("ancien/P.exe"), d.join("neuf/P.exe"));
        std::fs::write(&old, [&noise(3, 77_777), &b[..], &noise(4, 10), &a[..]].concat()).unwrap();
        std::fs::write(&new, [&noise(5, 50_000), &a[..], &noise(6, 40_000), &b[..], &a[..], &noise(7, 5)].concat()).unwrap();
        (known.to_vec(), old, new)
    }

    #[test]
    fn a_program_comes_back_whole_and_the_pack_is_light() {
        let d = room("paquet");
        let (known, old, new) = scene(&d);
        let v = Version(1, 1, 0);
        make(&new, "P.exe", v, &known, &d.join("p")).unwrap();
        let size = std::fs::metadata(d.join("p")).unwrap().len();
        assert!(size < 100_000, "{size}");
        assert_eq!(open(&d.join("p"), &sources(&old), &d.join("mis"), v, &|| true).unwrap(), "P.exe");
        assert!(all(&d.join("mis")) == all(&d.join("neuf")));
        // Rien ne se pose sur un dossier déjà là.
        assert!(open(&d.join("p"), &sources(&old), &d.join("mis"), v, &|| true).is_err());
    }

    #[test]
    fn a_mac_application_comes_back_whole() {
        let d = room("paquet-mac");
        let (known, ..) = scene(&d);
        let make_app = |home: &str, n: u64| {
            let app = d.join(home).join("Motion Design.app/Contents");
            std::fs::create_dir_all(app.join("MacOS")).unwrap();
            std::fs::create_dir_all(app.join("Resources")).unwrap();
            std::fs::create_dir_all(app.join("_CodeSignature")).unwrap();
            std::fs::write(app.join("MacOS/MotionDesign"), noise(n, 60_000)).unwrap();
            std::fs::write(app.join("_CodeSignature/CodeResources"), noise(n + 1, 500)).unwrap();
            std::fs::write(app.join("Resources/vide"), []).unwrap();
            known.iter().for_each(|k| _ = std::fs::copy(k, app.join("Resources").join(k.file_name().unwrap())).unwrap());
            app.parent().unwrap().to_path_buf()
        };
        let (old, new) = (make_app("a", 10), make_app("n", 20));
        let v = Version(2, 0, 0);
        let program = "Motion Design.app/Contents/MacOS/MotionDesign";
        make(&new, program, v, &known, &d.join("p")).unwrap();
        assert!(std::fs::metadata(d.join("p")).unwrap().len() < 70_000);
        let exe = open(&d.join("p"), &sources(&old.join("Contents/MacOS/MotionDesign")), &d.join("mis"), v, &|| true).unwrap();
        assert_eq!(exe, program);
        assert!(all(&d.join("mis")) == all(&d.join("n")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join("mis").join(exe)).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }

    #[test]
    fn a_damaged_or_foreign_pack_is_refused() {
        let d = room("paquet-abime");
        let (known, old, new) = scene(&d);
        let v = Version(1, 1, 0);
        make(&new, "P.exe", v, &known, &d.join("p")).unwrap();
        let good = std::fs::read(d.join("p")).unwrap();
        let open = |b: &[u8], n: &str, from: &Path, v| {
            std::fs::write(d.join("q"), b).unwrap();
            super::open(&d.join("q"), &sources(from), &d.join(n), v, &|| true)
        };
        let mut turned = good.clone();
        let at = good.len() - 30_000;
        turned[at] ^= 1;
        assert!(open(&turned, "1", &old, v).is_err());
        assert!(open(&good[..good.len() - 50], "2", &old, v).is_err());
        assert!(open(b"MDPAQUET\xff\xff\xff\xff", "3", &old, v).is_err());
        assert!(open(b"", "4", &old, v).is_err());
        // Une version pour une autre, ou des données que le programme en place n'a pas.
        assert!(open(&good, "5", &old, Version(1, 2, 0)).is_err());
        assert!(matches!(open(&good, "6", &known[0], v), Err(Fail::Bad(_))));
        // Un chemin qui sortirait du dossier.
        let text = String::from_utf8_lossy(&good[12..]).find("P.exe").is_some();
        assert!(text);
        let n = good.windows(5).position(|w| w == b"P.exe").unwrap();
        let mut out = good.clone();
        out[n..n + 5].copy_from_slice(b"../xe");
        while let Some(n) = out.windows(5).position(|w| w == b"P.exe") {
            out[n..n + 5].copy_from_slice(b"../xe");
        }
        assert!(open(&out, "7", &old, v).is_err());
        assert!(!d.join("xe").exists());
        assert!(["..", "a/../b", "/a", "", "./a"].iter().all(|p| !inside(p) || *p == "./a"));
    }

    #[test]
    fn a_start_across_two_reads_is_seen() {
        let d = room("paquet-cheval");
        let k = noise(9, 40_000);
        for shift in [8 * BLOCK - 1, 8 * BLOCK - 16, 8 * BLOCK - 31, 8 * BLOCK - 32, 8 * BLOCK] {
            let p = d.join("f");
            std::fs::write(&p, [&noise(8, shift), &k[..], &[1, 2, 3]].concat()).unwrap();
            let sum = digest(&k[..]).unwrap();
            let data = BTreeMap::from([(sum.clone(), Known { size: k.len() as u64, head: hex(&k[..HEAD]) })]);
            assert_eq!(find(&data, &[d.join("absent"), p.clone()], &|| true).unwrap()[&sum], (p, shift as u64));
        }
    }
}
