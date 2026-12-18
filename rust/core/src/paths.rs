//! Normalisation de chemins, équivalente à `str(Path(p))` et
//! `os.path.normcase(os.path.abspath(p))` côté Python.

use std::env;
use std::path::{Component, Path, PathBuf};

/// Réécrit le chemin avec le séparateur natif, sans `.` ni séparateur final
/// (comme `pathlib.Path`).
pub fn normalize(path: &str) -> String {
    let normalized: PathBuf = Path::new(path).components().collect();
    let text = normalized.to_string_lossy().into_owned();
    if text.is_empty() {
        path.to_string()
    } else {
        text
    }
}

/// Chemin absolu, `..` résolus lexicalement (comme `os.path.abspath`).
pub fn absolute(path: &str) -> PathBuf {
    let raw = Path::new(path);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        env::current_dir().unwrap_or_default().join(raw)
    };
    let mut result = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

/// Clé de comparaison : absolue, et insensible à la casse sous Windows.
pub fn normcase_abs(path: &str) -> String {
    let text = absolute(path).to_string_lossy().into_owned();
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text
    }
}

/// Deux chemins de dépôt désignent-ils le même dossier ?
pub fn same_path(a: &str, b: &str) -> bool {
    normcase_abs(a) == normcase_abs(b)
}

/// Dossier personnel de l'utilisateur.
pub fn home_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Dossier de configuration partagé avec l'application Python (~/.gitkrakit).
pub fn config_dir() -> PathBuf {
    home_dir().join(".gitkrakit")
}

/// Dernier segment d'un chemin (nom du dépôt affiché dans l'interface).
pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}
