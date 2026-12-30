fn main() {
    // Without it, Windows treats the program like one from 2006: no see-through child windows, and blurry on sharp screens.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let here = std::env::var("CARGO_MANIFEST_DIR").expect("cargo says where it is");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{here}\\panel.manifest");
        println!("cargo:rerun-if-changed=panel.manifest");
    }
}
