// Pont vers les commandes Rust (src/commands.rs). Chaque appel rejette sa
// promesse avec le message d'erreur déjà rédigé côté Rust.

const { invoke, Channel } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

export const api = {
  appInfo: () => invoke("app_info"),
  setTitle: (title) => invoke("set_title", { title }),
  quit: () => invoke("quit"),
  pickDirectory: () => invoke("pick_directory"),
  openNewInstance: (path) => invoke("open_new_instance", { path }),

  openRepo: (path) => invoke("open_repo", { path }),
  refresh: (knownSignature) => invoke("refresh", { knownSignature: knownSignature ?? null }),
  status: () => invoke("status"),
  gitAction: (action) => invoke("git_action", { action }),
  fetchBackground: () => invoke("fetch_background"),
  checkout: (name) => invoke("checkout", { name }),
  mergeBranch: (source) => invoke("merge_branch", { source }),
  revertCommit: (sha) => invoke("revert_commit", { sha }),
  deleteBranch: (name, force) => invoke("delete_branch", { name, force }),
  createBranch: (name) => invoke("create_branch", { name }),
  stage: (paths) => invoke("stage", { paths }),
  unstage: (paths) => invoke("unstage", { paths }),
  commit: (message) => invoke("commit", { message }),
  commitFiles: (sha) => invoke("commit_files", { sha }),
  unpushedFiles: (info) => invoke("unpushed_files", { info }),
  diffWorking: (path, staged) => invoke("diff_working", { path, staged }),
  diffCommit: (sha, path, unpushed) => invoke("diff_commit", { sha, path, unpushed: unpushed ?? null }),
  splitCommand: (raw) => invoke("split_command", { raw }),
  runRaw: (args) => invoke("run_raw", { args }),
  generateCommitMessage: (provider) => invoke("generate_commit_message", { provider }),

  gitflowState: () => invoke("gitflow_state"),
  gitflowConfigure: (main, develop) => invoke("gitflow_configure", { main, develop }),
  gitflowStart: (kind, name) => invoke("gitflow_start", { kind, name }),
  gitflowFinish: (kind, name) => invoke("gitflow_finish", { kind, name }),

  workspaces: () => invoke("workspaces_get"),
  workspaceCreate: (name) => invoke("workspace_create", { name }),
  workspaceRename: (oldName, newName) => invoke("workspace_rename", { oldName, newName }),
  workspaceDelete: (name) => invoke("workspace_delete", { name }),
  workspaceAddRepo: (workspace, path) => invoke("workspace_add_repo", { workspace, path }),
  workspaceRemoveRepo: (workspace, path) => invoke("workspace_remove_repo", { workspace, path }),
  recentRemove: (path) => invoke("recent_remove", { path }),

  prefs: () => invoke("prefs_get"),
  setTheme: (mode) => invoke("prefs_set_theme", { mode }),
  setAcpEnabled: (enabled) => invoke("prefs_set_acp", { enabled }),
  setSidebarCollapsed: (keys) => invoke("prefs_set_sidebar_collapsed", { keys }),

  updateCheck: () => invoke("update_check"),
  updateInstall: (onProgress) => {
    const channel = new Channel();
    channel.onmessage = onProgress;
    return invoke("update_install", { onProgress: channel });
  },

  listen,
};

export const PENDING_PUSH_SHA = "pending-push";

/** Message lisible d'une erreur de commande. */
export function errorText(error) {
  if (typeof error === "string") return error;
  if (error && typeof error.message === "string") return error.message;
  return String(error);
}
