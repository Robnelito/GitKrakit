// Visionneuse de diff côte à côte : deux colonnes (ancien/nouveau) avec
// numéros de ligne, suppressions à gauche, ajouts à droite, lignes
// remplacées colorées des deux côtés, séparateur par hunk.
//
// Liste virtualisée à hauteur de ligne fixe : seules les lignes visibles
// existent dans le DOM, le coût ne dépend pas de la taille du diff.

import { el } from "./dom.js";
import { detectLanguage, highlightSpans } from "./syntax.js";

const ROW_HEIGHT = 20;
const OVERSCAN = 20;
const TAB = "    ";

export class DiffPanel {
  /** @param {{ onBack: () => void }} handlers */
  constructor(root, handlers) {
    this.rows = [];
    this.language = null;
    this.back = el("button", { class: "ghost", type: "button", onClick: handlers.onBack });
    this.titleLabel = el("span", { class: "diff-title mono muted selectable" });
    this.summary = el("span", { class: "diff-summary muted" });
    this.spacer = el("div", { class: "diff-spacer" });
    this.window = el("div", { class: "diff-window" });
    this.scroller = el("div", { class: "diff-scroll" }, this.spacer, this.window);
    this.scroller.addEventListener("scroll", () => this.renderVisible());
    new ResizeObserver(() => this.renderVisible()).observe(this.scroller);
    root.replaceChildren(
      el("div", { class: "diff-header" }, this.back),
      el("div", { class: "diff-title-row" }, this.titleLabel, this.summary),
      this.scroller,
    );
  }

  setBackButton(html) {
    this.back.innerHTML = html;
  }

  /** `view` : DiffView renvoyée par Rust (rows, added, deleted, has_changes). */
  show(title, view, filePath = "") {
    this.titleLabel.textContent = title;
    this.summary.textContent = view.has_changes ? `+${view.added}  −${view.deleted}` : "";
    this.rows = view.rows;
    this.language = filePath ? detectLanguage(filePath) : null;
    this.cache = new Map();
    this.spacer.style.height = `${this.rows.length * ROW_HEIGHT}px`;
    this.scroller.scrollTop = 0;
    this.lastRange = null;
    this.renderVisible();
  }

  /** Nouvelle palette : coloration recalculée sans perdre le défilement. */
  applyTheme() {
    this.cache = new Map();
    this.lastRange = null;
    this.renderVisible();
  }

  renderVisible() {
    if (!this.rows.length) {
      this.window.replaceChildren();
      return;
    }
    const top = this.scroller.scrollTop;
    const height = this.scroller.clientHeight || 600;
    const first = Math.max(0, Math.floor(top / ROW_HEIGHT) - OVERSCAN);
    const last = Math.min(this.rows.length, Math.ceil((top + height) / ROW_HEIGHT) + OVERSCAN);
    const key = `${first}:${last}`;
    if (key === this.lastRange) return;
    this.lastRange = key;

    const fragment = document.createDocumentFragment();
    for (let index = first; index < last; index++) fragment.append(this.renderRow(index));
    this.window.style.transform = `translateY(${first * ROW_HEIGHT}px)`;
    this.window.replaceChildren(fragment);
  }

  renderRow(index) {
    const row = this.rows[index];
    if (row.kind === "hunk" || row.kind === "info") {
      return el("div", { class: `diff-row ${row.kind}`, text: row.label });
    }
    const left = row.kind === "del" || row.kind === "mod";
    const right = row.kind === "add" || row.kind === "mod";
    return el(
      "div",
      { class: "diff-row lines" },
      el("span", { class: "line-no" + (left ? " del" : ""), text: row.old_no ?? "" }),
      this.code(index, "old", row.old_text, left ? "del" : ""),
      el("span", { class: "line-no" + (right ? " add" : ""), text: row.new_no ?? "" }),
      this.code(index, "new", row.new_text, right ? "add" : ""),
    );
  }

  code(index, side, text, tone) {
    const cell = el("span", { class: "code" + (tone ? ` ${tone}` : "") });
    if (!text) return cell;
    const key = `${index}:${side}`;
    let spans = this.cache.get(key);
    if (!spans) {
      spans = highlightSpans(text, this.language);
      this.cache.set(key, spans);
    }
    for (const [segment, color] of spans) {
      const piece = segment.replaceAll("\t", TAB);
      if (color) cell.append(el("span", { style: { color }, text: piece }));
      else cell.append(piece);
    }
    return cell;
  }
}
