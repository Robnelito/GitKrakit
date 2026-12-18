// Palettes inspirées de Notion : fonds chauds et neutres, séparateurs à peine
// visibles, un seul bleu d'accent et les teintes de tags (vert, bleu, orange,
// rose, violet, jaune, marron, rouge) pour les statuts et les branches.

export const THEME_SYSTEM = "system";
export const THEME_LIGHT = "light";
export const THEME_DARK = "dark";
export const THEME_MODES = [THEME_SYSTEM, THEME_LIGHT, THEME_DARK];

const COLOR_KEYS = [
  "bg", "panel", "surface", "border", "text",
  "muted", "highlight", "accent", "accent-dim", "accent-soft",
];

const DARK = {
  colors: ["#191919", "#202020", "#2c2c2c", "#2f2f2f", "#d4d4d4",
           "#9b9b9b", "#ffffff", "#2383e2", "#0077d4", "#1b2e41"],
  extra: { elevated: "#252525", input: "#252525", scroll: "#474747" },
  status: {
    modified: "#ca9849", added: "#529e72", deleted: "#df5452",
    renamed: "#379ad3", copied: "#379ad3", untracked: "#9b9b9b",
    conflict: "#c77d48", typechange: "#ca9849",
  },
  lanes: ["#529e72", "#379ad3", "#c77d48", "#d15796", "#9d68d3", "#ca9849", "#ba856f", "#df5452"],
};

const LIGHT = {
  colors: ["#ffffff", "#f7f7f5", "#ececeb", "#e9e9e7", "#37352f",
           "#787774", "#ffffff", "#2383e2", "#0077d4", "#e0eefb"],
  extra: { elevated: "#ffffff", input: "#f7f6f3", scroll: "#d3d1cb" },
  status: {
    modified: "#cb912f", added: "#448361", deleted: "#d44c47",
    renamed: "#337ea9", copied: "#337ea9", untracked: "#787774",
    conflict: "#d9730d", typechange: "#cb912f",
  },
  lanes: ["#448361", "#337ea9", "#d9730d", "#c14c8a", "#9065b0", "#cb912f", "#9f6b53", "#d44c47"],
};

// BACKGROUND, PANEL_BG, SURFACE, BORDER : part de teinte des instances secondaires
const SURFACE_TINT_RATIOS = [0.08, 0.08, 0.10, 0.14];

let active = DARK;
let instanceHue = null;

// ---- couleurs (équivalent de QColor : HSL sur 0-359 / 0-255) ----
function hexToRgb(hex) {
  const value = parseInt(hex.slice(1), 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function rgbToHex([r, g, b]) {
  return "#" + [r, g, b].map((c) => Math.round(c).toString(16).padStart(2, "0")).join("");
}

function rgbToHsl([r, g, b]) {
  r /= 255; g /= 255; b /= 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h;
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return [h * 60, s, l];
}

function hslToRgb([h, s, l]) {
  if (s === 0) return [l * 255, l * 255, l * 255];
  const hue2rgb = (p, q, t) => {
    if (t < 0) t += 1;
    if (t > 1) t -= 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const hk = h / 360;
  return [hue2rgb(p, q, hk + 1 / 3) * 255, hue2rgb(p, q, hk) * 255, hue2rgb(p, q, hk - 1 / 3) * 255];
}

function blend(color, tint, ratio) {
  const base = hexToRgb(color);
  return rgbToHex(base.map((c, i) => c + (tint[i] - c) * ratio));
}

function withHue(color, hue) {
  const [, s, l] = rgbToHsl(hexToRgb(color));
  return rgbToHex(hslToRgb([hue, s, l]));
}

function tinted(palette, hue) {
  const colors = [...palette.colors];
  const tint = hslToRgb([hue, 180 / 255, 130 / 255]);
  SURFACE_TINT_RATIOS.forEach((ratio, index) => {
    colors[index] = blend(colors[index], tint, ratio);
  });
  for (const index of [7, 8, 9]) colors[index] = withHue(colors[index], hue); // accents
  return { ...palette, colors };
}

// ---- API ----
export function setInstanceHue(hue) {
  instanceHue = hue == null ? null : ((hue % 360) + 360) % 360;
}

export function systemUsesDarkMode() {
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function resolveThemeMode(mode, systemDark) {
  const requested = THEME_MODES.includes(mode) ? mode : THEME_SYSTEM;
  if (requested === THEME_SYSTEM) return systemDark ? THEME_DARK : THEME_LIGHT;
  return requested;
}

/** Applique le mode demandé ; retourne le mode effectif (clair/sombre). */
export function applyTheme(mode) {
  const effective = resolveThemeMode(mode, systemUsesDarkMode());
  let palette = effective === THEME_DARK ? DARK : LIGHT;
  if (instanceHue != null) palette = tinted(palette, instanceHue);
  active = palette;

  const style = document.documentElement.style;
  COLOR_KEYS.forEach((key, index) => style.setProperty(`--${key}`, palette.colors[index]));
  style.setProperty("--elevated", palette.extra.elevated);
  style.setProperty("--input", palette.extra.input);
  style.setProperty("--scroll", palette.extra.scroll);
  for (const [status, color] of Object.entries(palette.status)) {
    style.setProperty(`--st-${status}`, color);
  }
  palette.lanes.forEach((color, index) => style.setProperty(`--lane-${index}`, color));
  document.documentElement.dataset.theme = effective;
  return effective;
}

export function laneColor(lane) {
  return active.lanes[lane % active.lanes.length];
}

export function lanePalette(index) {
  return active.lanes[index];
}

export function statusColor(status) {
  return active.status[status] ?? active.colors[5];
}

export function color(name) {
  return active.colors[COLOR_KEYS.indexOf(name)];
}

export function syntaxColors() {
  return {
    comment: active.colors[5],
    string: active.lanes[5],
    number: active.lanes[6],
    decorator: active.lanes[2],
    keyword: active.lanes[4],
  };
}
