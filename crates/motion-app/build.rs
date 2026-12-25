//! Donne au `.exe` son icône et sa fiche de version.
fn main() {
    println!("cargo:rerun-if-changed=assets/icone.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icone.ico")
            .set("ProductName", "Motion Design")
            .set("FileDescription", "Motion Design")
            .compile()
            .expect("icône de l'exécutable");
    }
}
