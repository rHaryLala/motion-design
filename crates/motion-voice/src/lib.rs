//! Les données du moteur d'écoute, préparées par `tools/voix.py`, qui décrit leur format. Elles sont à part pour que
//! le reste du logiciel se compile vite.

use std::borrow::Cow;

pub type Piece = Cow<'static, [u8]>;

#[cfg(not(target_os = "macos"))]
pub fn pieces() -> std::io::Result<Vec<Piece>> {
    const ALL: [&[u8]; 6] = [
        include_bytes!("../pieces/voix-1.bin"),
        include_bytes!("../pieces/voix-2.bin"),
        include_bytes!("../pieces/voix-3.bin"),
        include_bytes!("../pieces/voix-4.bin"),
        include_bytes!("../pieces/voix-5.bin"),
        include_bytes!("../pieces/voix-6.bin"),
    ];
    Ok(ALL.map(Cow::Borrowed).to_vec())
}

#[cfg(target_os = "macos")]
pub fn pieces() -> std::io::Result<Vec<Piece>> {
    let home = concat!(env!("CARGO_MANIFEST_DIR"), "/pieces");
    (1..=6).map(|n| resource(&format!("voix-{n}.bin"), home).map(Cow::Owned)).collect()
}

/// Une application Mac contient le programme deux fois, pour les deux sortes de processeurs : ses grosses données,
/// elles, n'y sont qu'une fois, dans son dossier `Resources`. Hors d'une application, on les lit dans `home`.
#[cfg(any(target_os = "macos", test))]
pub fn resource(name: &str, home: &str) -> std::io::Result<Vec<u8>> {
    let bundled = std::env::current_exe().ok().and_then(|p| resources(&p)).map(|d| d.join(name));
    std::fs::read(bundled.filter(|p| p.exists()).unwrap_or_else(|| std::path::Path::new(home).join(name)))
}

/// Dossier des données d'une application dont voici le programme.
#[cfg(any(target_os = "macos", test))]
fn resources(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    Some(exe.parent()?.parent()?.join("Resources"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn data_is_found_beside_the_program_or_in_the_sources() {
        let exe = std::path::Path::new("/Applications/Motion Design.app/Contents/MacOS/MotionDesign");
        let dir = super::resources(exe).unwrap();
        assert_eq!(dir, std::path::Path::new("/Applications/Motion Design.app/Contents/Resources"));
        let home = concat!(env!("CARGO_MANIFEST_DIR"), "/pieces");
        let all = super::pieces().unwrap();
        assert!(super::resource("voix-6.bin", home).unwrap() == *all[5]);
        assert!(super::resource("absent.bin", home).is_err());
    }
}
