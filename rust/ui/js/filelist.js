// Liste de fichiers avec pastille de statut. Sélection étendue : clic,
// Ctrl+clic (ajout/retrait) et Maj+clic (plage).

import { el } from "./dom.js";
import { statusBadge } from "./icons.js";

export class FileList {
  /**
   * @param {{ label: string, multi?: boolean, onActivate?: (path: string) => void, onSelectionChange?: () => void }} options
   */
  constructor({ label, multi = true, onActivate, onSelectionChange }) {
    this.multi = multi;
    this.onActivate = onActivate;
    this.onSelectionChange = onSelectionChange;
    this.files = [];
    this.selected = new Set();
    this.anchor = null;
    this.node = el("div", { class: "file-list", role: "listbox", "aria-label": label, "aria-multiselectable": multi ? "true" : null, tabindex: "0" });
    this.node.addEventListener("click", (event) => this.onClick(event));
  }

  setFiles(files) {
    const previous = this.selected;
    this.files = files;
    const paths = new Set(files.map((f) => f.path));
    this.selected = new Set([...previous].filter((p) => paths.has(p)));
    this.render();
    if (previous.size !== this.selected.size) this.onSelectionChange?.();
  }

  render() {
    const fragment = document.createDocumentFragment();
    for (const file of this.files) {
      const item = el("div", {
        class: "file-item" + (this.selected.has(file.path) ? " selected" : ""),
        role: "option",
        "aria-selected": String(this.selected.has(file.path)),
        title: file.path,
        dataset: { path: file.path },
      });
      item.innerHTML = statusBadge(file.status);
      item.append(el("span", { class: "file-path", text: file.path }));
      fragment.append(item);
    }
    this.node.replaceChildren(fragment);
  }

  onClick(event) {
    const item = event.target.closest(".file-item");
    if (!item) return;
    const path = item.dataset.path;
    const index = this.files.findIndex((f) => f.path === path);
    if (this.multi && event.shiftKey && this.anchor != null) {
      const start = this.files.findIndex((f) => f.path === this.anchor);
      const [from, to] = start < index ? [start, index] : [index, start];
      if (!(event.ctrlKey || event.metaKey)) this.selected.clear();
      for (let i = from; i <= to; i++) this.selected.add(this.files[i].path);
    } else if (this.multi && (event.ctrlKey || event.metaKey)) {
      if (this.selected.has(path)) this.selected.delete(path);
      else this.selected.add(path);
      this.anchor = path;
    } else {
      this.selected = new Set([path]);
      this.anchor = path;
    }
    this.render();
    this.onSelectionChange?.();
    this.onActivate?.(path);
  }

  selectedPaths() {
    return this.files.filter((f) => this.selected.has(f.path)).map((f) => f.path);
  }

  allPaths() {
    return this.files.map((f) => f.path);
  }

  get count() {
    return this.files.length;
  }
}
