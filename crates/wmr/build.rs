//! Gives the Windows program its icon and its name.

fn main() {
    println!("cargo::rerun-if-changed=../../assets/icon/icon.ico");
    println!("cargo::rerun-if-changed=build.rs");
    // Only Windows itself has the program that packs them.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && cfg!(windows) {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/icon/icon.ico")
            .set("ProductName", "WittyMediaRenamer")
            .set("FileDescription", "WittyMediaRenamer")
            .set("CompanyName", "WittyWilla and contributors")
            .set("LegalCopyright", "AGPL-3.0-or-later");
        r.compile().expect("the icon goes into the program");
    }
}
