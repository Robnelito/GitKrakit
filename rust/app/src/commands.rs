//! Commandes appelées par l'interface. Les opérations Git tournent hors du
//! thread de l'interface ; les erreurs remontent sous forme de message
//! prêt à afficher.

use std::collections::BTreeMap;
use std::sync::Arc;

use gitkrakit_core::acp::{self, AcpProvider, ACP_PROVIDERS};
use gitkrakit_core::diff::DiffView;
use gitkrakit_core::gitflow::{FlowKind, GitFlowConfig, GitFlowStatus};
use gitkrakit_core::graph::{GraphLayout, PENDING_PUSH_SHA};
use gitkrakit_core::{instance, FileStatus, GitBackend, GitFlow, UnpushedInfo, WorkspaceManager};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_updater::UpdaterExt;

use crate::state::{AppState, OpGuard, Startup};

type CmdResult<T> = Result<T, String>;

const REMOTE: &str = "origin";

fn err(e: impl ToString) -> String {
    e.to_string()
}

/// Exécute `f` sur un thread bloquant, en comptant l'opération.
async fn run_op<T, F>(app: AppHandle, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> CmdResult<T> + Send + 'static,
{
    let guard = OpGuard::new(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let state = app.state::<AppState>();
        f(&state)
    })
    .await
    .map_err(err)?
}

/// Comme [`run_op`], avec le dépôt ouvert.
async fn with_backend<T, F>(app: AppHandle, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&GitBackend) -> CmdResult<T> + Send + 'static,
{
    run_op(app, move |state| {
        let backend = state.backend()?;
        f(&backend)
    })
    .await
}

// ----------------------------------------------------------------------
// Application
// ----------------------------------------------------------------------
#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    startup: Startup,
    providers: Vec<AcpProvider>,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: gitkrakit_core::VERSION,
        startup: state.startup.clone(),
        providers: ACP_PROVIDERS.to_vec(),
    }
}

#[tauri::command]
pub fn set_title(window: WebviewWindow, title: String) -> CmdResult<()> {
    window.set_title(&title).map_err(err)
}

#[tauri::command]
pub fn quit(window: WebviewWindow) -> CmdResult<()> {
    window.close().map_err(err)
}

#[tauri::command]
pub async fn pick_directory(app: AppHandle) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|path| path.into_path().ok())
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(err)
}

/// Lance un second processus GitKrakit sur `path`, teinté selon le dépôt.
#[tauri::command]
pub fn open_new_instance(path: String) -> CmdResult<()> {
    let exe = std::env::current_exe().map_err(err)?;
    std::process::Command::new(exe)
        .arg("--tint-hue")
        .arg(instance::hue_for_path(&path).to_string())
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(err)
}

// ----------------------------------------------------------------------
// Dépôt
// ----------------------------------------------------------------------
#[derive(Serialize)]
pub struct OpenResult {
    path: String,
    workspaces: WorkspaceManager,
    /// Échec non bloquant de l'enregistrement des récents.
    warning: Option<String>,
}

#[tauri::command]
pub async fn open_repo(app: AppHandle, path: String) -> CmdResult<OpenResult> {
    run_op(app, move |state| {
        let backend = GitBackend::open(&path).map_err(err)?;
        let active = backend.working_dir();
        state.set_backend(backend);
        let mut workspaces = state.workspaces();
        let warning = workspaces.touch_recent(&active).err().map(err);
        Ok(OpenResult { path: active, workspaces: workspaces.clone(), warning })
    })
    .await
}

#[derive(Serialize)]
pub struct RefsPayload {
    local: Vec<String>,
    remote: Vec<String>,
    tags: Vec<String>,
    ahead_behind: BTreeMap<String, (usize, usize)>,
}

#[derive(Serialize)]
pub struct RefreshPayload {
    signature: String,
    changed: bool,
    current_branch: String,
    refs: Option<RefsPayload>,
    gitflow: Option<GitFlowStatus>,
    graph: Option<GraphLayout>,
    unpushed: Option<UnpushedInfo>,
    staged: Vec<FileStatus>,
    unstaged: Vec<FileStatus>,
}

/// Recharge branches, graphe et statut. Si `known_signature` correspond
/// encore aux références, seul le statut des fichiers est relu.
#[tauri::command]
pub async fn refresh(app: AppHandle, known_signature: Option<String>) -> CmdResult<RefreshPayload> {
    with_backend(app, move |backend| {
        let snapshot = backend.refs_snapshot().map_err(err)?;
        let current_branch = backend.current_branch().map_err(err)?;
        let signature = format!("{}|{}", snapshot.signature(), current_branch);
        let (staged, unstaged) = backend.status().map_err(err)?;
        if known_signature.as_deref() == Some(signature.as_str()) {
            return Ok(RefreshPayload {
                signature,
                changed: false,
                current_branch,
                refs: None,
                gitflow: None,
                graph: None,
                unpushed: None,
                staged,
                unstaged,
            });
        }
        let gitflow = GitFlow::new(backend).status().map_err(err)?;
        let commits = backend.commit_log(None, Some(&snapshot.ref_map)).map_err(err)?;
        let unpushed = backend.unpushed_info().map_err(err)?;
        let graph = GraphLayout::with_pending(commits, unpushed.as_ref());
        Ok(RefreshPayload {
            signature,
            changed: true,
            current_branch,
            refs: Some(RefsPayload {
                local: snapshot.local,
                remote: snapshot.remote,
                tags: snapshot.tags,
                ahead_behind: snapshot.ahead_behind,
            }),
            gitflow,
            graph: Some(graph),
            unpushed,
            staged,
            unstaged,
        })
    })
    .await
}

#[derive(Serialize)]
pub struct StatusPayload {
    staged: Vec<FileStatus>,
    unstaged: Vec<FileStatus>,
}

#[tauri::command]
pub async fn status(app: AppHandle) -> CmdResult<StatusPayload> {
    with_backend(app, |backend| {
        let (staged, unstaged) = backend.status().map_err(err)?;
        Ok(StatusPayload { staged, unstaged })
    })
    .await
}

/// fetch, pull, push, stash ou stash_pop : retourne le message de réussite.
#[tauri::command]
pub async fn git_action(app: AppHandle, action: String) -> CmdResult<String> {
    with_backend(app, move |backend| {
        let result = match action.as_str() {
            "fetch" => backend.fetch(REMOTE),
            "pull" => backend.pull(REMOTE),
            "push" => backend.push(REMOTE),
            "stash" => backend.stash(),
            "stash_pop" => backend.stash_pop(),
            other => return Err(format!("Action inconnue : {other}")),
        };
        result.map_err(err)
    })
    .await
}

/// Fetch silencieux : ne compte pas comme une opération en cours, pour que
/// l'interface reste utilisable et que la fermeture ne l'attende pas.
#[tauri::command]
pub async fn fetch_background(app: AppHandle) -> CmdResult<String> {
    let backend: Arc<GitBackend> = app.state::<AppState>().backend()?;
    tauri::async_runtime::spawn_blocking(move || backend.fetch_background(REMOTE).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn checkout(app: AppHandle, name: String) -> CmdResult<()> {
    with_backend(app, move |b| b.checkout(&name).map_err(err)).await
}

#[tauri::command]
pub async fn merge_branch(app: AppHandle, source: String) -> CmdResult<String> {
    with_backend(app, move |b| b.merge_branch(&source).map_err(err)).await
}

#[tauri::command]
pub async fn revert_commit(app: AppHandle, sha: String) -> CmdResult<String> {
    with_backend(app, move |b| b.revert_commit(&sha).map_err(err)).await
}

#[tauri::command]
pub async fn delete_branch(app: AppHandle, name: String, force: bool) -> CmdResult<()> {
    with_backend(app, move |b| b.delete_branch(&name, force).map_err(err)).await
}

#[tauri::command]
pub async fn create_branch(app: AppHandle, name: String) -> CmdResult<()> {
    with_backend(app, move |b| b.create_branch(name.trim(), None).map_err(err)).await
}

#[tauri::command]
pub async fn stage(app: AppHandle, paths: Vec<String>) -> CmdResult<()> {
    with_backend(app, move |b| b.stage(&paths).map_err(err)).await
}

#[tauri::command]
pub async fn unstage(app: AppHandle, paths: Vec<String>) -> CmdResult<()> {
    with_backend(app, move |b| b.unstage(&paths).map_err(err)).await
}

#[tauri::command]
pub async fn commit(app: AppHandle, message: String) -> CmdResult<()> {
    with_backend(app, move |b| b.commit(&message).map_err(err)).await
}

#[tauri::command]
pub async fn commit_files(app: AppHandle, sha: String) -> CmdResult<Vec<FileStatus>> {
    with_backend(app, move |b| b.commit_files(&sha).map_err(err)).await
}

#[tauri::command]
pub async fn unpushed_files(app: AppHandle, info: UnpushedInfo) -> CmdResult<Vec<FileStatus>> {
    with_backend(app, move |b| b.unpushed_files(&info).map_err(err)).await
}

#[tauri::command]
pub async fn diff_working(app: AppHandle, path: String, staged: bool) -> CmdResult<DiffView> {
    with_backend(app, move |b| Ok(DiffView::from_text(&b.diff_for_file(&path, staged)))).await
}

/// Diff d'un fichier d'un commit, ou du cumul à pousser (`sha` = pending-push).
#[tauri::command]
pub async fn diff_commit(
    app: AppHandle,
    sha: String,
    path: String,
    unpushed: Option<UnpushedInfo>,
) -> CmdResult<DiffView> {
    with_backend(app, move |b| {
        let result = if sha == PENDING_PUSH_SHA {
            let info = unpushed.ok_or_else(|| "Plus aucun commit à pousser.".to_string())?;
            b.diff_for_unpushed_file(&info, &path)
        } else {
            b.diff_for_commit_file(&sha, &path)
        };
        let text = result.unwrap_or_else(|e| e.to_string());
        Ok(DiffView::from_text(&text))
    })
    .await
}

#[tauri::command]
pub fn split_command(raw: String) -> CmdResult<Vec<String>> {
    gitkrakit_core::split_command(&raw)
}

#[tauri::command]
pub async fn run_raw(app: AppHandle, args: Vec<String>) -> CmdResult<String> {
    with_backend(app, move |b| b.run_raw(&args).map_err(err)).await
}

#[tauri::command]
pub async fn generate_commit_message(app: AppHandle, provider: String) -> CmdResult<String> {
    run_op(app, move |state| {
        if !state.prefs().enabled_acp_providers().contains(&provider) {
            return Err("Cet agent ACP est désactivé dans les préférences.".to_string());
        }
        let backend = state.backend()?;
        let diff = backend.staged_diff().map_err(err)?;
        acp::generate_commit_message(&provider, &diff, &backend.working_dir()).map_err(err)
    })
    .await
}

// ----------------------------------------------------------------------
// Git Flow
// ----------------------------------------------------------------------
#[derive(Serialize)]
pub struct GitFlowState {
    initialized: bool,
    /// Configuration actuelle, ou valeurs proposées à l'initialisation.
    config: GitFlowConfig,
    branches: Vec<String>,
}

#[tauri::command]
pub async fn gitflow_state(app: AppHandle) -> CmdResult<GitFlowState> {
    with_backend(app, |backend| {
        let flow = GitFlow::new(backend);
        let current = flow.config();
        let initialized = current.is_some();
        let config = match current {
            Some(config) => config,
            None => flow.default_config().map_err(err)?,
        };
        Ok(GitFlowState { initialized, config, branches: backend.local_branches().map_err(err)? })
    })
    .await
}

/// Initialise Git Flow, ou change ses branches s'il l'est déjà.
#[tauri::command]
pub async fn gitflow_configure(app: AppHandle, main: String, develop: String) -> CmdResult<GitFlowConfig> {
    with_backend(app, move |backend| {
        let flow = GitFlow::new(backend);
        let result = if flow.is_initialized() {
            flow.configure(&main, &develop)
        } else {
            flow.init(Some(main.as_str()), Some(develop.as_str()))
        };
        result.map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn gitflow_start(app: AppHandle, kind: String, name: String) -> CmdResult<String> {
    with_backend(app, move |backend| {
        let kind = FlowKind::parse(&kind).map_err(err)?;
        GitFlow::new(backend).start(kind, &name).map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn gitflow_finish(app: AppHandle, kind: String, name: String) -> CmdResult<String> {
    with_backend(app, move |backend| {
        let kind = FlowKind::parse(&kind).map_err(err)?;
        GitFlow::new(backend).finish(kind, &name).map_err(err)
    })
    .await
}

// ----------------------------------------------------------------------
// Espaces de travail
// ----------------------------------------------------------------------
fn edit_workspaces(
    state: &AppState,
    edit: impl FnOnce(&mut WorkspaceManager) -> Result<(), gitkrakit_core::WorkspaceError>,
) -> CmdResult<WorkspaceManager> {
    let mut manager = state.workspaces();
    edit(&mut manager).map_err(err)?;
    Ok(manager.clone())
}

#[tauri::command]
pub fn workspaces_get(state: State<'_, AppState>) -> WorkspaceManager {
    state.workspaces().clone()
}

#[tauri::command]
pub fn workspace_create(state: State<'_, AppState>, name: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.create_workspace(&name))
}

#[tauri::command]
pub fn workspace_rename(state: State<'_, AppState>, old_name: String, new_name: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.rename_workspace(&old_name, &new_name))
}

#[tauri::command]
pub fn workspace_delete(state: State<'_, AppState>, name: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.delete_workspace(&name))
}

#[tauri::command]
pub fn workspace_add_repo(state: State<'_, AppState>, workspace: String, path: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.add_repo(&workspace, &path))
}

#[tauri::command]
pub fn workspace_remove_repo(state: State<'_, AppState>, workspace: String, path: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.remove_repo(&workspace, &path))
}

#[tauri::command]
pub fn recent_remove(state: State<'_, AppState>, path: String) -> CmdResult<WorkspaceManager> {
    edit_workspaces(&state, |m| m.remove_recent(&path))
}

// ----------------------------------------------------------------------
// Préférences
// ----------------------------------------------------------------------
#[derive(Serialize)]
pub struct PrefsPayload {
    theme: String,
    acp_enabled: Vec<String>,
    sidebar_collapsed: Vec<String>,
}

#[tauri::command]
pub fn prefs_get(state: State<'_, AppState>) -> PrefsPayload {
    let prefs = state.prefs();
    PrefsPayload {
        theme: prefs.theme().to_string(),
        acp_enabled: prefs.enabled_acp_providers(),
        sidebar_collapsed: prefs.collapsed_sidebar_folders().iter().cloned().collect(),
    }
}

#[tauri::command]
pub fn prefs_set_theme(state: State<'_, AppState>, mode: String) -> CmdResult<()> {
    state.prefs().set_theme(&mode)
}

#[tauri::command]
pub fn prefs_set_acp(state: State<'_, AppState>, enabled: Vec<String>) -> CmdResult<Vec<String>> {
    state.prefs().set_enabled_acp_providers(&enabled)
}

#[tauri::command]
pub fn prefs_set_sidebar_collapsed(state: State<'_, AppState>, keys: Vec<String>) -> CmdResult<()> {
    state.prefs().set_collapsed_sidebar_folders(&keys)
}

// ----------------------------------------------------------------------
// Mises à jour
// ----------------------------------------------------------------------
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum UpdateCheck {
    Available { version: String },
    Current,
    /// Version de développement : pas de mise à jour automatique.
    Unavailable,
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> CmdResult<UpdateCheck> {
    if cfg!(debug_assertions) {
        return Ok(UpdateCheck::Unavailable);
    }
    let update = app.updater().map_err(err)?.check().await.map_err(err)?;
    Ok(match update {
        Some(update) => {
            let version = update.version.clone();
            *app.state::<AppState>().pending_update() = Some(update);
            UpdateCheck::Available { version }
        }
        None => UpdateCheck::Current,
    })
}

/// Télécharge, vérifie la signature et installe ; `on_progress` reçoit un
/// pourcentage. Sous Windows, l'installeur ferme l'application lui-même.
#[allow(unreachable_code)]
#[tauri::command]
pub async fn update_install(app: AppHandle, on_progress: Channel<u32>) -> CmdResult<()> {
    let update = app
        .state::<AppState>()
        .pending_update()
        .take()
        .ok_or_else(|| "Le paquet téléchargé n'est plus disponible.".to_string())?;
    let mut downloaded: u64 = 0;
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                if let Some(total) = total.filter(|t| *t > 0) {
                    let _ = on_progress.send((downloaded * 100 / total).min(100) as u32);
                }
            },
            || {
                let _ = on_progress.send(100);
            },
        )
        .await
        .map_err(err)?;
    app.restart();
    Ok(())
}
