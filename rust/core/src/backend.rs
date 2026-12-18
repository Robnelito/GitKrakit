//! Accès Git de GitKrakit. Toute opération passe par le binaire `git` :
//! l'interface et le rendu du graphe n'appellent jamais Git directement.
//!
//! Une instance = un dépôt ouvert. Les méthodes prennent `&self` et ne
//! gardent aucun état mutable hormis le fetch en arrière-plan : la
//! sérialisation des opérations est l'affaire de l'appelant (l'interface
//! n'en lance qu'une à la fois), et Git protège lui-même son index.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{GitError, GitResult};
use crate::paths;

/// Arbre vide de Git : base de comparaison quand rien n'a encore été poussé.
pub const EMPTY_TREE_SHA: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
pub const BACKGROUND_FETCH_TIMEOUT: Duration = Duration::from_secs(300);
const DEFAULT_LOG_COUNT: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author: String,
    pub author_email: String,
    /// Date du commit, en secondes Unix.
    pub timestamp: i64,
    pub parents: Vec<String>,
    /// Branches et tags (`tag:nom`) pointant sur ce commit.
    #[serde(default)]
    pub refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStatus {
    pub path: String,
    /// modified, added, deleted, untracked, renamed, copied, conflict, typechange
    pub status: String,
}

/// Commits de la branche courante que le prochain push enverra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnpushedInfo {
    pub count: usize,
    pub head_sha: String,
    /// `None` : branche pas encore publiée.
    pub upstream: Option<String>,
    /// Commit (ou arbre vide) servant de référence pour lister les fichiers.
    pub base: String,
}

/// Branches, tags et état de synchronisation lus en une seule commande.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefsSnapshot {
    pub local: Vec<String>,
    pub remote: Vec<String>,
    pub tags: Vec<String>,
    /// branche locale -> (en avance, en retard) sur son amont.
    pub ahead_behind: BTreeMap<String, (usize, usize)>,
    /// sha -> refs pointant dessus (branches locales, puis tags, puis distantes).
    pub ref_map: BTreeMap<String, Vec<String>>,
}

impl RefsSnapshot {
    /// Empreinte comparable : change dès qu'une ref bouge ou apparaît.
    pub fn signature(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Résultat brut d'une commande git.
struct Output {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

impl Output {
    fn success(&self) -> bool {
        self.status.success()
    }
}

pub struct GitBackend {
    workdir: PathBuf,
    background: Arc<Mutex<Option<Child>>>,
}

fn git_executable() -> String {
    std::env::var("GITKRAKIT_GIT").unwrap_or_else(|_| "git".to_string())
}

fn new_command(dir: &Path) -> Command {
    let mut command = Command::new(git_executable());
    command
        .arg("-c")
        .arg("core.quotepath=off")
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn strip_trailing_newline(mut text: String) -> String {
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    text
}

fn describe<I, S>(args: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let parts: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_string_lossy().into_owned())
        .collect();
    format!("git {}", parts.join(" "))
}

impl Output {
    fn into_error(self, command: &str) -> GitError {
        let detail = if self.stderr.trim().is_empty() { self.stdout.trim() } else { self.stderr.trim() };
        let code = self
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".to_string());
        if detail.is_empty() {
            GitError::new(format!("`{command}` a échoué (code {code})"))
        } else {
            GitError::new(format!("`{command}` a échoué (code {code}) : {detail}"))
        }
    }
}

fn status_label(code: &str) -> String {
    match code {
        "M" => "modified",
        "A" => "added",
        "D" => "deleted",
        "R" => "renamed",
        "C" => "copied",
        "U" => "conflict",
        "T" => "typechange",
        other => other,
    }
    .to_string()
}

/// `[ahead 2, behind 1]` -> (2, 1). `None` si le format n'est pas reconnu ;
/// (0, 0) pour un amont disparu (`[gone]`).
pub fn parse_track(track: &str) -> Option<(usize, usize)> {
    if track.contains("gone") {
        return Some((0, 0));
    }
    let number_after = |word: &str| -> Option<usize> {
        let start = track.find(word)? + word.len();
        let digits: String = track[start..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse().ok()
    };
    let ahead = number_after("ahead");
    let behind = number_after("behind");
    if ahead.is_none() && behind.is_none() {
        return None;
    }
    Some((ahead.unwrap_or(0), behind.unwrap_or(0)))
}

/// Sortie de `git show/diff --name-status` -> fichiers.
pub fn parse_name_status(output: &str) -> Vec<FileStatus> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let code: String = parts[0].chars().take(1).collect(); // "R100" -> "R"
            let path = parts.last().copied().unwrap_or_default().to_string();
            FileStatus { path, status: status_label(&code) }
        })
        .collect()
}

/// Sortie de `git status --porcelain` -> (indexés, non indexés).
pub fn parse_porcelain(output: &str) -> (Vec<FileStatus>, Vec<FileStatus>) {
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    for line in output.lines() {
        let chars: Vec<char> = line.chars().collect();
        if chars.len() < 4 {
            continue;
        }
        let (x, y) = (chars[0], chars[1]);
        let rest: String = chars[3..].iter().collect();
        // renommage : "R  ancien -> nouveau" — on garde le nouveau chemin
        let path = rest
            .rsplit_once(" -> ")
            .map(|(_, new)| new)
            .unwrap_or(&rest)
            .trim()
            .trim_matches('"')
            .to_string();
        if x == '?' || y == '?' {
            unstaged.push(FileStatus { path, status: "untracked".into() });
            continue;
        }
        if x != ' ' {
            staged.push(FileStatus { path: path.clone(), status: status_label(&x.to_string()) });
        }
        if y != ' ' {
            unstaged.push(FileStatus { path, status: status_label(&y.to_string()) });
        }
    }
    (staged, unstaged)
}

impl GitBackend {
    /// Ouvre le dépôt contenant `repo_path` (en remontant les dossiers parents).
    pub fn open(repo_path: &str) -> GitResult<Self> {
        let invalid = || GitError::new(format!("'{repo_path}' n'est pas un dépôt Git valide."));
        let path = Path::new(repo_path);
        if !path.is_dir() {
            return Err(invalid());
        }
        let output = new_command(path)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|err| GitError::new(format!("Git est introuvable : {err}")))?;
        if !output.status.success() {
            return Err(invalid());
        }
        let top = strip_trailing_newline(String::from_utf8_lossy(&output.stdout).into_owned());
        if top.trim().is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            workdir: PathBuf::from(paths::normalize(top.trim())),
            background: Arc::new(Mutex::new(None)),
        })
    }

    pub fn working_dir(&self) -> String {
        self.workdir.to_string_lossy().into_owned()
    }

    // ------------------------------------------------------------------
    // Exécution
    // ------------------------------------------------------------------
    fn exec<I, S>(&self, args: I, c_locale: bool) -> GitResult<Output>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let mut command = new_command(&self.workdir);
        command.args(args.clone());
        if c_locale {
            command.env("LC_ALL", "C").env("LANGUAGE", "C");
        }
        let output = command
            .output()
            .map_err(|err| GitError::new(format!("Impossible de lancer {} : {err}", describe(args))))?;
        Ok(Output {
            status: output.status,
            stdout: strip_trailing_newline(String::from_utf8_lossy(&output.stdout).into_owned()),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    /// Lance git et retourne stdout, ou une erreur décrivant l'échec.
    fn git<I, S>(&self, args: I) -> GitResult<String>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let output = self.exec(args.clone(), false)?;
        if output.success() {
            Ok(output.stdout)
        } else {
            Err(output.into_error(&describe(args)))
        }
    }

    /// Variante en locale C : pour les sorties que l'on analyse.
    fn git_c<I, S>(&self, args: I) -> GitResult<String>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let output = self.exec(args.clone(), true)?;
        if output.success() {
            Ok(output.stdout)
        } else {
            Err(output.into_error(&describe(args)))
        }
    }

    /// Vrai si la commande réussit (sortie ignorée).
    fn git_ok<I, S>(&self, args: I) -> bool
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        self.exec(args, true).map(|o| o.success()).unwrap_or(false)
    }

    fn with_context(prefix: impl AsRef<str>) -> impl FnOnce(GitError) -> GitError {
        let prefix = prefix.as_ref().to_string();
        move |err| GitError::new(format!("{prefix}: {err}"))
    }

    // ------------------------------------------------------------------
    // Infos générales
    // ------------------------------------------------------------------
    /// Nom de la branche courante, ou `(detached @ abc1234)`.
    pub fn current_branch(&self) -> GitResult<String> {
        if let Ok(name) = self.git_c(["symbolic-ref", "--short", "-q", "HEAD"]) {
            if !name.trim().is_empty() {
                return Ok(name.trim().to_string());
            }
        }
        let sha = self.git_c(["rev-parse", "--short=7", "HEAD"])?;
        Ok(format!("(detached @ {})", sha.trim()))
    }

    /// Branche courante, ou `None` si HEAD est détaché.
    fn active_branch(&self) -> Option<String> {
        self.git_c(["symbolic-ref", "--short", "-q", "HEAD"])
            .ok()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
    }

    fn head_is_valid(&self) -> bool {
        self.git_ok(["rev-parse", "--verify", "-q", "HEAD"])
    }

    fn remotes(&self) -> Vec<String> {
        self.git_c(["remote"])
            .map(|out| out.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
            .unwrap_or_default()
    }

    // ------------------------------------------------------------------
    // Branches / tags
    // ------------------------------------------------------------------
    fn refs_under(&self, namespace: &str) -> GitResult<Vec<String>> {
        let prefix = format!("{namespace}/");
        let output = self.git_c(["for-each-ref", "--format=%(refname)", namespace])?;
        Ok(output
            .lines()
            .filter_map(|line| line.strip_prefix(&prefix))
            .map(String::from)
            .collect())
    }

    pub fn local_branches(&self) -> GitResult<Vec<String>> {
        self.refs_under("refs/heads")
    }

    pub fn remote_branches(&self) -> GitResult<Vec<String>> {
        self.refs_under("refs/remotes")
    }

    pub fn tags(&self) -> GitResult<Vec<String>> {
        self.refs_under("refs/tags")
    }

    /// Branches, tags, refs par commit et ahead/behind en UN seul processus
    /// `git for-each-ref`. Aucun accès réseau : compare l'état local au
    /// dernier fetch connu.
    pub fn refs_snapshot(&self) -> GitResult<RefsSnapshot> {
        let format = "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(upstream:track)";
        let output = self
            .git_c(["for-each-ref", format, "refs/heads", "refs/remotes", "refs/tags"])
            .map_err(Self::with_context("Impossible de lire les références"))?;

        let mut snap = RefsSnapshot::default();
        let mut heads: Vec<(String, String)> = Vec::new();
        let mut tags: Vec<(String, String)> = Vec::new();
        let mut remotes: Vec<(String, String)> = Vec::new();
        for line in output.lines() {
            let fields: Vec<&str> = line.split('\0').collect();
            if fields.len() < 4 {
                continue;
            }
            let (refname, sha, peeled, track) = (fields[0], fields[1], fields[2], fields[3]);
            let target = if peeled.is_empty() { sha } else { peeled }; // tag annoté : le commit pointé
            if let Some(name) = refname.strip_prefix("refs/heads/") {
                snap.local.push(name.to_string());
                heads.push((sha.to_string(), name.to_string()));
                if !track.is_empty() {
                    let counts = parse_track(track).or_else(|| self.ahead_behind_slow(name));
                    if let Some(counts) = counts {
                        if counts != (0, 0) {
                            snap.ahead_behind.insert(name.to_string(), counts);
                        }
                    }
                }
            } else if let Some(name) = refname.strip_prefix("refs/remotes/") {
                snap.remote.push(name.to_string());
                remotes.push((sha.to_string(), name.to_string()));
            } else if let Some(name) = refname.strip_prefix("refs/tags/") {
                snap.tags.push(name.to_string());
                tags.push((target.to_string(), format!("tag:{name}")));
            }
        }
        for group in [heads, tags, remotes] {
            for (sha, name) in group {
                snap.ref_map.entry(sha).or_default().push(name);
            }
        }
        Ok(snap)
    }

    fn ahead_behind_slow(&self, branch: &str) -> Option<(usize, usize)> {
        let upstream = self
            .git_c(["rev-parse", "--abbrev-ref", format!("{branch}@{{upstream}}").as_str()])
            .ok()?;
        let upstream = upstream.trim();
        let count = |range: String| -> Option<usize> {
            self.git_c(["rev-list", "--count", range.as_str()]).ok()?.trim().parse().ok()
        };
        Some((count(format!("{upstream}..{branch}"))?, count(format!("{branch}..{upstream}"))?))
    }

    pub fn create_branch(&self, name: &str, start_point: Option<&str>) -> GitResult<()> {
        let start = start_point.unwrap_or("HEAD");
        self.git(["branch", name, start])
            .map(|_| ())
            .map_err(Self::with_context(format!("Impossible de créer la branche '{name}'")))
    }

    pub fn checkout(&self, branch_name: &str) -> GitResult<()> {
        self.git(["checkout", branch_name])
            .map(|_| ())
            .map_err(Self::with_context(format!("Échec du checkout '{branch_name}'")))
    }

    /// Fusionne `source` dans la branche courante.
    pub fn merge_branch(&self, source: &str) -> GitResult<String> {
        let target = self
            .active_branch()
            .ok_or_else(|| GitError::new("Impossible de fusionner : HEAD est détaché."))?;
        if source == target {
            return Err(GitError::new("Impossible de fusionner une branche dans elle-même."));
        }
        let message = format!("Merge branch '{source}' into {target}");
        self.git(["merge", "--no-ff", "-m", message.as_str(), source]).map_err(|err| {
            GitError::new(format!(
                "Conflit ou échec du merge de '{source}' dans '{target}': {err}\n\
                 Résous les conflits puis commit avant de recommencer."
            ))
        })?;
        Ok(format!("'{source}' fusionnée dans '{target}'"))
    }

    /// Crée un commit annulant `sha` (un merge est annulé par rapport à son 1er parent).
    pub fn revert_commit(&self, sha: &str) -> GitResult<String> {
        let short: String = sha.chars().take(7).collect();
        let parents = self
            .git_c(["rev-list", "--parents", "-n", "1", format!("{sha}^{{commit}}").as_str()])
            .map_err(|err| GitError::new(format!("Commit introuvable '{sha}': {err}")))?;
        let parent_count = parents.split_whitespace().count().saturating_sub(1);
        if parent_count == 0 {
            return Err(GitError::new("Impossible de revert le commit initial du dépôt."));
        }
        let mut args = vec!["revert", "--no-edit"];
        if parent_count > 1 {
            args.extend(["-m", "1"]);
        }
        args.push(sha);
        self.git(args).map_err(|err| {
            GitError::new(format!(
                "Conflit ou échec du revert de '{short}': {err}\n\
                 Résous les conflits puis commit, ou annule avec « git revert --abort »."
            ))
        })?;
        Ok(format!("Commit '{short}' revert"))
    }

    /// Supprime une branche locale. Sans `force`, git refuse une branche non
    /// fusionnée : le message contient alors « not fully merged ».
    pub fn delete_branch(&self, branch_name: &str, force: bool) -> GitResult<()> {
        let flag = if force { "-D" } else { "-d" };
        self.git_c(["branch", flag, branch_name])
            .map(|_| ())
            .map_err(Self::with_context(format!("Impossible de supprimer la branche '{branch_name}'")))
    }

    // ------------------------------------------------------------------
    // Historique (pour le graphe)
    // ------------------------------------------------------------------
    /// Commits en ordre topologique (parent après enfant), avec les refs qui
    /// pointent dessus. Un seul processus `git log`.
    pub fn commit_log(
        &self,
        max_count: Option<usize>,
        ref_map: Option<&BTreeMap<String, Vec<String>>>,
    ) -> GitResult<Vec<CommitInfo>> {
        let owned;
        let ref_map = match ref_map {
            Some(map) => map,
            None => {
                owned = self.refs_snapshot()?.ref_map;
                &owned
            }
        };
        let max = format!("--max-count={}", max_count.unwrap_or(DEFAULT_LOG_COUNT));
        let output = match self.git(["log", "--all", "--topo-order", max.as_str(), "--format=%H%x00%P%x00%an%x00%ae%x00%ct%x00%s%x1e"]) {
            Ok(out) => out,
            Err(_) => return Ok(Vec::new()), // dépôt sans commit
        };

        let mut commits = Vec::new();
        for record in output.split('\x1e') {
            let record = record.trim_matches('\n');
            if record.is_empty() {
                continue;
            }
            let fields: Vec<&str> = record.split('\0').collect();
            if fields.len() < 6 {
                continue;
            }
            let sha = fields[0].to_string();
            commits.push(CommitInfo {
                short_sha: sha.chars().take(7).collect(),
                message: fields[5].trim().to_string(),
                author: fields[2].to_string(),
                author_email: fields[3].to_string(),
                timestamp: fields[4].trim().parse().unwrap_or(0),
                parents: fields[1].split_whitespace().map(String::from).collect(),
                refs: ref_map.get(&sha).cloned().unwrap_or_default(),
                sha,
            });
        }
        Ok(commits)
    }

    // ------------------------------------------------------------------
    // Staging / status
    // ------------------------------------------------------------------
    /// (indexés, non indexés), via `git status --porcelain`.
    pub fn status(&self) -> GitResult<(Vec<FileStatus>, Vec<FileStatus>)> {
        let output = self
            .git(["status", "--porcelain"])
            .map_err(Self::with_context("Échec du status"))?;
        Ok(parse_porcelain(&output))
    }

    /// Indexe les chemins donnés, y compris les fichiers supprimés.
    pub fn stage(&self, paths: &[String]) -> GitResult<()> {
        let mut args: Vec<&str> = vec!["add", "-A", "--"];
        args.extend(paths.iter().map(String::as_str));
        self.git(args).map(|_| ()).map_err(Self::with_context("Échec de l'indexation"))
    }

    pub fn unstage(&self, paths: &[String]) -> GitResult<()> {
        let mut args: Vec<&str> = if self.head_is_valid() {
            vec!["reset", "-q", "HEAD", "--"]
        } else {
            vec!["rm", "--cached", "-q", "--"] // dépôt sans commit : pas de HEAD
        };
        args.extend(paths.iter().map(String::as_str));
        self.git(args).map(|_| ()).map_err(Self::with_context("Échec de la désindexation"))
    }

    /// Fichiers modifiés par un commit (panneau de détails).
    pub fn commit_files(&self, sha: &str) -> GitResult<Vec<FileStatus>> {
        let short: String = sha.chars().take(7).collect();
        let output = self
            .git(["show", "--name-status", "--format=", sha])
            .map_err(Self::with_context(format!("Impossible de lire le commit {short}")))?;
        Ok(parse_name_status(&output))
    }

    // ------------------------------------------------------------------
    // Commits à pousser
    // ------------------------------------------------------------------
    /// Commits de la branche courante absents de son amont (ou, sans amont,
    /// de tous les remotes). `None` s'il n'y a rien à pousser.
    pub fn unpushed_info(&self) -> GitResult<Option<UnpushedInfo>> {
        if self.remotes().is_empty() {
            return Ok(None);
        }
        if self.active_branch().is_none() {
            return Ok(None); // HEAD détaché
        }
        let head_sha = match self.git_c(["rev-parse", "--verify", "-q", "HEAD"]) {
            Ok(sha) if !sha.trim().is_empty() => sha.trim().to_string(),
            _ => return Ok(None), // dépôt sans commit
        };

        let mut upstream_name = None;
        let mut exclude = vec!["--remotes".to_string()];
        if let Ok(full) = self.git_c(["rev-parse", "--symbolic-full-name", "@{upstream}"]) {
            let full = full.trim().to_string();
            if !full.is_empty() && self.git_ok(["rev-parse", "--verify", "-q", full.as_str()]) {
                upstream_name = full.strip_prefix("refs/remotes/").map(String::from).or(Some(full.clone()));
                exclude = vec![full];
            }
        }

        let mut args = vec!["rev-list".to_string(), "--boundary".to_string(), head_sha.clone(), "--not".to_string()];
        args.extend(exclude);
        let output = match self.git_c(&args) {
            Ok(out) => out,
            Err(_) => return Ok(None),
        };

        let mut count = 0;
        let mut boundaries = Vec::new();
        for line in output.lines().map(str::trim).filter(|l| !l.is_empty()) {
            match line.strip_prefix('-') {
                Some(boundary) => boundaries.push(boundary.to_string()),
                None => count += 1,
            }
        }
        if count == 0 {
            return Ok(None);
        }

        let base = match boundaries.len() {
            0 => EMPTY_TREE_SHA.to_string(),
            1 => boundaries[0].clone(),
            _ => {
                let mut args = vec!["merge-base".to_string(), "--octopus".to_string()];
                args.extend(boundaries.iter().cloned());
                self.git_c(&args)
                    .ok()
                    .map(|out| out.trim().to_string())
                    .filter(|sha| !sha.is_empty())
                    .unwrap_or_else(|| boundaries[0].clone())
            }
        };
        Ok(Some(UnpushedInfo { count, head_sha, upstream: upstream_name, base }))
    }

    /// Fichiers que le prochain push enverra (somme des commits non poussés).
    pub fn unpushed_files(&self, info: &UnpushedInfo) -> GitResult<Vec<FileStatus>> {
        let output = self
            .git(["diff", "--name-status", info.base.as_str(), info.head_sha.as_str()])
            .map_err(Self::with_context("Impossible de lister les fichiers à pousser"))?;
        Ok(parse_name_status(&output))
    }

    /// Diff cumulé d'un fichier sur l'ensemble des commits à pousser.
    pub fn diff_for_unpushed_file(&self, info: &UnpushedInfo, path: &str) -> GitResult<String> {
        self.git(["diff", info.base.as_str(), info.head_sha.as_str(), "--", path])
            .map_err(Self::with_context(format!("Diff indisponible pour {path}")))
    }

    pub fn stash(&self) -> GitResult<String> {
        let out = self.git(["stash", "push"]).map_err(Self::with_context("Échec du stash"))?;
        Ok(if out.trim().is_empty() { "Stash OK".to_string() } else { out })
    }

    pub fn stash_pop(&self) -> GitResult<String> {
        self.git(["stash", "pop"]).map_err(Self::with_context("Échec du stash pop"))
    }

    /// Diff d'un fichier du répertoire de travail. Pour un fichier non suivi,
    /// synthétise un vrai diff unifié où tout le contenu est en ajout.
    pub fn diff_for_file(&self, path: &str, staged: bool) -> String {
        let result = if staged {
            self.git(["diff", "--cached", "--", path])
        } else {
            self.git(["diff", "--", path])
        };
        let diff = match result {
            Ok(diff) => diff,
            Err(err) => return format!("(diff indisponible: {err})"),
        };
        if !diff.is_empty() {
            return diff;
        }

        let full_path = self.workdir.join(path);
        if staged || !full_path.is_file() {
            return diff;
        }
        match self.git(["ls-files", "--others", "--exclude-standard", "--", path]) {
            Ok(untracked) if !untracked.trim().is_empty() => {}
            _ => return diff,
        }
        let raw = match fs::read(&full_path) {
            Ok(raw) => raw,
            Err(_) => return String::new(),
        };
        if raw.iter().take(8192).any(|&b| b == 0) {
            return format!("Binary files /dev/null and b/{path} differ");
        }
        let text = String::from_utf8_lossy(&raw);
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            return String::new();
        }
        let body: Vec<String> = lines.iter().map(|line| format!("+{line}")).collect();
        format!(
            "--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{}",
            lines.len(),
            body.join("\n")
        )
    }

    /// Diff d'un fichier tel que modifié par un commit donné.
    pub fn diff_for_commit_file(&self, sha: &str, path: &str) -> GitResult<String> {
        self.git(["show", "--format=", sha, "--", path])
            .map_err(Self::with_context(format!("Diff indisponible pour {path}")))
    }

    pub fn commit(&self, message: &str) -> GitResult<()> {
        if message.trim().is_empty() {
            return Err(GitError::new("Le message de commit ne peut pas être vide."));
        }
        self.git(["commit", "--cleanup=verbatim", "-m", message])
            .map(|_| ())
            .map_err(Self::with_context("Échec du commit"))
    }

    /// Patch indexé complet, envoyé à l'agent ACP.
    pub fn staged_diff(&self) -> GitResult<String> {
        self.git(["diff", "--cached", "--no-ext-diff", "--unified=3"])
            .map_err(Self::with_context("Impossible de lire le diff indexé"))
    }

    // ------------------------------------------------------------------
    // Remote : fetch / pull / push
    // ------------------------------------------------------------------
    fn require_remote(&self, remote_name: &str) -> GitResult<()> {
        if self.remotes().iter().any(|r| r == remote_name) {
            Ok(())
        } else {
            Err(GitError::new(format!("Remote introuvable : '{remote_name}'.")))
        }
    }

    pub fn fetch(&self, remote_name: &str) -> GitResult<String> {
        self.require_remote(remote_name).map_err(Self::with_context("Échec du fetch"))?;
        let output = self.exec(["fetch", remote_name], true)?;
        if !output.success() {
            return Err(GitError::new(format!(
                "Échec du fetch: {}",
                output.into_error(&format!("git fetch {remote_name}"))
            )));
        }
        let updated = output.stderr.lines().filter(|l| l.contains("->")).count();
        Ok(format!("Fetch OK ({updated} ref(s) mise(s) à jour)"))
    }

    /// Fetch lancé comme processus indépendant, interruptible par
    /// [`cancel_background_fetch`](Self::cancel_background_fetch).
    pub fn fetch_background(&self, remote_name: &str) -> GitResult<String> {
        self.require_remote(remote_name)?;
        let mut command = new_command(&self.workdir);
        command
            .args(["fetch", remote_name])
            .env("LC_ALL", "C")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|err| GitError::new(format!("Échec du fetch: {err}")))?;
        let mut stderr = child.stderr.take();
        let reader = thread::spawn(move || {
            let mut buffer = Vec::new();
            if let Some(stream) = stderr.as_mut() {
                let _ = stream.read_to_end(&mut buffer);
            }
            String::from_utf8_lossy(&buffer).into_owned()
        });
        *self.background.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

        let started = Instant::now();
        let status = loop {
            {
                let mut guard = self.background.lock().unwrap_or_else(|e| e.into_inner());
                let Some(child) = guard.as_mut() else {
                    return Err(GitError::new("Échec du fetch: interrompu."));
                };
                match child.try_wait() {
                    Ok(Some(status)) => {
                        *guard = None;
                        break status;
                    }
                    Ok(None) => {
                        if started.elapsed() > BACKGROUND_FETCH_TIMEOUT {
                            let _ = child.kill();
                            let _ = child.wait();
                            *guard = None;
                            return Err(GitError::new("Échec du fetch: délai dépassé."));
                        }
                    }
                    Err(err) => {
                        *guard = None;
                        return Err(GitError::new(format!("Échec du fetch: {err}")));
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        };
        let text = reader.join().unwrap_or_default();
        if !status.success() {
            let detail = text.trim();
            let detail = if detail.is_empty() {
                status.code().map(|c| c.to_string()).unwrap_or_default()
            } else {
                detail.to_string()
            };
            return Err(GitError::new(format!("Échec du fetch: {detail}")));
        }
        let updated = text.lines().filter(|l| l.contains("->")).count();
        Ok(format!("Fetch OK ({updated} ref(s) mise(s) à jour)"))
    }

    /// Interrompt le fetch en arrière-plan (fermeture de l'application).
    pub fn cancel_background_fetch(&self) {
        if let Some(child) = self.background.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = child.kill();
        }
    }

    pub fn pull(&self, remote_name: &str) -> GitResult<String> {
        self.require_remote(remote_name).map_err(Self::with_context("Échec du pull"))?;
        self.git(["pull", remote_name]).map_err(Self::with_context("Échec du pull"))?;
        Ok("Pull OK".to_string())
    }

    /// Vrai si la branche courante n'a pas de branche amont configurée.
    fn needs_upstream(&self) -> Option<String> {
        let branch = self.active_branch()?; // HEAD détaché : push simple
        let configured = self.git_ok(["config", "--get", format!("branch.{branch}.merge").as_str()]);
        (!configured).then_some(branch)
    }

    pub fn push(&self, remote_name: &str) -> GitResult<String> {
        self.require_remote(remote_name).map_err(Self::with_context("Échec du push"))?;
        let output = match self.needs_upstream() {
            // branche jamais publiée : on la crée sur le remote et on lie l'amont
            Some(branch) => {
                let refspec = format!("{branch}:{branch}");
                self.exec(["push", "--porcelain", "--set-upstream", remote_name, refspec.as_str()], true)?
            }
            None => self.exec(["push", "--porcelain", remote_name], true)?,
        };
        if !output.success() {
            let rejected: Vec<String> = output
                .stdout
                .lines()
                .filter(|line| line.starts_with('!'))
                .map(|line| line.split('\t').last().unwrap_or(line).trim().to_string())
                .collect();
            if !rejected.is_empty() {
                return Err(GitError::new(format!("Échec du push: {}", rejected.join("; "))));
            }
            let detail = output.into_error(&format!("git push {remote_name}"));
            return Err(GitError::new(format!("Échec du push: {detail}")));
        }
        let refs = output
            .stdout
            .lines()
            .filter(|line| line.contains('\t') && !line.starts_with("To "))
            .count();
        Ok(format!("Push OK ({refs} ref(s))"))
    }

    /// Exécute une sous-commande git brute (mini-terminal intégré). Aucun
    /// éditeur n'est ouvert : une commande qui en attend un échoue.
    pub fn run_raw(&self, args: &[String]) -> GitResult<String> {
        let mut command = new_command(&self.workdir);
        command.args(args).env("GIT_EDITOR", "true").env("GIT_SEQUENCE_EDITOR", "true");
        let output = command
            .output()
            .map_err(|err| GitError::new(format!("Impossible de lancer git : {err}")))?;
        let stdout = strip_trailing_newline(String::from_utf8_lossy(&output.stdout).into_owned());
        let stderr = String::from_utf8_lossy(&output.stderr).trim_end().to_string();
        if output.status.success() {
            Ok(if stdout.is_empty() { stderr } else { stdout })
        } else {
            let detail = if stderr.is_empty() { stdout } else { stderr };
            Err(GitError::new(format!(
                "{} (code {})",
                if detail.is_empty() { describe(args) } else { detail },
                output.status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into())
            )))
        }
    }

    // ------------------------------------------------------------------
    // Configuration (utilisée par Git Flow)
    // ------------------------------------------------------------------
    pub(crate) fn config_get(&self, key: &str) -> Option<String> {
        self.git_c(["config", "--get", key]).ok().map(|v| v.trim().to_string())
    }

    pub(crate) fn config_get_regexp(&self, pattern: &str) -> Vec<(String, String)> {
        // code de sortie 1 : aucune clé correspondante
        self.git_c(["config", "--get-regexp", pattern])
            .map(|out| {
                out.lines()
                    .filter_map(|line| {
                        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                        (!key.is_empty()).then(|| (key.to_lowercase(), value.trim().to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn config_set(&self, key: &str, value: &str) -> GitResult<()> {
        self.git(["config", key, value]).map(|_| ())
    }

    pub(crate) fn is_valid_branch_name(&self, name: &str) -> bool {
        self.git_ok(["check-ref-format", "--branch", name])
    }

    pub(crate) fn has_commits(&self) -> bool {
        self.head_is_valid()
    }

    pub(crate) fn raw(&self, args: &[&str]) -> GitResult<String> {
        self.git(args)
    }
}

impl Drop for GitBackend {
    fn drop(&mut self) {
        self.cancel_background_fetch();
    }
}
