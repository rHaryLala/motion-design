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

/// Une application Mac contient le programme deux fois, pour les deux sortes de processeurs : ces données, elles, n'y
/// sont qu'une fois, dans son dossier `Resources`.
#[cfg(target_os = "macos")]
pub fn pieces() -> std::io::Result<Vec<Piece>> {
    let bundled = std::env::current_exe()?.parent().and_then(|d| Some(d.parent()?.join("Resources")));
    let dir = bundled.filter(|d| d.join("voix-1.bin").exists()).unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/pieces").into());
    (1..=6).map(|n| std::fs::read(dir.join(format!("voix-{n}.bin"))).map(Cow::Owned)).collect()
}
