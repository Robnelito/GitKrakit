// Mini-terminal git intégré (panneau du bas) : la sous-commande saisie est
// découpée côté Rust puis exécutée sur le dépôt ouvert.

import { api, errorText } from "./api.js";
import { button, el } from "./dom.js";

export class TerminalPanel {
  /** @param {{ onRun: (args: string[]) => void }} handlers */
  constructor(root, handlers) {
    this.root = root;
    this.handlers = handlers;
    this.output = el("pre", { class: "terminal-output", "aria-live": "polite", "aria-label": "Sortie du terminal" });
    this.input = el("input", {
      type: "text",
      class: "terminal-input",
      placeholder: 'ex: status, log --oneline -5, commit -m "mon message"',
      "aria-label": "Sous-commande Git",
      spellcheck: "false",
    });
    this.input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") this.submit();
    });
    const run = button("Exécuter", { iconName: "run", onClick: () => this.submit() });
    const clear = button("Effacer", { iconName: "clear", onClick: () => (this.output.textContent = "") });
    const close = button("", { iconName: "close", className: "ghost icon-only", title: "Masquer le terminal", onClick: () => this.setVisible(false) });
    root.replaceChildren(
      el("div", { class: "terminal-title" }, el("span", { text: "Terminal git intégré" }), close),
      this.output,
      el("div", { class: "row" }, el("span", { class: "mono muted", text: "git" }), this.input, run, clear),
    );
  }

  get visible() {
    return !this.root.hidden;
  }

  setVisible(visible) {
    this.root.hidden = !visible;
    if (visible) this.input.focus();
  }

  setEnabled(enabled) {
    this.root.inert = !enabled;
  }

  append(text) {
    this.output.textContent += (this.output.textContent ? "\n" : "") + text;
    this.output.scrollTop = this.output.scrollHeight;
  }

  async submit() {
    const raw = this.input.value.trim();
    if (!raw) return;
    this.append(`$ git ${raw}`);
    let args;
    try {
      args = await api.splitCommand(raw);
    } catch (error) {
      this.append(`Erreur: ${errorText(error)}`);
      return;
    }
    this.input.value = "";
    this.handlers.onRun(args);
  }
}
