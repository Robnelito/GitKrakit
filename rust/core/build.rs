//! Lit `__version__` dans gitkrakit/__init__.py, seule source de vérité de la
//! version, et l'expose au code Rust via `env!("GITKRAKIT_VERSION")`.

use std::{env, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let init = manifest.join("../../gitkrakit/__init__.py");
    println!("cargo:rerun-if-changed={}", init.display());

    let source = fs::read_to_string(&init)
        .unwrap_or_else(|err| panic!("lecture de {} impossible : {err}", init.display()));
    let version = source
        .lines()
        .filter_map(|line| line.trim().strip_prefix("__version__"))
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(|value| value.trim().trim_matches('"').trim_matches('\'').to_string())
        .next()
        .unwrap_or_else(|| panic!("__version__ introuvable dans {}", init.display()));

    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        panic!("__version__ invalide (MAJOR.MINOR.PATCH attendu) : {version}");
    }
    println!("cargo:rustc-env=GITKRAKIT_VERSION={version}");
}
