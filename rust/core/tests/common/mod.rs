//! Outils partagés : dépôts Git temporaires pilotés par le binaire `git`.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git est requis pour les tests");
    assert!(
        output.status.success(),
        "git {:?} a échoué : {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim_end().to_string()
}

fn configure(dir: &Path) {
    git(dir, &["config", "user.name", "Test User"]);
    git(dir, &["config", "user.email", "test@example.test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "tag.gpgsign", "false"]);
    git(dir, &["config", "core.hooksPath", "/dev/null"]);
}

/// `git init` + identité locale.
pub fn init_repo(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    configure(dir);
    dir.to_path_buf()
}

pub fn init_bare(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "--bare"]);
    dir.to_path_buf()
}

pub fn clone(origin: &Path, dir: &Path, branch: &str) -> PathBuf {
    let parent = dir.parent().unwrap();
    git(
        parent,
        &["clone", "-q", "-b", branch, origin.to_str().unwrap(), dir.to_str().unwrap()],
    );
    configure(dir);
    dir.to_path_buf()
}

pub fn commit_file(dir: &Path, name: &str, content: &str, message: &str) {
    fs::write(dir.join(name), content).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", message]);
}

pub fn head_sha(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

pub fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}
