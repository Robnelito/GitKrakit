// Panneau de staging : fichiers non indexés / indexés, message et bouton de
// commit. Vue « muette » : elle signale les actions, la fenêtre principale
// les exécute.

import { button, el } from "./dom.js";
import { FileList } from "./filelist.js";

export class StagingPanel {
  /**
   * @param {HTMLElement} root
   * @param {{ onStage, onUnstage, onCommit, onDiff, onGenerate }} handlers
   */
  constructor(root, handlers) {
    this.handlers = handlers;
    this.agents = [];

    this.unstagedLabel = el("span", { class: "section-title", text: "Modifications · 0" });
    this.stageAllBtn = button("Tout indexer", { iconName: "forward", className: "compact", onClick: () => this.emitAll(this.unstaged, handlers.onStage) });
    this.unstaged = new FileList({
      label: "Fichiers non indexés",
      onActivate: (path) => handlers.onDiff(path, false),
      onSelectionChange: () => this.updateButtons(),
    });
    this.stageBtn = button("Indexer la sélection", { iconName: "forward", onClick: () => this.emitSelected(this.unstaged, handlers.onStage) });

    this.stagedLabel = el("span", { class: "section-title", text: "Prêts à committer · 0" });
    this.unstageAllBtn = button("Tout retirer", { iconName: "back", className: "compact", onClick: () => this.emitAll(this.staged, handlers.onUnstage) });
    this.staged = new FileList({
      label: "Fichiers indexés",
      onActivate: (path) => handlers.onDiff(path, true),
      onSelectionChange: () => this.updateButtons(),
    });
    this.unstageBtn = button("Retirer la sélection", { iconName: "back", onClick: () => this.emitSelected(this.staged, handlers.onUnstage) });

    this.message = el("textarea", {
      class: "commit-message",
      placeholder: "Résume clairement la modification…",
      "aria-label": "Message du commit",
      spellcheck: "true",
      rows: "4",
    });
    this.message.addEventListener("input", () => this.updateButtons());
    this.message.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        if (!this.commitBtn.disabled) this.commitBtn.click();
      }
    });

    this.agentSelect = el("select", { "aria-label": "Agent ACP pour le message de commit" });
    this.generateBtn = button("Générer via ACP", {
      iconName: "sparkles",
      onClick: () => {
        if (this.agentSelect.value) handlers.onGenerate(this.agentSelect.value);
      },
    });
    this.commitBtn = button("Créer le commit", {
      iconName: "commit",
      className: "primary wide",
      title: "Créer le commit (Ctrl+Entrée)",
      onClick: () => handlers.onCommit(this.message.value.trim()),
    });

    root.replaceChildren(
      el("div", { class: "list-header" }, this.unstagedLabel, this.stageAllBtn),
      this.unstaged.node,
      this.stageBtn,
      el("div", { class: "list-header spaced" }, this.stagedLabel, this.unstageAllBtn),
      this.staged.node,
      this.unstageBtn,
      el("div", { class: "list-header spaced" }, el("span", { class: "section-title", text: "Message du commit" })),
      this.message,
      el("div", { class: "row" }, this.agentSelect, this.generateBtn),
      this.commitBtn,
    );
    this.root = root;
    this.updateButtons();
  }

  update(staged, unstaged) {
    this.staged.setFiles(staged);
    this.unstaged.setFiles(unstaged);
    this.stagedLabel.textContent = `Prêts à committer · ${staged.length}`;
    this.unstagedLabel.textContent = `Modifications · ${unstaged.length}`;
    this.updateButtons();
  }

  /** Agents ACP activés : [{ id, label }]. Garde le choix courant si possible. */
  setAgents(agents) {
    const previous = this.agentSelect.value;
    this.agents = agents;
    this.agentSelect.replaceChildren(...agents.map((a) => el("option", { value: a.id, text: a.label })));
    if (agents.some((a) => a.id === previous)) this.agentSelect.value = previous;
    this.agentSelect.disabled = agents.length === 0;
    this.generateBtn.title = agents.length
      ? "Analyser uniquement le diff indexé et proposer un message Conventional Commit"
      : "Active au moins un agent ACP dans Fichier > Préférences…";
    this.updateButtons();
  }

  clearMessage() {
    this.message.value = "";
    this.updateButtons();
  }

  setMessage(text) {
    this.message.value = text;
    this.message.focus();
    this.message.select();
    this.updateButtons();
  }

  setEnabled(enabled) {
    this.root.classList.toggle("disabled", !enabled);
    this.root.inert = !enabled;
  }

  updateButtons() {
    this.stageBtn.disabled = this.unstaged.selectedPaths().length === 0;
    this.unstageBtn.disabled = this.staged.selectedPaths().length === 0;
    this.stageAllBtn.disabled = this.unstaged.count === 0;
    this.unstageAllBtn.disabled = this.staged.count === 0;
    const hasMessage = this.message.value.trim().length > 0;
    this.commitBtn.disabled = !(this.staged.count > 0 && hasMessage);
    this.generateBtn.disabled = !(this.staged.count > 0 && this.agents.length > 0);
  }

  emitSelected(list, handler) {
    const paths = list.selectedPaths();
    if (paths.length) handler(paths);
  }

  emitAll(list, handler) {
    const paths = list.allPaths();
    if (paths.length) handler(paths);
  }
}
