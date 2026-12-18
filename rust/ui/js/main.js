// Fenêtre principale : orchestration entre les commandes Rust et les
// panneaux (barre latérale, graphe, diff, staging, détails, terminal). Les
// panneaux signalent les actions ; la logique et les erreurs sont ici.

import { api, errorText, PENDING_PUSH_SHA } from "./api.js";
import { DetailsPanel } from "./details.js";
import { gitflowDialog, preferencesDialog } from "./dialogs.js";
import { DiffPanel } from "./diffview.js";
import { alertDialog, basename, button, confirmDialog, dropdown, el, promptText } from "./dom.js";
import { GraphPanel } from "./graph.js";
import { icon } from "./icons.js";
import { SidebarPanel } from "./sidebar.js";
import { StagingPanel } from "./staging.js";
import { TerminalPanel } from "./terminal.js";
import * as theme from "./theme.js";

const AUTO_FETCH_INTERVAL_MS = 5 * 60 * 1000;
const $ = (id) => document.getElementById(id);

const state = {
  repoOpen: false,
  activePath: null,
  currentBranch: "",
  updateNeedsRecheck: false,
  busy: false,
  refreshing: false,
  fetchRunning: false,
  fetchRerun: false,
  signature: null,
  commitsBySha: new Map(),
  unpushed: null,
  lastRefresh: 0,
  themeMode: theme.THEME_SYSTEM,
  providers: [],
  acpEnabled: [],
  workspaces: { workspaces: [], recent: [] },
  updateChecking: false,
};

let sidebar, graph, diff, staging, details, terminal;
const repoControls = []; // boutons/menus qui exigent un dépôt ouvert et aucune opération en cours

// ----------------------------------------------------------------------
// Barre de statut
// ----------------------------------------------------------------------
let statusTimer = null;
let persistentStatus = "";

function showStatus(text, timeout = 0) {
  clearTimeout(statusTimer);
  $("status-message").textContent = text;
  if (timeout) {
    statusTimer = setTimeout(() => ($("status-message").textContent = persistentStatus), timeout);
  } else {
    persistentStatus = text;
  }
}

function setBusy(busy, label = "") {
  state.busy = busy;
  $("busy").hidden = !busy;
  $("busy-label").textContent = busy ? label : "";
  updateActionState();
}

function updateActionState() {
  const ready = state.repoOpen && !state.busy;
  openButton.disabled = state.busy;
  for (const control of repoControls) control.disabled = !ready;
  $("inspector").hidden = !state.repoOpen;
  document.querySelector('.splitter[data-target="inspector"]').hidden = !state.repoOpen;
  staging?.setEnabled(ready);
  $("inspector").classList.toggle("disabled", !ready);
  sidebar?.setEnabled(ready);
  terminal?.setEnabled(ready);
}

// ----------------------------------------------------------------------
// Pages centrales
// ----------------------------------------------------------------------
function showPage(name) {
  for (const page of ["welcome", "graph-page", "diff-page"]) $(page).hidden = page !== name;
}

function closeDiff() {
  showPage(state.repoOpen ? "graph-page" : "welcome");
}

function buildWelcome() {
  const recents = el("div", { class: "welcome-recents" });
  const open = button("Ouvrir un dépôt Git", { iconName: "open", className: "primary", onClick: openRepoDialog });
  $("welcome").replaceChildren(
    el(
      "div",
      { class: "welcome-column" },
      el("div", { class: "welcome-icon muted", html: icon("repo", 56) }),
      el("h1", { class: "welcome-title", text: "GitKrakit" }),
      el("p", { class: "welcome-subtitle", text: "Visualise l'historique, prépare tes commits et garde tes branches synchronisées." }),
      open,
      recents,
    ),
  );
  renderWelcomeRecents();
}

function renderWelcomeRecents() {
  const box = document.querySelector(".welcome-recents");
  if (!box) return;
  const paths = state.workspaces.recent.slice(0, 4);
  box.replaceChildren(el("div", { class: "section-title", text: "Récents" }));
  if (!paths.length) {
    box.append(el("div", { class: "section-title", text: "Tes dépôts ouverts récemment apparaîtront ici." }));
    return;
  }
  for (const path of paths) {
    box.append(
      button(basename(path), {
        iconName: "repo",
        className: "welcome-recent",
        title: path,
        onClick: () => openRepo(path),
      }),
    );
  }
}

// ----------------------------------------------------------------------
// Barre de menus et barre d'outils
// ----------------------------------------------------------------------
let openButton;
let appearanceButton;
const THEME_LABELS = { system: "Système", light: "Clair", dark: "Sombre" };

function gitflowItems() {
  return [
    { label: "Configurer Git Flow…", icon: "gitflow", action: gitflowInit },
    "-",
    ...["feature", "release", "hotfix"].map((kind) => ({
      label: `Démarrer une ${kind}…`,
      icon: "plus",
      action: () => gitflowStart(kind),
    })),
  ];
}

function appearanceItems() {
  return theme.THEME_MODES.map((mode) => ({
    label: THEME_LABELS[mode],
    icon: mode,
    checked: state.themeMode === mode,
    action: () => setThemeMode(mode),
  }));
}

const actions = {
  fetch: () => runOperation(() => api.gitAction("fetch"), { label: "Fetch en cours…", remote: true }),
  pull: () => runOperation(() => api.gitAction("pull"), { label: "Pull en cours…", remote: true }),
  push: () => runOperation(() => api.gitAction("push"), { label: "Push en cours…", remote: true }),
  stash: () => runOperation(() => api.gitAction("stash"), { label: "Création du stash…" }),
  pop: () => runOperation(() => api.gitAction("stash_pop"), { label: "Application du stash…" }),
  refresh: () => refreshAll(),
};

function buildMenubar() {
  const blocked = () => !(state.repoOpen && !state.busy);
  const menus = {
    Fichier: () => [
      { label: "Ouvrir", icon: "open", shortcut: "Ctrl+O", disabled: state.busy, action: openRepoDialog },
      "-",
      { label: "Préférences…", icon: "settings", shortcut: "Ctrl+,", action: openPreferences },
      "-",
      { label: "Quitter", icon: "close", shortcut: "Ctrl+Q", action: () => api.quit() },
    ],
    Dépôt: () => [
      { label: "Fetch", icon: "fetch", disabled: blocked(), action: actions.fetch },
      { label: "Pull", icon: "pull", disabled: blocked(), action: actions.pull },
      { label: "Push", icon: "push", disabled: blocked(), action: actions.push },
      "-",
      { label: "Nouvelle branche", icon: "branch", shortcut: "Ctrl+Maj+B", disabled: blocked(), action: createBranchDialog },
      ...gitflowItems().map((item) => (item === "-" ? item : { ...item, disabled: blocked() })),
      "-",
      { label: "Stash", icon: "stash", disabled: blocked(), action: actions.stash },
      { label: "Pop", icon: "pop", disabled: blocked(), action: actions.pop },
      "-",
      { label: "Rafraîchir", icon: "refresh", shortcut: "F5", disabled: blocked(), action: actions.refresh },
    ],
    Affichage: () => [
      ...appearanceItems(),
      "-",
      { label: "Barre d'outils", icon: "toolbar", checked: !$("toolbar").hidden, action: () => ($("toolbar").hidden = !$("toolbar").hidden) },
      { label: "Terminal git intégré", icon: "terminal", checked: terminal.visible, action: () => terminal.setVisible(!terminal.visible) },
    ],
    Aide: () => [{ label: "Rechercher des mises à jour…", icon: "refresh", action: () => checkForUpdates(true) }],
  };
  $("menubar").replaceChildren(
    ...Object.entries(menus).map(([label, items]) => {
      const entry = el("button", { class: "menubar-item", type: "button", text: label });
      entry.addEventListener("click", () => dropdown(entry, items()));
      return entry;
    }),
  );
}

function buildToolbar() {
  const tool = (label, iconName, onClick, { title, repo = true, className = "" } = {}) => {
    const node = button(label, { iconName, onClick, title, className: `tool ${className}`, iconSize: 17 });
    if (repo) repoControls.push(node);
    return node;
  };
  const group = (...nodes) => el("div", { class: "tool-group" }, ...nodes);

  openButton = tool("Ouvrir", "open", openRepoDialog, { title: "Ouvrir un dépôt Git (Ctrl+O)", repo: false, className: "strong" });
  const gitflowButton = tool("Git Flow", "gitflow", () => dropdown(gitflowButton, gitflowItems()), {
    title: "Initialiser ou gérer un workflow Git Flow",
    className: "has-menu",
  });
  appearanceButton = tool("", "system", () => dropdown(appearanceButton, appearanceItems()), {
    title: "Choisir le thème de l'interface",
    repo: false,
    className: "has-menu",
  });
  const refresh = tool("", "refresh", actions.refresh, { title: "Rafraîchir le dépôt (F5)", className: "icon-only" });

  $("toolbar").replaceChildren(
    openButton,
    group(
      tool("Fetch", "fetch", actions.fetch, { title: "Récupérer les références de origin" }),
      tool("Pull", "pull", actions.pull, { title: "Récupérer et intégrer les commits de origin" }),
      tool("Push", "push", actions.push, { title: "Publier les commits vers origin" }),
    ),
    group(tool("Nouvelle branche", "branch", createBranchDialog, { title: "Créer une branche (Ctrl+Maj+B)" }), gitflowButton),
    group(
      tool("Stash", "stash", actions.stash, { title: "Mettre les modifications de côté" }),
      tool("Pop", "pop", actions.pop, { title: "Réappliquer le dernier stash" }),
    ),
    el("div", { class: "tool-stretch" }),
    appearanceButton,
    refresh,
  );
  updateAppearanceButton();
}

function updateAppearanceButton() {
  appearanceButton.innerHTML = icon(state.themeMode, 17) + `<span>${THEME_LABELS[state.themeMode]}</span>`;
}

// ----------------------------------------------------------------------
// Thème
// ----------------------------------------------------------------------
async function setThemeMode(mode, persist = true) {
  if (!theme.THEME_MODES.includes(mode)) return;
  state.themeMode = mode;
  theme.applyTheme(mode);
  updateAppearanceButton();
  graph?.applyTheme();
  diff?.applyTheme();
  if (persist) {
    try {
      await api.setTheme(mode);
    } catch (error) {
      showStatus(errorText(error), 5000);
    }
  }
}

// ----------------------------------------------------------------------
// Opérations Git
// ----------------------------------------------------------------------
/** Lance une opération potentiellement lente ; une seule à la fois. */
async function runOperation(fn, { label = "Opération Git en cours…", doneMessage, silent = false, onSuccess, onError, refreshAfter = true, remote = false } = {}) {
  if (!state.repoOpen) {
    if (!silent) showStatus("Aucun dépôt Git n'est ouvert.", 4000);
    return false;
  }
  if (state.busy) {
    if (!silent) showStatus("Une opération Git est déjà en cours.", 4000);
    return false;
  }
  if (remote && state.fetchRunning) {
    // deux opérations réseau simultanées se disputeraient les mêmes refs
    showStatus("Synchronisation automatique en cours, réessaie dans un instant.", 4000);
    return false;
  }

  setBusy(true, label);
  let result;
  let error = null;
  try {
    result = await fn();
  } catch (e) {
    error = errorText(e);
  }
  setBusy(false);

  if (error != null) {
    // un pull ou un merge en échec peut avoir modifié la copie de travail
    if (refreshAfter) await refreshAll({ showErrors: false });
    if (onError) onError(error);
    else if (silent) showStatus(`Synchronisation échouée : ${error}`, 5000);
    else await alertDialog({ title: "Opération Git échouée", message: error });
  } else {
    if (refreshAfter) await refreshAll({ showErrors: !silent });
    if (onSuccess) onSuccess(result);
    else {
      const message = doneMessage || (typeof result === "string" ? result : "");
      if (message) showStatus(message, 5000);
    }
  }
  return true;
}

async function refreshAll({ showErrors = true, onlyIfChanged = false } = {}) {
  if (!state.repoOpen || state.busy || state.refreshing) return;
  state.refreshing = true;
  try {
    const payload = await api.refresh(onlyIfChanged ? state.signature : null);
    staging.update(payload.staged, payload.unstaged);
    if (!payload.changed) return;
    sidebar.updateRefs({ refs: payload.refs, currentBranch: payload.current_branch, gitflow: payload.gitflow });
    state.commitsBySha = new Map(payload.graph.nodes.filter((n) => !n.is_pending).map((n) => [n.commit.sha, n.commit]));
    state.unpushed = payload.unpushed;
    graph.setGraph(payload.graph, payload.unpushed);
    state.signature = payload.signature;
    state.currentBranch = payload.current_branch;
    showStatus(`Branche courante : ${payload.current_branch}`);
  } catch (error) {
    state.signature = null;
    if (showErrors) await alertDialog({ title: "Erreur", message: errorText(error) });
    else showStatus(`Rafraîchissement échoué : ${errorText(error)}`, 5000);
  } finally {
    state.refreshing = false;
    state.lastRefresh = performance.now();
  }
}

async function refreshStatus() {
  try {
    const { staged, unstaged } = await api.status();
    staging.update(staged, unstaged);
  } catch (error) {
    showStatus(errorText(error), 5000);
  }
}

/** Fetch silencieux en arrière-plan : n'occupe pas l'interface. */
async function autoFetch() {
  if (!state.repoOpen || state.busy) return;
  if (state.fetchRunning) {
    state.fetchRerun = true; // dépôt changé entre-temps : on relancera après
    return;
  }
  state.fetchRunning = true;
  const repo = state.activePath;
  let result = null;
  let error = null;
  try {
    result = await api.fetchBackground();
  } catch (e) {
    error = errorText(e);
  }
  state.fetchRunning = false;
  const sameRepo = repo === state.activePath;
  if (sameRepo) {
    if (error) showStatus(`Synchronisation échouée : ${error}`, 5000);
    else if (!state.busy) {
      await refreshAll({ showErrors: false, onlyIfChanged: true });
      if (result) showStatus(`Fetch auto : ${result}`, 5000);
    }
  }
  if (state.fetchRerun || !sameRepo) {
    state.fetchRerun = false;
    autoFetch();
  }
}

// ----------------------------------------------------------------------
// Ouverture de dépôt
// ----------------------------------------------------------------------
async function openRepoDialog() {
  if (state.busy) return;
  const path = await api.pickDirectory();
  if (path) await openRepo(path);
}

/** Point d'entrée unique pour ouvrir un dépôt (dialogue, barre latérale, ligne de commande). */
async function openRepo(path) {
  if (state.busy) {
    showStatus("Attends la fin de l'opération Git avant de changer de dépôt.", 4000);
    return;
  }
  let result;
  try {
    result = await api.openRepo(path);
  } catch (error) {
    await alertDialog({ title: "Dépôt Git invalide", message: errorText(error) });
    return;
  }
  if (result.warning) await alertDialog({ title: "Dépôts récents", message: result.warning });
  state.repoOpen = true;
  state.activePath = result.path;
  state.signature = null; // nouveau dépôt : rafraîchissement complet
  state.workspaces = result.workspaces;
  sidebar.setWorkspaces(result.workspaces);
  sidebar.setActiveRepo(result.path);
  renderWelcomeRecents();
  details.clear();
  api.setTitle(`GitKrakit — ${result.path}`).catch(() => {});
  showPage("graph-page");
  updateActionState();
  await refreshAll();
  autoFetch();
}

async function openRepoInNewInstance(path) {
  try {
    await api.openNewInstance(path);
  } catch (error) {
    await alertDialog({ title: "Nouvelle instance", message: errorText(error) });
  }
}

// ----------------------------------------------------------------------
// Branches, commits, staging
// ----------------------------------------------------------------------
function checkoutBranch(name) {
  runOperation(() => api.checkout(name), { label: `Checkout de ${name}…`, onSuccess: () => {} });
}

async function mergeBranch(source) {
  if (!state.repoOpen || state.busy) return;
  const ok = await confirmDialog({ title: "Merge", message: `Fusionner '${source}' dans '${state.currentBranch}' ?` });
  if (ok) runOperation(() => api.mergeBranch(source), { label: `Merge de ${source}…` });
}

async function revertCommit(sha) {
  if (!state.repoOpen || state.busy) return;
  const ok = await confirmDialog({
    title: "Revert",
    message: `Créer un commit qui annule '${sha.slice(0, 7)}' sur '${state.currentBranch}' ?`,
  });
  if (ok) runOperation(() => api.revertCommit(sha), { label: `Revert de ${sha.slice(0, 7)}…` });
}

function deleteBranch(name, force = false) {
  runOperation(() => api.deleteBranch(name, force), {
    label: `Suppression de ${name}…`,
    onSuccess: () => {},
    onError: async (message) => {
      // git refuse de supprimer une branche non fusionnée : on propose de forcer
      if (!force && message.includes("not fully merged")) {
        const ok = await confirmDialog({
          title: "Branche non fusionnée",
          message:
            `La branche '${name}' contient des commits qui ne sont fusionnés dans aucune autre branche.\n\n` +
            "Si tu la supprimes quand même, ces commits deviendront orphelins " +
            "(récupérables un temps via le reflog, mais pas depuis le graphe).\n\nForcer la suppression ?",
          danger: true,
        });
        if (ok) deleteBranch(name, true);
        return;
      }
      await alertDialog({ title: "Erreur", message });
    },
  });
}

async function createBranchDialog() {
  if (!state.repoOpen || state.busy) return;
  const name = await promptText({ title: "Nouvelle branche", label: "Nom de la branche :", okLabel: "Créer", dashSpaces: true });
  if (name == null || !name.trim()) return;
  runOperation(() => api.createBranch(name.trim()), { label: "Création de la branche…", onSuccess: () => {} });
}

function stagePaths(paths) {
  runOperation(() => api.stage(paths), { label: "Indexation…", refreshAfter: false, onSuccess: refreshStatus, onError: async (m) => { await alertDialog({ title: "Erreur", message: m }); refreshStatus(); } });
}

function unstagePaths(paths) {
  runOperation(() => api.unstage(paths), { label: "Désindexation…", refreshAfter: false, onSuccess: refreshStatus, onError: async (m) => { await alertDialog({ title: "Erreur", message: m }); refreshStatus(); } });
}

function commit(message) {
  runOperation(() => api.commit(message), {
    label: "Création du commit…",
    onSuccess: () => staging.clearMessage(),
    onError: (m) => alertDialog({ title: "Erreur", message: m }),
  });
}

function generateCommitMessage(providerId) {
  if (!state.acpEnabled.includes(providerId)) {
    showStatus("Cet agent ACP est désactivé dans les préférences.", 4000);
    return;
  }
  const label = state.providers.find((p) => p.id === providerId)?.label ?? providerId;
  runOperation(() => api.generateCommitMessage(providerId), {
    label: `${label} analyse le diff indexé via ACP…`,
    refreshAfter: false,
    onSuccess: (message) => {
      staging.setMessage(message);
      showStatus(`Message généré avec ${label} — vérifie-le avant de committer.`, 7000);
    },
  });
}

function refreshAgents() {
  staging.setAgents(state.providers.filter((p) => state.acpEnabled.includes(p.id)));
}

async function openPreferences() {
  await preferencesDialog({
    providers: state.providers,
    enabled: state.acpEnabled,
    onChange: (enabled) => {
      state.acpEnabled = enabled;
      refreshAgents();
    },
  });
}

async function showCommitDetails(sha) {
  if (state.busy) return;
  if (sha === PENDING_PUSH_SHA) {
    const info = state.unpushed;
    if (!info) return;
    const files = await api.unpushedFiles(info).catch(() => []);
    details.showUnpushed(info, files);
  } else {
    const commit = state.commitsBySha.get(sha);
    if (!commit) return;
    const files = await api.commitFiles(sha).catch(() => []);
    details.showCommit(commit, files);
  }
  selectTab("details");
}

async function showWorkingDiff(path, staged) {
  if (state.busy) return;
  try {
    const view = await api.diffWorking(path, staged);
    diff.show(`${path}  (${staged ? "indexé" : "non indexé"})`, view, path);
    showPage("diff-page");
  } catch (error) {
    showStatus(errorText(error), 5000);
  }
}

async function showCommitDiff(sha, path) {
  if (state.busy) return;
  const pending = sha === PENDING_PUSH_SHA;
  if (pending && !state.unpushed) return;
  try {
    const view = await api.diffCommit(sha, path, pending ? state.unpushed : null);
    diff.show(`${path}  (${pending ? "à pousser" : `commit ${sha.slice(0, 7)}`})`, view, path);
    showPage("diff-page");
  } catch (error) {
    showStatus(errorText(error), 5000);
  }
}

function runTerminalCommand(args) {
  if (!state.repoOpen) {
    terminal.append("Erreur: aucun dépôt ouvert.");
    return;
  }
  runOperation(() => api.runRaw(args), {
    label: args.length ? `git ${args[0]}…` : "Commande Git…",
    onSuccess: (output) => terminal.append(output || "(aucune sortie)"),
    onError: (message) => terminal.append(`Erreur: ${message}`),
  });
}

// ----------------------------------------------------------------------
// Git Flow
// ----------------------------------------------------------------------
async function gitflowInit(afterInit) {
  if (!state.repoOpen || state.busy) return;
  let flow;
  try {
    flow = await api.gitflowState();
  } catch (error) {
    await alertDialog({ title: "Git Flow", message: errorText(error) });
    return;
  }
  if (flow.initialized && afterInit) {
    afterInit();
    return;
  }
  const values = await gitflowDialog({
    main: flow.config.main,
    develop: flow.config.develop,
    branches: flow.branches,
    initialized: flow.initialized,
  });
  if (!values) return;
  const [main, develop] = values;
  runOperation(() => api.gitflowConfigure(main, develop), {
    label: flow.initialized ? "Configuration de Git Flow…" : "Initialisation de Git Flow…",
    onSuccess: (config) => {
      showStatus(`Git Flow ${flow.initialized ? "configuré" : "initialisé"} — ${config.main} / ${config.develop}`, 5000);
      afterInit?.();
    },
  });
}

async function gitflowStart(kind) {
  if (!state.repoOpen || state.busy) return;
  const flow = await api.gitflowState().catch(() => null);
  if (!flow?.initialized) {
    gitflowInit(() => gitflowStart(kind));
    return;
  }
  const prompts = {
    feature: ["Nouvelle feature", "Nom de la feature :"],
    release: ["Nouvelle release", "Version (ex: 1.2.0) :"],
    hotfix: ["Nouveau hotfix", "Version (ex: 1.2.1) :"],
  };
  const [title, label] = prompts[kind];
  const name = await promptText({ title, label, okLabel: "Créer", dashSpaces: true });
  if (name == null || !name.trim()) return;
  runOperation(() => api.gitflowStart(kind, name.trim()), { label: `Création de ${kind}/${name.trim()}…` });
}

async function gitflowFinish(kind, name) {
  if (state.busy) return;
  const flow = await api.gitflowState().catch(() => null);
  const main = flow?.config?.main ?? "main";
  const develop = flow?.config?.develop ?? "develop";
  const messages = {
    feature: `Terminer la feature '${name}' ?\n\n→ merge dans ${develop} puis suppression de la branche.`,
    release: `Terminer la release '${name}' ?\n\n→ merge dans ${main}, tag '${name}', merge dans ${develop},\npuis suppression de la branche.`,
    hotfix: `Terminer le hotfix '${name}' ?\n\n→ merge dans ${main}, tag '${name}', merge dans ${develop},\npuis suppression de la branche.`,
  };
  const ok = await confirmDialog({ title: "Git Flow", message: messages[kind] });
  if (ok) runOperation(() => api.gitflowFinish(kind, name));
}

// ----------------------------------------------------------------------
// Mises à jour de l'application
// ----------------------------------------------------------------------
function showUpdateBanner(version) {
  $("update-label").textContent = `Une mise à jour${version ? ` ${version}` : ""} est disponible.`;
  $("update-now").innerHTML = icon("fetch", 16) + "<span>Mettre à jour</span>";
  $("update-now").disabled = false;
  $("update-later").disabled = false;
  $("update-progress").hidden = true;
  $("update-banner").hidden = false;
}

async function checkForUpdates(manual) {
  if (state.updateChecking) {
    if (manual) showStatus("La vérification est déjà en cours.", 3000);
    return;
  }
  state.updateChecking = true;
  if (manual) showStatus("Recherche de mises à jour…");
  try {
    const result = await api.updateCheck();
    if (result.status === "available") showUpdateBanner(result.version);
    else if (manual && result.status === "current") showStatus("GitKrakit est à jour.", 4000);
    else if (manual) showStatus("La mise à jour automatique est disponible dans l'application installée.", 5000);
  } catch {
    // un échec réseau de routine reste silencieux en arrière-plan
    if (manual) showStatus("Impossible de vérifier les mises à jour pour le moment.", 5000);
  } finally {
    state.updateChecking = false;
  }
}

async function installUpdate() {
  $("update-label").textContent = "Téléchargement et vérification de la mise à jour…";
  $("update-now").textContent = "Téléchargement…";
  $("update-now").disabled = true;
  $("update-later").disabled = true;
  const progress = $("update-progress");
  progress.value = 0;
  progress.hidden = false;
  try {
    await api.updateInstall((percent) => {
      progress.value = percent;
      if (percent >= 100) {
        $("update-label").textContent = "Mise à jour vérifiée. Redémarrage de GitKrakit…";
        $("update-now").textContent = "Installation…";
      }
    });
  } catch {
    $("update-label").textContent = "Le téléchargement a été interrompu. Vous pouvez réessayer.";
    $("update-now").textContent = "Réessayer";
    $("update-now").disabled = false;
    $("update-later").disabled = false;
    progress.hidden = true;
    showStatus("Téléchargement interrompu ; aucun fichier installé n'a été modifié.", 5000);
    state.updateNeedsRecheck = true; // la mise à jour en attente a été consommée
  }
}

// ----------------------------------------------------------------------
// Divers
// ----------------------------------------------------------------------
function selectTab(name) {
  for (const tab of document.querySelectorAll("#inspector .tab")) {
    const active = tab.dataset.tab === name;
    tab.classList.toggle("active", active);
    tab.setAttribute("aria-selected", String(active));
  }
  $("staging").hidden = name !== "staging";
  $("details").hidden = name !== "details";
}

function setupSplitters() {
  for (const splitter of document.querySelectorAll(".splitter")) {
    splitter.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const target = $(splitter.dataset.target);
      const startX = event.clientX;
      const startWidth = target.getBoundingClientRect().width;
      const sign = splitter.dataset.side === "left" ? 1 : -1;
      document.body.classList.add("resizing-col");
      const move = (e) => {
        const width = Math.max(180, Math.min(window.innerWidth * 0.45, startWidth + sign * (e.clientX - startX)));
        target.style.width = `${width}px`;
      };
      const up = () => {
        document.body.classList.remove("resizing-col");
        window.removeEventListener("mousemove", move);
        window.removeEventListener("mouseup", up);
      };
      window.addEventListener("mousemove", move);
      window.addEventListener("mouseup", up);
    });
  }
}

function setupShortcuts() {
  document.addEventListener("keydown", (event) => {
    const ctrl = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (event.key === "F5" || (ctrl && key === "r")) {
      event.preventDefault(); // pas de rechargement de la page
      if (state.repoOpen && !state.busy) refreshAll();
    } else if (ctrl && key === "o") {
      event.preventDefault();
      openRepoDialog();
    } else if (ctrl && event.shiftKey && key === "b") {
      event.preventDefault();
      createBranchDialog();
    } else if (ctrl && key === ",") {
      event.preventDefault();
      openPreferences();
    } else if (ctrl && key === "q") {
      event.preventDefault();
      api.quit();
    }
  });
  // menu contextuel natif du navigateur uniquement dans les champs de saisie
  document.addEventListener("contextmenu", (event) => {
    if (!event.target.closest("input, textarea, .selectable")) event.preventDefault();
  });
}

// ----------------------------------------------------------------------
// Démarrage
// ----------------------------------------------------------------------
async function main() {
  const [info, prefs, workspaces] = await Promise.all([api.appInfo(), api.prefs(), api.workspaces()]);
  state.providers = info.providers;
  state.acpEnabled = prefs.acp_enabled;
  state.workspaces = workspaces;
  state.themeMode = prefs.theme;
  theme.setInstanceHue(info.startup.tint_hue);
  theme.applyTheme(state.themeMode);
  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", () => state.themeMode === theme.THEME_SYSTEM && setThemeMode(theme.THEME_SYSTEM, false));

  $("version").textContent = `v${info.version}`;
  for (const tab of document.querySelectorAll("#inspector .tab")) {
    const name = tab.dataset.tab;
    tab.innerHTML = icon(name, 15) + `<span>${name === "staging" ? "Staging" : "Détails"}</span>`;
    tab.addEventListener("click", () => selectTab(name));
  }

  buildToolbar();
  buildWelcome();

  sidebar = new SidebarPanel(
    $("sidebar"),
    {
      onOpenRepo: openRepo,
      onOpenNewInstance: openRepoInNewInstance,
      onCheckout: checkoutBranch,
      onDeleteBranch: (name) => deleteBranch(name),
      onMerge: mergeBranch,
      onGitflowInit: () => gitflowInit(),
      onGitflowStart: gitflowStart,
      onGitflowFinish: gitflowFinish,
      onCollapsedChange: (keys) => api.setSidebarCollapsed(keys).catch((e) => showStatus(errorText(e), 5000)),
      onWorkspacesChanged: (ws) => {
        state.workspaces = ws;
        renderWelcomeRecents();
      },
    },
    { workspaces, collapsed: prefs.sidebar_collapsed },
  );
  graph = new GraphPanel($("graph-page"), { onSelect: showCommitDetails, onRevert: revertCommit });
  diff = new DiffPanel($("diff-page"), { onBack: closeDiff });
  diff.setBackButton(icon("back", 16) + "<span>Retour au graphe</span>");
  staging = new StagingPanel($("staging"), {
    onStage: stagePaths,
    onUnstage: unstagePaths,
    onCommit: commit,
    onDiff: showWorkingDiff,
    onGenerate: generateCommitMessage,
  });
  details = new DetailsPanel($("details"), { onFileDiff: showCommitDiff });
  terminal = new TerminalPanel($("terminal"), { onRun: runTerminalCommand });
  refreshAgents();
  buildMenubar();
  setupSplitters();
  setupShortcuts();

  $("update-now").addEventListener("click", async () => {
    if (state.updateNeedsRecheck) {
      state.updateNeedsRecheck = false;
      const result = await api.updateCheck().catch(() => null);
      if (result?.status !== "available") {
        $("update-banner").hidden = true;
        showStatus("Impossible de vérifier les mises à jour pour le moment.", 5000);
        return;
      }
    }
    installUpdate();
  });
  $("update-later").addEventListener("click", () => ($("update-banner").hidden = true));

  // rafraîchissement auto au retour du focus (fichiers modifiés ailleurs, commits en ligne de commande…)
  window.addEventListener("focus", () => {
    if (!state.busy && state.repoOpen && performance.now() - state.lastRefresh > 1000) {
      refreshAll({ showErrors: false, onlyIfChanged: true });
    }
  });
  setInterval(autoFetch, AUTO_FETCH_INTERVAL_MS);
  api.listen("close-deferred", () => showStatus("Fermeture dès que l'opération Git en cours est terminée…"));

  showPage("welcome");
  updateActionState();
  showStatus("Ouvre un dépôt pour commencer");
  if (info.startup.path) await openRepo(info.startup.path);
  setTimeout(() => checkForUpdates(false), 1500);
}

main().catch((error) => {
  document.body.textContent = `Démarrage impossible : ${errorText(error)}`;
});
