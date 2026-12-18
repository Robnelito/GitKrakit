// Petits outils DOM : création d'éléments, menus (déroulants et contextuels)
// et boîtes de dialogue modales.

import { icon } from "./icons.js";

export function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value == null || value === false) continue;
    if (key === "class") node.className = value;
    else if (key === "html") node.innerHTML = value;
    else if (key === "text") node.textContent = value;
    else if (key === "dataset") Object.assign(node.dataset, value);
    else if (key === "style") {
      for (const [prop, val] of Object.entries(value)) {
        if (prop.startsWith("--")) node.style.setProperty(prop, val);
        else node.style[prop] = val;
      }
    }
    else if (key.startsWith("on")) node.addEventListener(key.slice(2).toLowerCase(), value);
    else if (value === true) node.setAttribute(key, "");
    else node.setAttribute(key, value);
  }
  for (const child of children.flat()) {
    if (child == null || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

/** Bouton avec icône et libellé optionnel. */
export function button(label, { iconName, className = "", title, onClick, iconSize = 16 } = {}) {
  const node = el("button", { class: className, title, type: "button", onClick });
  node.innerHTML = (iconName ? icon(iconName, iconSize) : "") + (label ? `<span>${escapeHtml(label)}</span>` : "");
  if (!label && title) node.setAttribute("aria-label", title);
  return node;
}

export function escapeHtml(text) {
  return String(text)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export function basename(path) {
  const parts = String(path).split(/[\\/]+/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : String(path);
}

export function formatDate(timestamp) {
  const d = new Date(timestamp * 1000);
  const pad = (n) => String(n).padStart(2, "0");
  return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()} @ ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

// ----------------------------------------------------------------------
// Menus
// ----------------------------------------------------------------------
const overlay = () => document.getElementById("overlay");
let openMenu = null;

export function closeMenu() {
  if (openMenu) {
    openMenu.remove();
    openMenu = null;
  }
}

/**
 * Affiche un menu à la position donnée. `items` : { label, icon, action,
 * disabled, checked, shortcut } ou "-" pour un séparateur.
 */
export function showMenu(items, x, y) {
  closeMenu();
  const menu = el("div", { class: "menu", role: "menu" });
  for (const item of items) {
    if (item === "-") {
      menu.append(el("div", { class: "menu-separator", role: "separator" }));
      continue;
    }
    const entry = el("button", {
      class: "menu-item" + (item.checked ? " checked" : ""),
      role: item.checked === undefined ? "menuitem" : "menuitemradio",
      "aria-checked": item.checked === undefined ? null : String(Boolean(item.checked)),
      disabled: item.disabled,
      type: "button",
    });
    entry.innerHTML =
      `<span class="menu-icon">${item.icon ? icon(item.icon, 16) : ""}</span>` +
      `<span class="menu-label">${escapeHtml(item.label)}</span>` +
      (item.shortcut ? `<span class="menu-shortcut">${escapeHtml(item.shortcut)}</span>` : "");
    entry.addEventListener("click", (event) => {
      event.stopPropagation();
      closeMenu();
      item.action?.();
    });
    menu.append(entry);
  }
  overlay().append(menu);
  const { innerWidth, innerHeight } = window;
  const rect = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - rect.width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - rect.height - 4))}px`;
  openMenu = menu;
  menu.querySelector("button:not([disabled])")?.focus({ preventScroll: true });
  return menu;
}

/** Menu déroulant sous un élément. */
export function dropdown(anchor, items) {
  const rect = anchor.getBoundingClientRect();
  return showMenu(items, rect.left, rect.bottom + 2);
}

document.addEventListener("mousedown", (event) => {
  if (openMenu && !openMenu.contains(event.target)) closeMenu();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeMenu();
});
window.addEventListener("blur", closeMenu);
window.addEventListener("resize", closeMenu);

// ----------------------------------------------------------------------
// Boîtes de dialogue
// ----------------------------------------------------------------------
/**
 * Ouvre une boîte modale. `build(body, close)` remplit le corps ; la
 * promesse se résout avec la valeur passée à `close` (null si annulée).
 */
export function modal({ title, build, buttons, width = 420 }) {
  return new Promise((resolve) => {
    closeMenu();
    const backdrop = el("div", { class: "backdrop" });
    const dialog = el("div", { class: "dialog", role: "dialog", "aria-modal": "true", "aria-label": title });
    dialog.style.width = `${width}px`;
    const body = el("div", { class: "dialog-body" });
    const footer = el("div", { class: "dialog-buttons" });
    const previousFocus = document.activeElement;

    const close = (value) => {
      backdrop.remove();
      document.removeEventListener("keydown", onKey, true);
      previousFocus?.focus?.({ preventScroll: true });
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        close(null);
      } else if (event.key === "Enter" && event.target.tagName !== "TEXTAREA" && event.target.tagName !== "BUTTON") {
        const primary = footer.querySelector("button.primary:not([disabled])");
        if (primary) {
          event.preventDefault();
          primary.click();
        }
      }
    };

    dialog.append(el("h2", { class: "dialog-title", text: title }), body, footer);
    const controls = build?.(body, close) ?? {};
    for (const spec of buttons(close, controls)) {
      const node = el("button", {
        class: spec.primary ? "primary" : spec.danger ? "danger" : "",
        type: "button",
        text: spec.label,
        onClick: spec.onClick,
      });
      spec.ref?.(node);
      footer.append(node);
    }
    backdrop.append(dialog);
    overlay().append(backdrop);
    document.addEventListener("keydown", onKey, true);
    (dialog.querySelector("input, select, textarea") ?? footer.querySelector("button.primary") ?? footer.querySelector("button"))?.focus();
  });
}

/** Saisie d'un texte ; `dashSpaces` remplace les espaces par « - » (noms de ref). */
export function promptText({ title, label, value = "", okLabel = "OK", dashSpaces = false }) {
  return modal({
    title,
    build(body) {
      const input = el("input", { type: "text", value, spellcheck: "false", "aria-label": label });
      if (dashSpaces) {
        input.addEventListener("input", () => {
          if (!input.value.includes(" ")) return;
          const pos = input.selectionStart;
          input.value = input.value.replaceAll(" ", "-");
          input.setSelectionRange(pos, pos);
        });
      }
      body.append(el("label", { class: "field" }, el("span", { text: label }), input));
      setTimeout(() => input.select(), 0);
      return { input };
    },
    buttons: (close, { input }) => [
      { label: "Annuler", onClick: () => close(null) },
      {
        label: okLabel,
        primary: true,
        onClick: () => close(dashSpaces ? input.value.replaceAll(" ", "-") : input.value),
      },
    ],
  });
}

export function confirmDialog({ title, message, okLabel = "Oui", cancelLabel = "Non", danger = false }) {
  return modal({
    title,
    build(body) {
      body.append(el("p", { class: "dialog-message", text: message }));
    },
    buttons: (close) => [
      { label: cancelLabel, onClick: () => close(false) },
      { label: okLabel, primary: !danger, danger, onClick: () => close(true) },
    ],
  }).then(Boolean);
}

export function alertDialog({ title, message }) {
  return modal({
    title,
    width: 480,
    build(body) {
      body.append(el("pre", { class: "dialog-message error", text: message }));
    },
    buttons: (close) => [{ label: "OK", primary: true, onClick: () => close(true) }],
  });
}
