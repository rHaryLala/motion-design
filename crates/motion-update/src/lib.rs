//! Mises à jour : le logiciel cherche seul une nouvelle version, la télécharge pendant qu'on travaille, et la prend au
//! démarrage suivant. Le programme installé passe la main à la version la plus récente, rangée dans les données de
//! l'utilisateur : il n'y a donc ni mot de passe, ni dossier protégé, ni programme à moitié écrit. Sous Windows, elle prend
//! d'abord la place du programme installé, pour garder la même icône dans la barre des tâches (voir `seat`).

pub mod net;
pub mod pack;
pub mod place;
mod seat;
#[cfg(test)]
mod testing;

use net::Site;
use place::{Card, Shelf, erase};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Les versions publiées de ce logiciel.
const SITE: &str = "https://github.com/rharylala/motion-design/releases";
/// Programme installé, donné par lui à la version qu'il lance.
const HOME: &str = "HETSIKA_INSTALLE";
/// Adresse d'essai. Seul cet ordinateur peut y répondre.
const TRIAL: &str = "HETSIKA_ESSAI";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// « 1.2.3 », ou « v1.2.3 » comme on l'écrit en publiant.
    pub fn read(s: &str) -> Option<Version> {
        let mut n = s.strip_prefix('v').unwrap_or(s).split('.').map(|p| p.parse().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }

    /// Celle de ce programme.
    pub fn now() -> Version {
        Version::read(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug)]
pub enum Fail {
    /// Pas de connexion, ou elle a lâché : on réessaiera.
    Net,
    /// L'ordinateur refuse d'écrire ou de lire.
    Disk(std::io::Error),
    Bad(String),
    Stopped,
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        Fail::Disk(e)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Rien n'a encore été cherché.
    Quiet,
    Looking,
    UpToDate,
    Offline,
    /// En cours de téléchargement : part faite, 0 à 1.
    Coming(Version, f32),
    /// Il ne reste qu'à redémarrer.
    Ready(Version, String),
    Failed(String),
}

/// Le système de cet ordinateur, tel que l'annonce le nomme.
pub fn system() -> &'static str {
    match std::env::consts::OS {
        "macos" => "mac",
        s => s,
    }
}

// ---------------------------------------------------------------- au démarrage

/// Passe la main à la version la plus récente, s'il y en a une. Ne revient que si c'est à ce programme de continuer.
pub fn hand_over(dir: &Path) {
    let Ok(me) = std::env::current_exe() else { return };
    let shelf = Shelf(dir.into());
    if let Some(old) = std::env::var_os(HOME) {
        // Un Mac garde la même icône, et protège les applications installées : rien à y déplacer.
        if cfg!(windows) {
            let old = seat::home(&shelf, old.into(), listed);
            let args: Vec<OsString> = std::env::args_os().skip(1).collect();
            if me != old && old.is_file() && seat::take(&shelf, Version::now(), &me, &old, &args).is_ok() {
                std::process::exit(0);
            }
        }
        // Place refusée : on continue d'ici.
        return;
    }
    let Some((v, program)) = shelf.best(Version::now()) else { return };
    if !shelf.begin(v) {
        return;
    }
    let mut c = Command::new(program);
    c.args(std::env::args_os().skip(1)).env(HOME, me);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Le même programme aux yeux du système : une seule icône dans le Dock.
        let _ = c.exec();
    }
    #[cfg(not(unix))]
    if let Ok(child) = c.spawn() {
        front(child.id());
        std::process::exit(0);
    }
}

/// Laisse la fenêtre de ce programme venir devant.
#[cfg(windows)]
fn front(id: u32) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(id: u32) -> i32;
    }
    unsafe { AllowSetForegroundWindow(id) };
}
#[cfg(not(windows))]
fn front(_: u32) {}

/// Programme installé : celui-ci, ou celui qui lui a passé la main.
fn installed() -> Option<PathBuf> {
    let me = std::env::current_exe().ok();
    std::env::var_os(HOME).map(PathBuf::from).filter(|p| p.is_file()).or(me)
}

/// Relance le logiciel, à appeler une fois sa fenêtre fermée. `file` : le projet à rouvrir.
pub fn restart(file: Option<&Path>) -> std::io::Result<()> {
    let exe = installed().ok_or(std::io::ErrorKind::NotFound)?;
    let args: Vec<OsString> = file.map(|f| f.into()).into_iter().collect();
    let mut c = match application(&exe) {
        // Comme un double-clic : le système connaît alors le programme, son icône et son menu.
        Some(app) => {
            let mut c = Command::new("/usr/bin/open");
            c.arg("-n").arg(app);
            if !args.is_empty() {
                c.arg("--args");
            }
            c
        }
        None => Command::new(exe),
    };
    c.args(args).env_remove(HOME).spawn().map(|_| ())
}

/// Dossier d'application dont voici le programme, sur un Mac.
fn application(exe: &Path) -> Option<&Path> {
    let app = exe.parent()?.parent()?.parent()?;
    (cfg!(target_os = "macos") && app.extension()? == "app").then_some(app)
}

// ---------------------------------------------------------------- pendant qu'on travaille

#[derive(Clone)]
pub struct Updater {
    now: Version,
    shelf: Shelf,
    site: Site,
    sources: Vec<PathBuf>,
    state: Arc<Mutex<State>>,
    /// Prévient l'interface que l'état a changé.
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    /// `dir` : où ranger les versions.
    pub fn new(dir: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Updater {
        let trial = std::env::var(TRIAL).ok().filter(|b| net::local(b));
        // La version en marche d'abord : elle a au moins les données de celle qui suit.
        let mut exes: Vec<PathBuf> = std::env::current_exe().into_iter().chain(installed()).collect();
        exes.dedup();
        Updater {
            now: Version::now(),
            shelf: Shelf(dir),
            site: Site::new(trial.as_deref().unwrap_or(SITE)),
            sources: exes.iter().flat_map(|e| pack::sources(e)).collect(),
            state: Arc::new(Mutex::new(State::Quiet)),
            wake: Arc::new(wake),
        }
    }

    /// Cherche comme le ferait la version `now` : pour essayer une publication sans garder d'ancien programme.
    pub fn at(self, now: Version) -> Updater {
        Updater { now, ..self }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        (self.wake)();
    }

    /// La fenêtre s'est affichée : cette version marche. Rend ses nouveautés la première fois qu'elle s'ouvre.
    pub fn settle(&self) -> Option<String> {
        let guest = std::env::var_os(HOME).is_some();
        if cfg!(windows) && !guest {
            if let Ok(me) = std::env::current_exe() {
                erase(&seat::former(&me));
            }
            if self.shelf.card(self.now).is_some() {
                declare(self.now);
            }
        }
        // Un Mac protège les applications installées : là, la nouvelle version reste à part.
        if guest && cfg!(windows) && let (Ok(me), Some(old)) = (std::env::current_exe(), installed()) {
            let now = self.now;
            std::thread::spawn(move || {
                if adopt(&me, &old).is_ok() {
                    declare(now);
                }
            });
        }
        let notes = self.shelf.card(self.now).map(|c| c.notes).unwrap_or_default();
        self.shelf.settle(self.now, !guest).then_some(notes)
    }

    /// Cherche une nouvelle version et la prépare, sans gêner. Ne fait rien si c'est déjà en cours.
    pub fn look(&self) {
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*s, State::Looking | State::Coming(..)) {
                return;
            }
            // Une version prête le reste, même si la recherche d'une plus récente échoue.
            if !matches!(*s, State::Ready(..)) {
                *s = State::Looking;
            }
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let before = me.state();
            let after = match me.prepare() {
                Ok(s) => s,
                Err(_) if matches!(before, State::Ready(..)) => before,
                Err(Fail::Net | Fail::Stopped) => State::Offline,
                Err(Fail::Disk(e)) => State::Failed(match e.kind() {
                    std::io::ErrorKind::StorageFull => "il manque de la place sur l'ordinateur".into(),
                    _ => e.to_string(),
                }),
                Err(Fail::Bad(e)) => State::Failed(e),
            };
            me.set(after);
        });
    }

    fn prepare(&self) -> Result<State, Fail> {
        let Some(news) = self.site.news()? else { return Ok(self.nothing()) };
        let v = Version::read(&news.version).ok_or_else(|| Fail::Bad("annonce illisible".into()))?;
        let Some(p) = news.packs.get(system()) else { return Ok(self.nothing()) };
        if v <= self.now || self.shelf.failed(v) {
            return Ok(self.nothing());
        }
        if self.shelf.program(v).is_some() {
            return Ok(State::Ready(v, news.notes));
        }
        std::fs::create_dir_all(&self.shelf.0)?;
        let part = self.shelf.0.join(format!("{v}.part"));
        self.site.fetch(v, p, &part, &|done| {
            self.set(State::Coming(v, done as f32 / p.size.max(1) as f32));
            true
        })?;
        self.set(State::Coming(v, 1.0));
        // Un reste d'une fois où l'ordinateur s'est éteint.
        let (draft, dir) = (self.shelf.0.join(format!("{v}.pose")), self.shelf.dir(v));
        [&draft, &dir].into_iter().for_each(|d| erase(d));
        let program = match pack::open(&part, &self.sources, &draft, v, &|| true) {
            Ok(p) => p,
            Err(e) => {
                erase(&draft);
                return Err(e);
            }
        };
        slide(&draft, &dir)?;
        self.shelf.write(v, &Card { program, notes: news.notes.clone(), tries: 0, works: false })?;
        erase(&part);
        Ok(State::Ready(v, news.notes))
    }

    /// Rien de neuf en ligne ; une version déjà prête reste à prendre.
    fn nothing(&self) -> State {
        match self.shelf.best(self.now) {
            Some((v, _)) => State::Ready(v, self.shelf.card(v).map(|c| c.notes).unwrap_or_default()),
            None => State::UpToDate,
        }
    }
}

/// Met le programme `me` à la place de `old`, d'un coup : à aucun moment il ne manque.
fn adopt(me: &Path, old: &Path) -> std::io::Result<()> {
    if me == old {
        return Ok(());
    }
    let mut name = old.as_os_str().to_owned();
    name.push(".neuf");
    let draft = PathBuf::from(name);
    let done = std::fs::copy(me, &draft)
        .and_then(|_| std::fs::File::options().write(true).open(&draft)?.sync_all())
        .and_then(|_| slide(&draft, old));
    if done.is_err() {
        erase(&draft);
    }
    done
}

/// Écrit le numéro de version dans la liste des applications de Windows, si le logiciel y est.
#[cfg(windows)]
fn declare(now: Version) {
    use winreg::{RegKey, enums::*};
    let path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Hetsika";
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(path, KEY_SET_VALUE) {
        _ = k.set_value("DisplayVersion", &now.to_string());
    }
}
#[cfg(not(windows))]
fn declare(_: Version) {}

/// Programme `name` là où l'installateur l'a mis, d'après la liste des applications de Windows.
#[cfg(windows)]
fn listed(name: &std::ffi::OsStr) -> Option<PathBuf> {
    use winreg::{RegKey, enums::*};
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Hetsika").ok()?;
    let dir: OsString = k.get_value("InstallLocation").ok()?;
    Some(PathBuf::from(dir).join(name))
}
#[cfg(not(windows))]
fn listed(_: &std::ffi::OsStr) -> Option<PathBuf> {
    None
}

/// Donne son nom à un dossier ou un fichier tout juste écrit. Un antivirus peut le tenir un instant.
fn slide(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..40 {
        if std::fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    std::fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{NEWS, News, Pack};
    use crate::testing::{Served, noise, room};

    #[test]
    fn versions_are_read_and_compared_as_numbers() {
        assert_eq!(Version::read("v1.10.2"), Some(Version(1, 10, 2)));
        assert!(Version(1, 10, 0) > Version(1, 9, 9));
        assert!(["", "1.2", "1.2.3.4", "1.2.x", "1.+2.3", "1.2.3-b", "vv1.2.3"].iter().all(|s| Version::read(s).is_none()));
        assert!(Version::now() >= Version(1, 0, 0));
        assert_eq!(Version(1, 2, 3).to_string(), "1.2.3");
    }

    /// Un logiciel installé en 1.0.0 et un site qui propose autre chose.
    fn scene(name: &str, v: Version) -> (PathBuf, Vec<(String, Vec<u8>)>) {
        let d = room(name);
        let k = noise(1, 200_000);
        std::fs::write(d.join("k"), &k).unwrap();
        std::fs::write(d.join("installe"), [&noise(2, 999), &k[..]].concat()).unwrap();
        std::fs::create_dir(d.join("neuf")).unwrap();
        std::fs::write(d.join("neuf/P"), [&noise(3, 5000), &k[..], b"fin"].concat()).unwrap();
        pack::make(&d.join("neuf/P"), "P", v, &[d.join("k")], &d.join("paquet")).unwrap();
        let b = std::fs::read(d.join("paquet")).unwrap();
        let p = Pack { name: "p".into(), size: b.len() as u64, sha256: pack::digest(&b[..]).unwrap() };
        let news = News { version: format!("v{v}"), notes: "Du neuf".into(), packs: [(system().to_string(), p)].into() };
        (d, vec![(format!("/latest/download/{NEWS}"), serde_json::to_vec(&news).unwrap()), (format!("/download/v{v}/p"), b)])
    }

    fn updater(d: &Path, s: &Served) -> Updater {
        let mut u = Updater::new(d.join("versions"), || ());
        (u.now, u.site, u.sources) = (Version(1, 0, 0), Site::new(&s.base), vec![d.join("installe")]);
        u
    }

    fn done(u: &Updater) -> State {
        u.look();
        loop {
            match u.state() {
                State::Looking | State::Coming(..) => std::thread::sleep(Duration::from_millis(5)),
                s => return s,
            }
        }
    }

    #[test]
    fn a_new_version_gets_ready_by_itself() {
        let v = Version(1, 1, 0);
        let (d, files) = scene("tout", v);
        let s = Served::new(files, &[], true);
        let u = updater(&d, &s);
        assert_eq!(done(&u), State::Ready(v, "Du neuf".into()));
        let (found, exe) = u.shelf.best(u.now).unwrap();
        assert!(found == v && std::fs::read(exe).unwrap() == std::fs::read(d.join("neuf/P")).unwrap());
        assert!(!d.join("versions/1.1.0.part").exists() && !d.join("versions/1.1.0.pose").exists());
        // Pas téléchargée deux fois.
        let sent = s.sent();
        assert_eq!(done(&u), State::Ready(v, "Du neuf".into()));
        std::thread::sleep(Duration::from_millis(100));
        assert!(s.sent() - sent < 1000);
        // Une fois en marche, elle est à jour et le dit une seule fois.
        assert!(u.shelf.begin(v));
        let mut n = updater(&d, &s);
        n.now = v;
        assert_eq!((n.settle(), n.settle()), (Some("Du neuf".into()), None));
        assert_eq!(done(&n), State::UpToDate);
    }

    #[test]
    fn a_version_that_never_opened_is_not_offered_again() {
        let v = Version(1, 1, 0);
        let (d, files) = scene("panne", v);
        let s = Served::new(files, &[], true);
        let u = updater(&d, &s);
        assert!(matches!(done(&u), State::Ready(..)));
        assert!(u.shelf.begin(v) && u.shelf.begin(v));
        assert_eq!(u.settle(), None);
        assert_eq!(done(&updater(&d, &s)), State::UpToDate);
    }

    #[test]
    fn offline_or_nothing_new_stays_quiet() {
        let (d, files) = scene("calme", Version(1, 0, 0));
        assert_eq!(done(&updater(&d, &Served::new(files, &[], true))), State::UpToDate);
        assert_eq!(done(&updater(&d, &Served::new(vec![], &[], true))), State::UpToDate);
        let mut u = updater(&d, &Served::new(vec![], &[], true));
        u.site = Site::new("http://127.0.0.1:1");
        assert_eq!(done(&u), State::Offline);
        assert!(!d.join("versions").exists());
    }

    #[test]
    fn a_version_that_works_becomes_the_installed_one() {
        let d = room("adopte");
        let (me, old) = (d.join("neuf.exe"), d.join("P.exe"));
        std::fs::write(&me, b"neuf").unwrap();
        std::fs::write(&old, b"ancien").unwrap();
        adopt(&me, &old).unwrap();
        assert!(std::fs::read(&old).unwrap() == b"neuf" && me.exists());
        adopt(&old, &old).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        assert!(adopt(&d.join("absent"), &old).is_err() && std::fs::read(&old).unwrap() == b"neuf");
    }

    #[test]
    fn a_ready_version_waits_even_offline() {
        let v = Version(1, 1, 0);
        let (d, files) = scene("attente", v);
        let mut u = updater(&d, &Served::new(files, &[], true));
        let ready = done(&u);
        u.site = Site::new("http://127.0.0.1:1");
        u.look();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(u.state(), ready);
    }

    #[test]
    fn a_broken_pack_leaves_nothing_behind() {
        let v = Version(1, 1, 0);
        let (d, files) = scene("casse", v);
        std::fs::write(d.join("installe"), b"trop ancien").unwrap();
        let u = updater(&d, &Served::new(files, &[], true));
        assert!(matches!(done(&u), State::Failed(_)));
        assert!(u.shelf.best(u.now).is_none() && !d.join("versions/1.1.0.pose").exists() && !d.join("versions/1.1.0").exists());
    }
}
