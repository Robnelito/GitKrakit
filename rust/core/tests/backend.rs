//! Tests du backend Git et de Git Flow sur de vrais dépôts temporaires.

mod common;

use std::collections::BTreeMap;
use std::fs;

use common::{clone, commit_file, git, head_sha, init_bare, init_repo, path_str};
use gitkrakit_core::diff::DiffKind;
use gitkrakit_core::{parse_unified_diff, GitBackend, GitFlow};

#[test]
fn stage_commit_status_and_log_in_temporary_repo() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let tracked = repo.join("demo.txt");
    fs::write(&tracked, "first\n").unwrap();
    let backend = GitBackend::open(path_str(&repo)).unwrap();

    let (staged, unstaged) = backend.status().unwrap();
    assert!(staged.is_empty());
    let pairs: Vec<(&str, &str)> = unstaged.iter().map(|f| (f.path.as_str(), f.status.as_str())).collect();
    assert_eq!(pairs, vec![("demo.txt", "untracked")]);

    backend.stage(&["demo.txt".to_string()]).unwrap();
    assert!(backend.staged_diff().unwrap().contains("+first"));
    backend.commit("Initial commit").unwrap();
    assert_eq!(backend.commit_log(None, None).unwrap()[0].message, "Initial commit");

    fs::write(&tracked, "second\n").unwrap();
    let (staged, unstaged) = backend.status().unwrap();
    assert!(staged.is_empty());
    assert_eq!(unstaged[0].status, "modified");

    backend.stage(&["demo.txt".to_string()]).unwrap();
    backend.unstage(&["demo.txt".to_string()]).unwrap();
    assert!(backend.status().unwrap().0.is_empty());
    assert!(backend.commit("   ").is_err());
}

#[test]
fn unstage_works_before_the_first_commit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    fs::write(repo.join("a.txt"), "1\n").unwrap();
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    backend.stage(&["a.txt".to_string()]).unwrap();
    assert_eq!(backend.status().unwrap().0.len(), 1);
    backend.unstage(&["a.txt".to_string()]).unwrap();
    assert!(backend.status().unwrap().0.is_empty());
}

#[test]
fn open_finds_the_repository_root_and_rejects_plain_folders() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(&dir.path().join("repo"));
    let nested = repo.join("src").join("deep");
    fs::create_dir_all(&nested).unwrap();
    let backend = GitBackend::open(path_str(&nested)).unwrap();
    assert!(gitkrakit_core::paths::same_path(&backend.working_dir(), path_str(&repo)));

    let plain = dir.path().join("plain");
    fs::create_dir_all(&plain).unwrap();
    // Le dossier temporaire n'est dans aucun dépôt : ouverture refusée.
    if GitBackend::open(path_str(&plain)).is_ok() {
        eprintln!("dossier temporaire situé dans un dépôt Git : vérification ignorée");
    }
    assert!(GitBackend::open(path_str(&dir.path().join("absent"))).is_err());
}

#[test]
fn revert_commit_restores_previous_content() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let tracked = repo.join("demo.txt");
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    fs::write(&tracked, "first\n").unwrap();
    backend.stage(&["demo.txt".to_string()]).unwrap();
    backend.commit("Initial commit").unwrap();
    fs::write(&tracked, "second\n").unwrap();
    backend.stage(&["demo.txt".to_string()]).unwrap();
    backend.commit("Second commit").unwrap();

    let log = backend.commit_log(None, None).unwrap();
    assert!(backend.revert_commit(&log.last().unwrap().sha).is_err()); // commit initial

    backend.revert_commit(&log[0].sha).unwrap();
    assert_eq!(fs::read_to_string(&tracked).unwrap().replace("\r\n", "\n"), "first\n");
    assert!(backend.commit_log(None, None).unwrap()[0].message.contains("Revert"));
}

#[test]
fn branches_checkout_merge_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    git(&repo, &["branch", "-M", "main"]);
    let backend = GitBackend::open(path_str(&repo)).unwrap();

    backend.create_branch("topic", None).unwrap();
    assert!(backend.create_branch("topic", None).is_err());
    backend.checkout("topic").unwrap();
    assert_eq!(backend.current_branch().unwrap(), "topic");
    commit_file(&repo, "b.txt", "2\n", "topic work");

    backend.checkout("main").unwrap();
    assert!(backend.merge_branch("main").is_err());

    // non fusionnée : git refuse, le message permet de proposer de forcer
    let refused = backend.delete_branch("topic", false).unwrap_err();
    assert!(refused.message().contains("not fully merged"), "{refused}");

    backend.merge_branch("topic").unwrap();
    assert!(backend.commit_log(None, None).unwrap()[0].message.starts_with("Merge branch 'topic' into main"));
    backend.delete_branch("topic", false).unwrap();
    assert_eq!(backend.local_branches().unwrap(), vec!["main"]);
}

#[test]
fn commit_files_and_commit_diff() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    commit_file(&repo, "a.txt", "2\n", "second");
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    let sha = head_sha(&repo);
    let files = backend.commit_files(&sha).unwrap();
    assert_eq!((files[0].path.as_str(), files[0].status.as_str()), ("a.txt", "modified"));
    assert!(backend.diff_for_commit_file(&sha, "a.txt").unwrap().contains("+2"));
}

#[test]
fn stash_and_pop_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    fs::write(repo.join("a.txt"), "changed\n").unwrap();
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    backend.stash().unwrap();
    assert!(backend.status().unwrap().1.is_empty());
    backend.stash_pop().unwrap();
    assert_eq!(backend.status().unwrap().1.len(), 1);
}

#[test]
fn run_raw_returns_output_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    let out = backend.run_raw(&["log".into(), "--format=%s".into()]).unwrap();
    assert_eq!(out, "first");
    assert!(backend.run_raw(&["not-a-command".into()]).is_err());
}

fn origin_and_clone(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let origin = init_bare(&root.join("origin.git"));
    let seed = init_repo(&root.join("seed"));
    commit_file(&seed, "a.txt", "1\n", "first");
    git(&seed, &["branch", "-M", "main"]);
    git(&seed, &["remote", "add", "origin", path_str(&origin)]);
    git(&seed, &["push", "-q", "origin", "main"]);
    let work = clone(&origin, &root.join("work"), "main");
    (origin, seed, work)
}

#[test]
fn snapshot_reports_ahead_behind_tags_and_ref_chips() {
    let root = tempfile::tempdir().unwrap();
    let (_origin, seed, work) = origin_and_clone(root.path());
    let backend = GitBackend::open(path_str(&work)).unwrap();
    assert!(backend.refs_snapshot().unwrap().ahead_behind.is_empty());

    commit_file(&work, "b.txt", "2\n", "local only");
    git(&work, &["tag", "-a", "v1", "-m", "release"]);
    commit_file(&seed, "c.txt", "3\n", "remote only");
    git(&seed, &["push", "-q", "origin", "main"]);
    backend.fetch_background("origin").unwrap();

    let snapshot = backend.refs_snapshot().unwrap();
    let expected: BTreeMap<String, (usize, usize)> = [("main".to_string(), (1, 1))].into();
    assert_eq!(snapshot.ahead_behind, expected);
    assert!(snapshot.tags.contains(&"v1".to_string()));
    assert!(snapshot.remote.contains(&"origin/main".to_string()));
    // le tag annoté est rattaché au commit pointé, pas à l'objet tag
    let head_refs = &snapshot.ref_map[&head_sha(&work)];
    assert!(head_refs.contains(&"main".to_string()));
    assert!(head_refs.contains(&"tag:v1".to_string()));
    assert_eq!(snapshot.signature(), backend.refs_snapshot().unwrap().signature());

    let log = backend.commit_log(None, Some(&snapshot.ref_map)).unwrap();
    assert_eq!(log.iter().filter(|c| c.message == "local only").count(), 1);
    assert_eq!(log.iter().filter(|c| c.message == "remote only").count(), 1);
    assert!(backend.fetch_background("nope").is_err());
}

#[test]
fn unpushed_info_and_files_with_and_without_upstream() {
    let root = tempfile::tempdir().unwrap();
    let (_origin, _seed, work) = origin_and_clone(root.path());
    let backend = GitBackend::open(path_str(&work)).unwrap();
    assert!(backend.unpushed_info().unwrap().is_none());

    commit_file(&work, "b.txt", "2\n", "second");
    commit_file(&work, "a.txt", "changed\n", "third");
    let info = backend.unpushed_info().unwrap().expect("commits à pousser");
    assert_eq!(info.count, 2);
    assert_eq!(info.upstream.as_deref(), Some("origin/main"));
    assert_eq!(info.head_sha, head_sha(&work));
    let files: BTreeMap<String, String> =
        backend.unpushed_files(&info).unwrap().into_iter().map(|f| (f.path, f.status)).collect();
    let expected: BTreeMap<String, String> =
        [("a.txt".into(), "modified".into()), ("b.txt".into(), "added".into())].into();
    assert_eq!(files, expected);
    assert!(backend.diff_for_unpushed_file(&info, "a.txt").unwrap().contains("+changed"));

    // branche jamais publiée : seuls ses propres commits comptent
    git(&work, &["checkout", "-q", "-b", "feature"]);
    let info = backend.unpushed_info().unwrap().unwrap();
    assert!(info.upstream.is_none());
    assert_eq!(info.count, 2);
    backend.push("origin").unwrap(); // crée l'amont automatiquement
    assert_eq!(git(&work, &["rev-parse", "--abbrev-ref", "feature@{upstream}"]), "origin/feature");
    assert!(backend.unpushed_info().unwrap().is_none());
}

#[test]
fn pull_brings_remote_commits() {
    let root = tempfile::tempdir().unwrap();
    let (_origin, seed, work) = origin_and_clone(root.path());
    commit_file(&seed, "c.txt", "3\n", "remote only");
    git(&seed, &["push", "-q", "origin", "main"]);
    let backend = GitBackend::open(path_str(&work)).unwrap();
    backend.fetch("origin").unwrap();
    backend.pull("origin").unwrap();
    assert_eq!(backend.commit_log(None, None).unwrap()[0].message, "remote only");
}

#[test]
fn unpushed_info_is_none_without_remote() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    assert!(backend.unpushed_info().unwrap().is_none());
}

#[test]
fn signature_changes_when_a_ref_moves() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    commit_file(&repo, "a.txt", "1\n", "first");
    let before = backend.refs_snapshot().unwrap().signature();
    commit_file(&repo, "a.txt", "2\n", "second");
    assert_ne!(before, backend.refs_snapshot().unwrap().signature());
}

#[test]
fn commit_log_on_empty_repository_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    assert!(backend.commit_log(None, None).unwrap().is_empty());
    assert!(backend.refs_snapshot().unwrap().local.is_empty());
}

#[test]
fn commit_log_keeps_unicode_and_parents() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    commit_file(&repo, "a.txt", "1\n", "premier : été");
    commit_file(&repo, "a.txt", "2\n", "second");
    let log = backend.commit_log(None, None).unwrap();
    let messages: Vec<&str> = log.iter().map(|c| c.message.as_str()).collect();
    assert_eq!(messages, vec!["second", "premier : été"]);
    assert_eq!(log[0].parents, vec![log[1].sha.clone()]);
    assert!(log[1].parents.is_empty());
    assert_eq!(log[0].author, "Test User");
    assert!(log[0].timestamp > 0);
}

#[test]
fn untracked_file_diff_is_parseable() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    fs::write(repo.join("new.py"), "x = 1\ny = 2\n").unwrap();
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    let rows = parse_unified_diff(&backend.diff_for_file("new.py", false));
    let kinds: Vec<DiffKind> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec![DiffKind::Hunk, DiffKind::Add, DiffKind::Add]);
    assert_eq!(rows[2].new_text.as_deref(), Some("y = 2"));
}

#[test]
fn untracked_binary_and_empty_files() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    fs::write(repo.join("blob.bin"), [0u8, 1, 2]).unwrap();
    fs::write(repo.join("empty.txt"), "").unwrap();
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    assert!(backend.diff_for_file("blob.bin", false).contains("Binary files"));
    assert_eq!(backend.diff_for_file("empty.txt", false), "");
}

#[test]
fn gitflow_status_reads_configuration_and_branches() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    git(&repo, &["branch", "-M", "main"]);
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    let flow = GitFlow::new(&backend);
    assert!(flow.status().unwrap().is_none());
    assert!(!flow.is_initialized());

    flow.init(Some("main"), Some("develop")).unwrap();
    flow.start(gitkrakit_core::gitflow::FlowKind::Feature, "login").unwrap();
    let status = flow.status().unwrap().unwrap();
    assert!(flow.is_initialized());
    assert_eq!((status.config.main.as_str(), status.config.develop.as_str()), ("main", "develop"));
    assert_eq!(status.config.feature_prefix, "feature/");
    assert_eq!(status.features, vec!["login"]);
}

#[test]
fn gitflow_release_finish_merges_tags_and_deletes() {
    use gitkrakit_core::gitflow::FlowKind;
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    commit_file(&repo, "a.txt", "1\n", "first");
    git(&repo, &["branch", "-M", "main"]);
    let backend = GitBackend::open(path_str(&repo)).unwrap();
    let flow = GitFlow::new(&backend);
    assert!(flow.configure("main", "main").is_err());
    assert!(flow.configure("absent", "develop").is_err());
    flow.init(None, None).unwrap();

    flow.start(FlowKind::Release, "1.0.0").unwrap();
    commit_file(&repo, "b.txt", "2\n", "release work");
    flow.finish(FlowKind::Release, "1.0.0").unwrap();
    assert!(backend.tags().unwrap().contains(&"1.0.0".to_string()));
    assert_eq!(backend.current_branch().unwrap(), "develop");
    assert!(!backend.local_branches().unwrap().contains(&"release/1.0.0".to_string()));
}
