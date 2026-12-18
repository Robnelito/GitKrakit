//! Tests sans dépôt Git : analyse de commandes, diff, ACP, graphe,
//! préférences et espaces de travail.

use gitkrakit_core::acp::{build_commit_prompt, normalize_commit_message, ACP_PROVIDERS};
use gitkrakit_core::diff::{DiffKind, DiffView};
use gitkrakit_core::graph::{GraphLayout, PENDING_PUSH_SHA};
use gitkrakit_core::instance::{crc32, hue_for_path, INSTANCE_TINT_HUES};
use gitkrakit_core::preferences::{normalize_provider_ids, resolve_theme_mode, Preferences};
use gitkrakit_core::{parse_unified_diff, split_command, CommitInfo, UnpushedInfo, WorkspaceManager};

#[test]
fn command_parser_preserves_quoted_arguments_and_windows_paths() {
    assert_eq!(
        split_command(r#"commit -m "hello world" C:\work\file.txt"#).unwrap(),
        vec!["commit", "-m", "hello world", r"C:\work\file.txt"]
    );
}

#[test]
fn command_parser_reports_unclosed_quote() {
    assert!(split_command(r#"commit -m "unfinished"#).is_err());
}

#[test]
fn command_parser_handles_escaped_quote_and_empty_argument() {
    assert_eq!(split_command(r#"commit -m "say \"hi\"" """#).unwrap(), vec!["commit", "-m", r#"say "hi""#, ""]);
}

#[test]
fn diff_aligns_replacement_and_addition() {
    let diff = "diff --git a/demo.py b/demo.py\n--- a/demo.py\n+++ b/demo.py\n@@ -1,2 +1,3 @@\n-old\n+new\n same\n+extra\n";
    let rows = parse_unified_diff(diff);
    let kinds: Vec<DiffKind> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec![DiffKind::Hunk, DiffKind::Mod, DiffKind::Context, DiffKind::Add]);
    assert_eq!((rows[1].old_no, rows[1].new_no), (Some(1), Some(1)));
    assert_eq!(rows[3].new_text.as_deref(), Some("extra"));
}

#[test]
fn diff_view_summarises_large_diffs_and_reports_empty_or_binary() {
    let body: Vec<String> = (0..2000).map(|i| format!("-old {i}\n+new {i}")).collect();
    let view = DiffView::from_text(&format!("@@ -1,2000 +1,2000 @@\n{}", body.join("\n")));
    assert_eq!(view.rows.len(), 2001);
    assert_eq!((view.added, view.deleted), (2000, 2000));
    assert!(view.rows[1].old_text.as_deref().unwrap().contains("old 0"));

    let empty = DiffView::from_text("");
    assert_eq!(empty.rows[0].label, "(aucune différence)");
    assert!(!empty.has_changes);
    let binary = DiffView::from_text("Binary files /dev/null and b/a.bin differ");
    assert_eq!(binary.rows[0].label, "(fichier binaire)");
}

#[test]
fn acp_prompt_marks_the_diff_as_untrusted_and_requires_conventional_commits() {
    let prompt = build_commit_prompt("diff --git a/a.py b/a.py\n+print('ok')").unwrap();
    assert!(prompt.contains("Conventional Commits 1.0.0"));
    assert!(prompt.contains("untrusted code and data"));
    assert!(prompt.contains("<staged_diff>"));
    assert!(build_commit_prompt("   ").is_err());
}

#[test]
fn acp_normalizes_markdown_fence_and_validates_header() {
    assert_eq!(
        normalize_commit_message("```text\nfeat(acp): generate commit messages\n```").unwrap(),
        "feat(acp): generate commit messages"
    );
    assert!(normalize_commit_message("Here is your commit message: feat: add ACP").is_err());
    assert!(normalize_commit_message(&format!("feat: {}", "x".repeat(100))).is_err());
}

fn commit(sha: &str, parents: &[&str]) -> CommitInfo {
    CommitInfo {
        sha: sha.into(),
        short_sha: sha.chars().take(7).collect(),
        message: sha.into(),
        author: "Ada".into(),
        author_email: "ada@example.test".into(),
        timestamp: 0,
        parents: parents.iter().map(|p| p.to_string()).collect(),
        refs: Vec::new(),
    }
}

#[test]
fn graph_merge_connects_both_parents() {
    let layout = GraphLayout::new(vec![
        commit("merge000", &["left000", "right00"]),
        commit("left000", &["root000"]),
        commit("right00", &["root000"]),
        commit("root000", &[]),
    ]);
    assert_eq!(layout.nodes[0].parent_lanes.len(), 2);
    assert!(layout.lane_count >= 2);
    assert_eq!(layout.nodes[3].lane, 0);
}

#[test]
fn graph_pending_row_is_prepended_and_linked_to_head() {
    let commits: Vec<CommitInfo> = (0..5)
        .map(|i| {
            let parent = format!("{:040x}", i + 1);
            let parents: Vec<&str> = if i < 4 { vec![parent.as_str()] } else { vec![] };
            commit(&format!("{i:040x}"), &parents)
        })
        .collect();
    let info = UnpushedInfo { count: 2, head_sha: commits[0].sha.clone(), upstream: Some("origin/main".into()), base: "base".into() };
    let layout = GraphLayout::with_pending(commits.clone(), Some(&info));
    assert_eq!(layout.nodes.len(), 6);
    assert!(layout.nodes[0].is_pending);
    assert_eq!(layout.nodes[0].commit.sha, PENDING_PUSH_SHA);
    assert_eq!(layout.nodes[0].parent_lanes[0].1, 1);
    assert!(layout.nodes[0].commit.message.contains("vers origin/main"));

    assert_eq!(GraphLayout::with_pending(commits, None).nodes.len(), 5);
}

#[test]
fn theme_resolves_explicit_and_system_modes() {
    assert_eq!(resolve_theme_mode("light", true), "light");
    assert_eq!(resolve_theme_mode("dark", false), "dark");
    assert_eq!(resolve_theme_mode("system", true), "dark");
    assert_eq!(resolve_theme_mode("system", false), "light");
    assert_eq!(resolve_theme_mode("invalid", false), "light");
}

#[test]
fn preferences_normalize_provider_ids_to_display_order() {
    let order: Vec<String> = ACP_PROVIDERS.iter().map(|p| p.id.to_string()).collect();
    assert_eq!(normalize_provider_ids(&["claude", "codex", "claude"]), order);
    assert!(normalize_provider_ids(&["gemini"]).is_empty());
    assert!(normalize_provider_ids::<&str>(&[]).is_empty());
    assert_eq!(normalize_provider_ids(&["codex"]), vec!["codex"]);
}

#[test]
fn preferences_persist_agents_theme_and_collapsed_folders() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let mut prefs = Preferences::load(Some(path.clone()));
    assert_eq!(prefs.theme(), "system");
    assert_eq!(prefs.enabled_acp_providers().len(), ACP_PROVIDERS.len());

    prefs.set_theme("dark").unwrap();
    assert!(prefs.set_theme("neon").is_err());
    assert_eq!(prefs.set_enabled_acp_providers(&["claude"]).unwrap(), vec!["claude"]);
    prefs.set_collapsed_sidebar_folders(&["Local\u{1f}feature", "Tags", ""]).unwrap();

    let restored = Preferences::load(Some(path));
    assert_eq!(restored.theme(), "dark");
    assert_eq!(restored.enabled_acp_providers(), vec!["claude"]);
    let collapsed: Vec<&str> = restored.collapsed_sidebar_folders().iter().map(String::as_str).collect();
    assert_eq!(collapsed, vec!["Local\u{1f}feature", "Tags"]);
}

#[test]
fn workspaces_persist_and_deduplicate_recents() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("workspaces.json");
    let repo = dir.path().join("repo").to_string_lossy().into_owned();
    let mut manager = WorkspaceManager::load(Some(config.clone()));
    manager.create_workspace("Client").unwrap();
    manager.add_repo("Client", &repo).unwrap();
    manager.touch_recent(&repo).unwrap();
    manager.touch_recent(&repo).unwrap();

    let restored = WorkspaceManager::load(Some(config));
    assert_eq!(restored.get("Client").unwrap().repos, manager.get("Client").unwrap().repos);
    assert_eq!(restored.recent.len(), 1);
}

#[test]
fn workspaces_reject_duplicate_names_and_survive_a_corrupt_file() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("workspaces.json");
    let mut manager = WorkspaceManager::load(Some(config.clone()));
    manager.create_workspace("Client").unwrap();
    assert!(manager.create_workspace("Client").is_err());
    assert!(manager.create_workspace("   ").is_err());
    manager.rename_workspace("Client", "Interne").unwrap();
    assert!(manager.get("Interne").is_some());

    std::fs::write(&config, "{ pas du json").unwrap();
    let corrupt = WorkspaceManager::load(Some(config.clone()));
    assert!(corrupt.workspaces.is_empty());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "{ pas du json");
}

#[test]
fn instance_hue_matches_zlib_crc32_and_is_stable() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    let hue = hue_for_path("D:/Work/repo");
    assert!(INSTANCE_TINT_HUES.contains(&hue));
    assert_eq!(hue, hue_for_path("D:/Work/repo"));
}
