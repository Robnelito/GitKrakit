// Barre latérale en deux zones :
//   - Dépôts : espaces de travail et dépôts récents (dossiers sur disque) ;
//   - Branches et tags : Git Flow, branches locales/distantes et tags du
//     dépôt ouvert.
// Les dossiers que l'utilisateur referme dans la seconde zone sont mémorisés
// (et persistés) pour survivre aux rafraîchissements comme au redémarrage.

import { api, errorText } from "./api.js";
import { alertDialog, basename, confirmDialog, el, promptText, showMenu } from "./dom.js";
import { icon } from "./icons.js";

const PATH_SEPARATOR = "\u001f"; // un nom de branche avec « / » ne fabrique pas la clé d'un autre nœud

export function expansionKey(path) {
  return path.join(PATH_SEPARATOR);
}

function samePath(a, b) {
  const norm = (p) => String(p).replaceAll("/", "\\").replace(/\\+$/, "").toLowerCase();
  return norm(a) === norm(b);
}

const GF_KINDS = ["feature", "release", "hotfix"];

export class SidebarPanel {
  /**
   * @param {HTMLElement} root
   * @param {object} handlers onOpenRepo, onOpenNewInstance, onCheckout, onDeleteBranch,
   *   onMerge, onGitflowInit, onGitflowStart, onGitflowFinish, onCollapsedChange, onWorkspacesChanged
   */
  constructor(root, handlers, { workspaces, collapsed }) {
    this.handlers = handlers;
    this.workspaces = workspaces;
    this.collapsed = new Set(collapsed);
    this.repoOpen = false;
    this.activeRepo = null;
    this.refs = { local: [], remote: [], tags: [], ahead_behind: {} };
    this.currentBranch = "";
    this.gitflow = null;
    this.reposExpanded = new Map();

    this.filter = el("input", { type: "search", placeholder: "Rechercher", "aria-label": "Filtrer la barre latérale", spellcheck: "false" });
    this.filter.addEventListener("input", () => this.applyFilter());
    const filterBox = el("label", { class: "sidebar-filter", html: icon("search", 15) });
    filterBox.append(this.filter);

    this.reposTree = el("div", { class: "tree", role: "tree", "aria-label": "Dépôts et espaces de travail" });
    this.refsTree = el("div", { class: "tree", role: "tree", "aria-label": "Branches, tags et Git Flow" });
    this.reposZone = el("div", { class: "sidebar-zone repos" }, el("div", { class: "group-header section-title", text: "Dépôts" }), this.reposTree);
    const refsZone = el("div", { class: "sidebar-zone refs" }, el("div", { class: "group-header section-title", text: "Branches et tags" }), this.refsTree);
    const split = el("div", { class: "zone-splitter", role: "separator", "aria-orientation": "horizontal" });
    split.addEventListener("mousedown", (event) => this.startZoneResize(event));
    root.replaceChildren(filterBox, this.reposZone, split, refsZone);

    for (const tree of [this.reposTree, this.refsTree]) {
      tree.addEventListener("click", (event) => this.onClick(event));
      tree.addEventListener("dblclick", (event) => this.onDoubleClick(event));
      tree.addEventListener("contextmenu", (event) => this.onContextMenu(event, tree));
    }
    this.refresh();
  }

  // ------------------------------------------------------------------
  // Données
  // ------------------------------------------------------------------
  setWorkspaces(workspaces) {
    this.workspaces = workspaces;
    this.renderRepos();
    this.applyFilter();
  }

  setActiveRepo(path) {
    this.activeRepo = path;
    this.renderRepos();
    this.applyFilter();
  }

  updateRefs({ refs, currentBranch, gitflow }) {
    this.refs = refs;
    this.currentBranch = currentBranch;
    this.gitflow = gitflow;
    this.repoOpen = true;
    this.refresh();
  }

  setEnabled(enabled) {
    this.refsTree.inert = !enabled;
    this.refsTree.classList.toggle("disabled", !enabled);
  }

  refresh() {
    this.renderRepos();
    this.renderRefs();
    this.applyFilter();
  }

  // ------------------------------------------------------------------
  // Modèle des arbres
  // ------------------------------------------------------------------
  reposModel() {
    const repoItem = (path, kind) => ({
      label: basename(path) || path,
      kind,
      data: path,
      icon: "repo",
      tip: path,
      active: this.activeRepo != null && samePath(path, this.activeRepo),
    });
    const sections = [
      {
        label: "Espaces de travail",
        section: true,
        kind: "section-workspaces",
        count: this.workspaces.workspaces.length,
        children: this.workspaces.workspaces.map((ws) => ({
          label: ws.name,
          kind: "workspace",
          data: ws.name,
          icon: "workspace",
          children: ws.repos.map((path) => repoItem(path, "repo")),
        })),
      },
    ];
    if (this.workspaces.recent.length) {
      sections.push({
        label: "Récents",
        section: true,
        count: this.workspaces.recent.length,
        children: this.workspaces.recent.map((path) => repoItem(path, "recent")),
      });
    }
    return sections;
  }

  refsModel() {
    if (!this.repoOpen) {
      return [{ label: "Ouvre un dépôt pour voir ses branches", muted: true }];
    }
    const sections = [this.gitflowModel()];
    const remote = this.refs.remote.filter((name) => name.split("/").pop() !== "HEAD"); // alias symbolique
    sections.push(this.branchSection("Local", "local-branch", this.refs.local, true));
    sections.push(this.branchSection("Remote", "remote-branch", remote, false));
    sections.push(this.branchSection("Tags", "tag", this.refs.tags, false));
    return sections;
  }

  branchItem(label, fullName, kind, markCurrent) {
    const item = {
      label,
      kind,
      data: fullName,
      icon: kind === "tag" ? "tag" : "branch",
      iconTone: kind === "remote-branch" ? "lane-6" : null,
    };
    if (markCurrent) {
      if (fullName === this.currentBranch) {
        item.current = true;
        item.tip = `${fullName} — branche actuelle`;
      }
      item.badge = this.syncBadge(fullName);
    }
    return item;
  }

  branchSection(title, kind, names, markCurrent) {
    const root = { folders: new Map(), leaves: [] };
    for (const name of names) {
      const parts = name.split("/");
      let node = root;
      for (const part of parts.slice(0, -1)) {
        if (!node.folders.has(part)) node.folders.set(part, { folders: new Map(), leaves: [] });
        node = node.folders.get(part);
      }
      node.leaves.push([parts[parts.length - 1], name]);
    }
    const countLeaves = (node) =>
      node.leaves.length + [...node.folders.values()].reduce((sum, child) => sum + countLeaves(child), 0);
    const render = (node, path) => {
      const folders = [...node.folders.keys()].sort().map((key) => {
        const child = node.folders.get(key);
        const folderPath = [...path, key];
        return { label: key, count: countLeaves(child), muted: true, path: folderPath, children: render(child, folderPath) };
      });
      const leaves = [...node.leaves]
        .sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] < b[1] ? -1 : 1))
        .map(([label, full]) => this.branchItem(label, full, kind, markCurrent));
      return [...folders, ...leaves];
    };
    return { label: title, section: true, count: names.length, path: [title], children: render(root, [title]) };
  }

  gitflowModel() {
    const status = this.gitflow;
    if (!status) {
      return {
        label: "Git Flow",
        section: true,
        kind: "section-gitflow",
        path: ["Git Flow"],
        children: [{ label: "Initialiser Git Flow…", kind: "gitflow-init", accent: true }],
      };
    }
    const { config } = status;
    const children = [config.develop, config.main].map((branch) => this.branchItem(branch, branch, "local-branch", true));
    const groups = { feature: status.features, release: status.releases, hotfix: status.hotfixes };
    for (const kind of GF_KINDS) {
      const names = groups[kind];
      const prefix = config[`${kind}_prefix`];
      children.push({
        label: kind,
        count: names.length || null,
        muted: true,
        path: ["Git Flow", kind],
        children: names.map((name) => ({ ...this.branchItem(name, prefix + name, kind, true), data: name })),
      });
    }
    const total = status.features.length + status.releases.length + status.hotfixes.length;
    return { label: "Git Flow", section: true, kind: "section-gitflow", count: total, path: ["Git Flow"], children };
  }

  /** ↓N / ↑N quand la branche a divergé de son amont. */
  syncBadge(branch) {
    const [ahead, behind] = this.refs.ahead_behind?.[branch] ?? [0, 0];
    if (!ahead && !behind) return null;
    const parts = [];
    if (behind) parts.push(`↓${behind}`);
    if (ahead) parts.push(`↑${ahead}`);
    let tone, tip;
    if (behind && ahead) {
      tone = "lane-4";
      tip = `${behind} commit(s) à tirer, ${ahead} à pousser — la branche a divergé`;
    } else if (behind) {
      tone = "lane-2";
      tip = `${behind} commit(s) en retard sur l'amont — pull nécessaire`;
    } else {
      tone = "lane-0";
      tip = `${ahead} commit(s) en avance sur l'amont — push nécessaire`;
    }
    return { text: parts.join(" "), tone, tip };
  }

  // ------------------------------------------------------------------
  // Rendu
  // ------------------------------------------------------------------
  renderRepos() {
    const model = this.reposModel();
    const expanded = (node, path) => this.reposExpanded.get(expansionKey(path)) ?? true;
    this.reposTree.replaceChildren(...model.map((node) => this.renderNode(node, 0, [node.label], expanded, "repos")));
    this.reposTree.querySelector(".tree-row.active")?.scrollIntoView({ block: "nearest" });
  }

  renderRefs() {
    this.refsModelCache = this.refsModel();
    const expanded = (node) => !(node.path && this.collapsed.has(expansionKey(node.path)));
    this.refsTree.replaceChildren(
      ...this.refsModelCache.map((node) => this.renderNode(node, 0, [node.label], expanded, "refs")),
    );
  }

  renderNode(node, depth, path, isExpanded, treeName) {
    const isFolder = Boolean(node.children?.length); // sans enfant : ni flèche ni repli
    const open = isFolder && isExpanded(node, path);
    const wrapper = el("div", { class: "tree-node", role: "treeitem", "aria-expanded": isFolder ? String(open) : null });
    wrapper.model = node;
    wrapper.treePath = path;
    wrapper.treeName = treeName;

    const row = el("div", {
      class:
        "tree-row" +
        (node.section ? " section" : "") +
        (node.muted ? " muted" : "") +
        (node.accent ? " accent" : "") +
        (node.current || node.active ? " current" : "") +
        (node.active ? " active" : ""),
      title: node.tip ?? null,
      style: { paddingLeft: `${4 + depth * 14}px` },
    });
    const toggle = el("span", { class: "tree-toggle" + (open ? " open" : ""), html: isFolder ? icon("chevron", 12) : "" });
    row.append(toggle);
    if (node.icon) {
      const tone = node.current || node.active ? "accent" : node.iconTone ?? "muted";
      row.append(el("span", { class: `tree-icon tone-${tone}`, html: icon(node.icon, 15) }));
    }
    row.append(el("span", { class: "tree-label", text: node.label }));
    if (node.badge) {
      row.append(el("span", { class: `tree-badge tone-${node.badge.tone}`, text: node.badge.text, title: node.badge.tip }));
    } else if (node.count) {
      row.append(el("span", { class: "tree-count", text: String(node.count) }));
    }
    wrapper.append(row);

    if (isFolder) {
      const children = el("div", { class: "tree-children", role: "group", hidden: !open });
      for (const child of node.children ?? []) {
        children.append(this.renderNode(child, depth + 1, [...path, child.label], isExpanded, treeName));
      }
      wrapper.append(children);
    }
    return wrapper;
  }

  // ------------------------------------------------------------------
  // Filtre
  // ------------------------------------------------------------------
  applyFilter() {
    const needle = this.filter.value.trim().toLowerCase();
    const visit = (wrapper) => {
      const children = wrapper.querySelector(":scope > .tree-children");
      const kids = children ? [...children.children] : [];
      if (!kids.length) {
        const visible = !needle || wrapper.model.label.toLowerCase().includes(needle);
        wrapper.hidden = !visible;
        return visible;
      }
      let any = false;
      for (const kid of kids) if (visit(kid)) any = true;
      wrapper.hidden = !any;
      return any;
    };
    for (const tree of [this.reposTree, this.refsTree]) for (const node of tree.children) visit(node);
  }

  // ------------------------------------------------------------------
  // Repli des dossiers
  // ------------------------------------------------------------------
  toggle(wrapper) {
    const children = wrapper.querySelector(":scope > .tree-children");
    if (!children) return;
    const open = children.hidden;
    children.hidden = !open;
    wrapper.setAttribute("aria-expanded", String(open));
    wrapper.querySelector(":scope > .tree-row .tree-toggle")?.classList.toggle("open", open);
    if (wrapper.treeName === "repos") {
      this.reposExpanded.set(expansionKey(wrapper.treePath), open);
    } else {
      this.rememberRefsExpansion();
    }
  }

  /** Enregistre aussitôt les dossiers refermés (la fermeture de la fenêtre ne passe pas par un rafraîchissement). */
  rememberRefsExpansion() {
    const collapsed = new Set();
    let seenFolder = false;
    for (const wrapper of this.refsTree.querySelectorAll(".tree-node")) {
      const children = wrapper.querySelector(":scope > .tree-children");
      if (!children || !children.children.length || !wrapper.model.path) continue;
      seenFolder = true;
      if (children.hidden) collapsed.add(expansionKey(wrapper.model.path));
    }
    // un arbre sans dossier (dépôt fermé) ne dit rien des choix de l'utilisateur
    const same = collapsed.size === this.collapsed.size && [...collapsed].every((k) => this.collapsed.has(k));
    if (seenFolder && !same) {
      this.collapsed = collapsed;
      this.handlers.onCollapsedChange([...collapsed]);
    }
  }

  startZoneResize(event) {
    event.preventDefault();
    const startY = event.clientY;
    const start = this.reposZone.getBoundingClientRect().height;
    const move = (e) => {
      const height = Math.max(60, Math.min(window.innerHeight - 260, start + e.clientY - startY));
      this.reposZone.style.flexBasis = `${height}px`;
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

  // ------------------------------------------------------------------
  // Interactions
  // ------------------------------------------------------------------
  onClick(event) {
    const row = event.target.closest(".tree-row");
    if (!row) return;
    const wrapper = row.parentElement;
    if (event.target.closest(".tree-toggle") || !wrapper.model.kind || wrapper.model.section || wrapper.model.kind === "workspace") {
      if (wrapper.querySelector(":scope > .tree-children")) this.toggle(wrapper);
    }
  }

  gitflowFullName(kind, name) {
    return (this.gitflow?.config?.[`${kind}_prefix`] ?? `${kind}/`) + name;
  }

  onDoubleClick(event) {
    const row = event.target.closest(".tree-row");
    if (!row) return;
    const { kind, data } = row.parentElement.model;
    if (kind === "repo" || kind === "recent") this.handlers.onOpenRepo(data);
    else if (kind === "local-branch") this.handlers.onCheckout(data);
    else if (GF_KINDS.includes(kind)) this.handlers.onCheckout(this.gitflowFullName(kind, data));
    else if (kind === "gitflow-init") this.handlers.onGitflowInit();
  }

  mergeItem(source) {
    if (!this.currentBranch || source === this.currentBranch) return [];
    return [{ label: `Merge ${source} dans ${this.currentBranch}`, icon: "merge", action: () => this.handlers.onMerge(source) }];
  }

  onContextMenu(event, tree) {
    event.preventDefault();
    const wrapper = event.target.closest(".tree-node");
    const model = wrapper?.model;
    const kind = model?.kind;
    const data = model?.data;
    const h = this.handlers;
    let items;

    if (kind === "section-workspaces" || (!wrapper && tree === this.reposTree)) {
      items = [{ label: "Nouvel espace de travail…", icon: "plus", action: () => this.createWorkspace() }];
    } else if (kind === "workspace") {
      items = [
        { label: "Ajouter un dépôt…", icon: "plus", action: () => this.addRepo(data) },
        { label: "Renommer…", icon: "rename", action: () => this.renameWorkspace(data) },
        { label: "Supprimer l'espace", icon: "clear", action: () => this.deleteWorkspace(data) },
      ];
    } else if (kind === "repo") {
      const workspace = wrapper.parentElement.closest(".tree-node").model.data;
      items = [
        { label: "Ouvrir", icon: "open", action: () => h.onOpenRepo(data) },
        { label: "Retirer de l'espace", icon: "remove", action: () => this.edit(() => api.workspaceRemoveRepo(workspace, data)) },
      ];
    } else if (kind === "recent") {
      items = [
        { label: "Ouvrir", icon: "open", action: () => h.onOpenRepo(data) },
        { label: "Ouvrir dans une nouvelle instance", icon: "open", action: () => h.onOpenNewInstance(data) },
        { label: "Retirer des récents", icon: "remove", action: () => this.edit(() => api.recentRemove(data)) },
      ];
    } else if (kind === "local-branch") {
      items = [
        { label: "Checkout", icon: "checkout", action: () => h.onCheckout(data) },
        ...this.mergeItem(data),
        { label: "Supprimer la branche", icon: "clear", action: () => this.confirmDeleteBranch(data) },
      ];
    } else if (kind === "section-gitflow") {
      items = this.gitflow
        ? [
            { label: "Démarrer une feature…", icon: "plus", action: () => h.onGitflowStart("feature") },
            { label: "Démarrer une release…", icon: "plus", action: () => h.onGitflowStart("release") },
            { label: "Démarrer un hotfix…", icon: "plus", action: () => h.onGitflowStart("hotfix") },
            "-",
            { label: "Configurer Git Flow…", icon: "gitflow", action: () => h.onGitflowInit() },
          ]
        : [{ label: "Initialiser Git Flow…", icon: "gitflow", action: () => h.onGitflowInit() }];
    } else if (kind === "gitflow-init") {
      items = [{ label: "Initialiser Git Flow…", icon: "gitflow", action: () => h.onGitflowInit() }];
    } else if (GF_KINDS.includes(kind)) {
      const full = this.gitflowFullName(kind, data);
      const { main, develop } = this.gitflow.config;
      const finishLabel = {
        feature: `Terminer la feature (merge dans ${develop})`,
        release: `Terminer la release (merge ${main} + ${develop}, tag)`,
        hotfix: `Terminer le hotfix (merge ${main} + ${develop}, tag)`,
      }[kind];
      items = [
        { label: "Checkout", icon: "checkout", action: () => h.onCheckout(full) },
        ...this.mergeItem(full),
        { label: finishLabel, icon: "merge", action: () => h.onGitflowFinish(kind, data) },
        { label: "Supprimer la branche", icon: "clear", action: () => this.confirmDeleteBranch(full) },
      ];
    } else {
      return;
    }
    showMenu(items, event.clientX, event.clientY);
  }

  // ------------------------------------------------------------------
  // Espaces de travail
  // ------------------------------------------------------------------
  async edit(operation) {
    try {
      const workspaces = await operation();
      this.workspaces = workspaces;
      this.handlers.onWorkspacesChanged(workspaces);
    } catch (error) {
      await alertDialog({ title: "Espaces de travail", message: errorText(error) });
    }
    this.renderRepos();
    this.applyFilter();
  }

  async createWorkspace() {
    const name = await promptText({ title: "Nouvel espace de travail", label: "Nom :", okLabel: "Créer" });
    if (name != null) await this.edit(() => api.workspaceCreate(name));
  }

  async renameWorkspace(oldName) {
    const name = await promptText({ title: "Renommer l'espace", label: "Nouveau nom :", value: oldName, okLabel: "Renommer" });
    if (name != null) await this.edit(() => api.workspaceRename(oldName, name));
  }

  async addRepo(workspace) {
    const path = await api.pickDirectory();
    if (path) await this.edit(() => api.workspaceAddRepo(workspace, path));
  }

  async deleteWorkspace(name) {
    const ok = await confirmDialog({
      title: "Supprimer l'espace de travail",
      message: `Supprimer l'espace '${name}' ? (les dépôts sur disque ne sont pas touchés)`,
    });
    if (ok) await this.edit(() => api.workspaceDelete(name));
  }

  async confirmDeleteBranch(name) {
    const ok = await confirmDialog({ title: "Supprimer la branche", message: `Supprimer la branche locale '${name}' ?` });
    if (ok) this.handlers.onDeleteBranch(name);
  }
}
