// Coloration syntaxique légère pour la vue de diff : langage détecté par
// extension, puis surlignage par expressions régulières. Chaque ligne est
// traitée isolément (pas d'état entre lignes) : compromis voulu pour rester
// simple et rapide.

import { syntaxColors } from "./theme.js";

const words = (text) => text.split(/\s+/).filter(Boolean);

const PY = words("def class import from return if elif else for while in not and or is None True False try except finally with as pass break continue lambda yield global nonlocal assert del raise async await self cls");
const JS = words("function return if else for while var let const class extends new this import export from default try catch finally throw typeof instanceof in of async await yield null undefined true false break continue switch case do void delete static get set super");
const TS_EXTRA = words("interface type enum implements namespace declare readonly public private protected abstract");
const JAVA = words("public private protected class interface extends implements new return if else for while do try catch finally throw throws import package static final void int long short byte boolean char float double this super null true false switch case break continue abstract synchronized volatile enum instanceof");
const C = words("int long short char float double void struct union enum typedef return if else for while do switch case break continue static const unsigned signed sizeof goto default extern volatile register auto");
const CPP = [...C, ...words("class public private protected new delete this namespace using template typename virtual override try catch throw nullptr true false bool auto constexpr friend operator inline")];
const CSHARP = [...CPP, ...words("var string object null using namespace get set async await foreach in is as readonly internal sealed partial yield")];
const GO = words("func package import return if else for range switch case default break continue var const type struct interface map chan go defer select nil true false fallthrough goto");
const RUST = words("fn let mut return if else for in while loop match struct enum impl trait pub use mod crate self Self true false break continue as where move ref static const dyn async await unsafe");
const PHP = words("function return if else elseif for foreach while do switch case break continue class interface extends implements new public private protected static const namespace use try catch finally throw echo print array null true false this abstract final trait match fn");
const RUBY = words("def end class module return if elsif else unless for while until do case when break next require require_relative include extend attr_accessor attr_reader attr_writer true false nil self yield begin rescue ensure raise then lambda proc");
const SQL = words("select from where insert into values update set delete join inner left right outer on group by order having as and or not null is in like limit create table alter drop primary key foreign references index distinct union all case when then end exists");
const KOTLIN = words("fun val var return if else for while do when class interface object package import is in as null true false override private public protected internal companion data sealed enum try catch finally throw suspend");
const SWIFT = words("func var let return if else for while switch case default class struct enum protocol extension import guard defer true false nil self Self try catch throw init deinit static private public internal fileprivate open");
const SHELL = words("if then else elif fi for while do done case esac function return exit export local echo in");

const LANGUAGES = {
  python: { keywords: PY, comment: "#" },
  javascript: { keywords: JS, comment: "//", extra: ["`"] },
  typescript: { keywords: [...JS, ...TS_EXTRA], comment: "//", extra: ["`"] },
  java: { keywords: JAVA, comment: "//" },
  c: { keywords: C, comment: "//" },
  cpp: { keywords: CPP, comment: "//" },
  csharp: { keywords: CSHARP, comment: "//" },
  go: { keywords: GO, comment: "//" },
  rust: { keywords: RUST, comment: "//" },
  php: { keywords: PHP, comment: "//" },
  ruby: { keywords: RUBY, comment: "#" },
  sql: { keywords: SQL, comment: "--", caseInsensitive: true },
  kotlin: { keywords: KOTLIN, comment: "//" },
  swift: { keywords: SWIFT, comment: "//" },
  shell: { keywords: SHELL, comment: "#" },
  yaml: { keywords: [], comment: "#" },
  json: { keywords: ["true", "false", "null"] },
  css: { keywords: [] },
};

const EXTENSIONS = {
  py: "python", pyw: "python",
  js: "javascript", jsx: "javascript", mjs: "javascript", cjs: "javascript",
  ts: "typescript", tsx: "typescript",
  java: "java",
  c: "c", h: "c",
  cpp: "cpp", hpp: "cpp", cc: "cpp", cxx: "cpp", hh: "cpp",
  cs: "csharp",
  go: "go",
  rs: "rust",
  php: "php",
  rb: "ruby",
  sql: "sql",
  kt: "kotlin", kts: "kotlin",
  swift: "swift",
  sh: "shell", bash: "shell", zsh: "shell",
  yml: "yaml", yaml: "yaml",
  json: "json",
  css: "css", scss: "css", less: "css",
};

const escapeRegex = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const compiled = new Map();

export function detectLanguage(path) {
  const name = String(path).split(/[\\/]/).pop() ?? "";
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return null;
  return EXTENSIONS[name.slice(dot + 1).toLowerCase()] ?? null;
}

function pattern(language) {
  if (compiled.has(language)) return compiled.get(language);
  const spec = LANGUAGES[language];
  if (!spec) return null;
  const parts = [];
  if (spec.comment) parts.push(`(?<comment>${escapeRegex(spec.comment)}.*$)`);
  let strings = String.raw`"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'`;
  for (const delim of spec.extra ?? []) {
    const d = escapeRegex(delim);
    strings += `|${d}(?:\\\\.|[^${d}\\\\])*${d}`;
  }
  parts.push(`(?<string>${strings})`);
  parts.push(String.raw`(?<number>\b\d+\.?\d*\b)`);
  parts.push(String.raw`(?<decorator>@\w+)`);
  if (spec.keywords.length) {
    const sorted = [...new Set(spec.keywords)].sort((a, b) => b.length - a.length).map(escapeRegex);
    parts.push(`(?<keyword>\\b(?:${sorted.join("|")})\\b)`);
  }
  const regex = new RegExp(parts.join("|"), spec.caseInsensitive ? "gi" : "g");
  compiled.set(language, regex);
  return regex;
}

/** Découpe `text` en segments [texte, couleur|null]. */
export function highlightSpans(text, language) {
  const regex = language ? pattern(language) : null;
  if (!regex || !text) return text ? [[text, null]] : [];
  const colors = syntaxColors();
  const spans = [];
  let last = 0;
  regex.lastIndex = 0;
  for (const match of text.matchAll(regex)) {
    if (match[0] === "") continue;
    if (match.index > last) spans.push([text.slice(last, match.index), null]);
    const group = Object.entries(match.groups).find(([, value]) => value !== undefined)?.[0];
    spans.push([match[0], colors[group] ?? null]);
    last = match.index + match[0].length;
  }
  if (last < text.length) spans.push([text.slice(last), null]);
  return spans;
}
