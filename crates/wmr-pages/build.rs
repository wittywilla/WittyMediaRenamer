//! Builds the credits and license texts in. A text that isn't there yet is left out.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut all = vec![
        ("Credits".to_owned(), root.join("THIRD-PARTY.md")),
        ("This app: AGPL 3.0".to_owned(), root.join("LICENSE")),
    ];
    let dir = root.join("licenses");
    let mut rest: Vec<PathBuf> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    rest.sort();
    for p in rest {
        let hidden = p.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.'));
        if p.is_file() && !hidden {
            all.push((title(&p), p));
        }
    }
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut code = String::from("pub static TEXTS: &[(&str, &str)] = &[\n");
    for (i, (name, path)) in all.iter().enumerate() {
        println!("cargo::rerun-if-changed={}", path.display());
        let Ok(b) = fs::read(path) else { continue };
        let copy = format!("text{i}.txt");
        fs::write(out.join(&copy), String::from_utf8_lossy(&b).replace('\r', "").replace('\t', "    ")).unwrap();
        code.push_str(&format!("({name:?}, include_str!({copy:?})),\n"));
    }
    code.push_str("];\n");
    fs::write(out.join("texts.rs"), code).unwrap();
}

fn title(p: &Path) -> String {
    let s = p.file_stem().unwrap_or_default().to_string_lossy();
    if s == "RUST-CRATES" { "Rust libraries".into() } else { s.replace('-', " ") }
}
