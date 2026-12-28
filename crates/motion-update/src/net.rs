//! Lire l'annonce d'une nouvelle version et télécharger son paquet, par morceaux : une coupure ne fait rien perdre.

use crate::{Fail, Version, pack};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use ureq::Agent;

/// Nom de l'annonce, jointe en dernier à chaque version publiée.
pub const NEWS: &str = "mise-a-jour.json";
const CHUNK: u64 = 2 << 20;
/// Au-delà, ce n'est plus une mise à jour.
const HUGE: u64 = 2 << 30;

#[derive(Debug, Serialize, Deserialize)]
pub struct News {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    /// Un paquet par système : « mac », « windows ».
    pub packs: BTreeMap<String, Pack>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pack {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// Où sont publiées les versions.
#[derive(Clone)]
pub struct Site {
    base: String,
    agent: Agent,
    /// Attente avant de réessayer.
    pause: Duration,
}

impl Site {
    pub fn new(base: &str) -> Site {
        // Les certificats sont jugés par l'ordinateur, comme dans son navigateur.
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .build();
        let secret = !local(base);
        let agent = Agent::config_builder()
            .tls_config(tls)
            .https_only(secret)
            .http_status_as_error(false)
            .user_agent("MotionDesign")
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(180)))
            .build()
            .new_agent();
        Site { base: base.trim_end_matches('/').into(), agent, pause: Duration::from_secs(if secret { 3 } else { 0 }) }
    }

    /// L'annonce de la dernière version, s'il y en a une.
    pub fn news(&self) -> Result<Option<News>, Fail> {
        let mut r = self.agent.get(format!("{}/latest/download/{NEWS}", self.base)).call().map_err(|_| Fail::Net)?;
        match r.status().as_u16() {
            200 => {
                let text = r.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|_| Fail::Net)?;
                serde_json::from_slice(&text).map(Some).map_err(|_| Fail::Bad("annonce illisible".into()))
            }
            // Rien de publié, ou une version dont les fichiers se préparent encore.
            404 => Ok(None),
            _ => Err(Fail::Net),
        }
    }

    /// Télécharge `p` dans `to`, en reprenant ce qui y est déjà. `step` reçoit ce qui est fait, et répond faux pour arrêter.
    pub fn fetch(&self, v: Version, p: &Pack, to: &Path, step: &dyn Fn(u64) -> bool) -> Result<(), Fail> {
        if !pack::inside(&p.name) || p.name.contains(['/', '\\', '?', '#', '%']) || p.size > HUGE {
            return Err(Fail::Bad("annonce inattendue".into()));
        }
        let url = format!("{}/download/v{v}/{}", self.base, p.name);
        let mut f = File::options().read(true).write(true).create(true).truncate(false).open(to)?;
        let mut done = f.metadata()?.len();
        if done > p.size {
            f.set_len(0)?;
            done = 0;
        }
        let mut miss = 0;
        while done < p.size {
            if !step(done) {
                return Err(Fail::Stopped);
            }
            match self.chunk(&url, done, p.size, &mut f) {
                Ok(end) => (done, miss) = (end, 0),
                Err(Fail::Net) if miss < 3 => {
                    miss += 1;
                    // Ce qui a eu le temps d'arriver est gardé.
                    done = f.metadata()?.len().min(p.size);
                    std::thread::sleep(self.pause * miss);
                }
                Err(e) => return Err(e),
            }
        }
        f.sync_all()?;
        f.seek(SeekFrom::Start(0))?;
        if pack::digest(&mut f)? != p.sha256 {
            // Rien à en tirer : la prochaine fois, tout sera repris.
            f.set_len(0)?;
            return Err(Fail::Bad("le téléchargement est abîmé".into()));
        }
        Ok(())
    }

    /// Demande un morceau à partir de `from`, et rend jusqu'où on en est.
    fn chunk(&self, url: &str, from: u64, size: u64, f: &mut File) -> Result<u64, Fail> {
        let last = (from + CHUNK).min(size) - 1;
        let mut r = self.agent.get(url).header("Range", format!("bytes={from}-{last}")).call().map_err(|_| Fail::Net)?;
        // Un serveur qui ne sait pas donner un morceau donne tout.
        let (mut at, end) = match r.status().as_u16() {
            206 => (from, last + 1),
            200 => (0, size),
            _ => return Err(Fail::Net),
        };
        f.set_len(at)?;
        f.seek(SeekFrom::Start(at))?;
        let mut body = r.body_mut().with_config().limit(end - at + 1).reader();
        let mut b = vec![0; 64 << 10];
        while at < end {
            let n = body.read(&mut b).map_err(|_| Fail::Net)?;
            if n == 0 {
                return Err(Fail::Net);
            }
            let n = n.min((end - at) as usize);
            f.write_all(&b[..n])?;
            at += n as u64;
        }
        Ok(at)
    }
}

/// Sur cet ordinateur : seulement pour les essais.
pub fn local(base: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"].iter().any(|l| base.starts_with(l)) && !base.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Served, noise, room};
    use std::cell::Cell;

    fn pack(b: &[u8]) -> Pack {
        Pack { name: "p".into(), size: b.len() as u64, sha256: pack::digest(b).unwrap() }
    }

    #[test]
    fn a_cut_download_goes_on_where_it_stopped() {
        let d = room("reseau");
        let b = noise(1, 5_000_000);
        // Le serveur raccroche au milieu de sa deuxième réponse.
        let s = Served::new(vec![("/download/v1.1.0/p".into(), b.clone())], &[1], true);
        let (site, p, v) = (Site::new(&s.base), pack(&b), Version(1, 1, 0));
        site.fetch(v, &p, &d.join("f"), &|_| true).unwrap();
        assert!(std::fs::read(d.join("f")).unwrap() == b);
        assert!(s.sent() < b.len() as u64 + 300_000, "{}", s.sent());
        // Arrêté puis relancé plus tard.
        let seen = Cell::new(0);
        let r = site.fetch(v, &p, &d.join("g"), &|n| { seen.set(n); n < 3_000_000 });
        assert!(matches!(r, Err(Fail::Stopped)) && seen.get() >= 3_000_000);
        let before = s.sent();
        site.fetch(v, &p, &d.join("g"), &|_| true).unwrap();
        assert!(std::fs::read(d.join("g")).unwrap() == b && s.sent() - before < 2_000_000);
    }

    #[test]
    fn a_server_without_chunks_is_fine() {
        let d = room("reseau-entier");
        let b = noise(2, 3_000_000);
        let s = Served::new(vec![("/download/v1.1.0/p".into(), b.clone())], &[], false);
        std::fs::write(d.join("f"), &b[..100]).unwrap();
        Site::new(&s.base).fetch(Version(1, 1, 0), &pack(&b), &d.join("f"), &|_| true).unwrap();
        assert!(std::fs::read(d.join("f")).unwrap() == b);
    }

    #[test]
    fn a_wrong_file_is_refused_and_forgotten() {
        let d = room("reseau-faux");
        let b = noise(3, 1000);
        let s = Served::new(vec![("/download/v1.1.0/p".into(), noise(4, 1000))], &[], true);
        let site = Site::new(&s.base);
        assert!(matches!(site.fetch(Version(1, 1, 0), &pack(&b), &d.join("f"), &|_| true), Err(Fail::Bad(_))));
        assert_eq!(std::fs::metadata(d.join("f")).unwrap().len(), 0);
        for name in ["../p", "a/b", "", "p?x", "a\\b"] {
            let p = Pack { name: name.into(), ..pack(&b) };
            assert!(matches!(site.fetch(Version(1, 1, 0), &p, &d.join("h"), &|_| true), Err(Fail::Bad(_))), "{name}");
        }
        assert!(!d.join("h").exists());
    }

    #[test]
    fn only_this_computer_may_speak_in_clear() {
        assert!(local("http://127.0.0.1:80/x") && local("http://localhost:80"));
        assert!(!local("http://exemple.org") && !local("http://127.0.0.1.exemple.org") && !local("http://127.0.0.1:x@exemple.org/"));
        assert!(matches!(Site::new("http://exemple.invalid").news(), Err(Fail::Net)));
    }

    #[test]
    fn nothing_published_is_not_an_error() {
        let s = Served::new(vec![], &[], true);
        assert!(Site::new(&s.base).news().unwrap().is_none());
        assert!(matches!(Site::new("http://127.0.0.1:1").news(), Err(Fail::Net)));
    }
}
