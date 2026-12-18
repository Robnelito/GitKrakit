// Graphe de commits façon GitKraken : chaque commit occupe une ligne pleine
// largeur découpée en colonnes — pastilles branche/tag, lanes du graphe,
// message, date. Les colonnes Références et Graphe se redimensionnent en
// faisant glisser les séparateurs de l'en-tête.

import { el, formatDate, showMenu } from "./dom.js";
import { laneColor } from "./theme.js";

const ROW_HEIGHT = 30;
const LANE_WIDTH = 18;
const GRAPH_LEFT_PADDING = 14;
const GRAPH_RIGHT_PADDING = 10;
const NODE_RADIUS = 4.5;
const MERGE_NODE_RADIUS = 5;
const MIN_REF_COL_WIDTH = 70;
const MIN_GRAPH_COL_WIDTH = 50;
const MAX_VISIBLE_REFS = 2;
const SVG_NS = "http://www.w3.org/2000/svg";

function connectionPath(x0, y0, x1, y1) {
  if (Math.abs(x1 - x0) < 0.1) return `M${x0} ${y0}L${x1} ${y1}`;
  // le changement de lane se fait en une ligne environ, puis la courbe
  // continue verticalement : pas de longues diagonales
  const direction = y1 >= y0 ? 1 : -1;
  const bend = Math.min(Math.abs(y1 - y0), ROW_HEIGHT * 1.15);
  const bendEnd = y0 + direction * bend;
  let path =
    `M${x0} ${y0}C${x0} ${y0 + direction * bend * 0.52} ` +
    `${x1} ${bendEnd - direction * bend * 0.52} ${x1} ${bendEnd}`;
  if (Math.abs(y1 - bendEnd) > 0.1) path += `L${x1} ${y1}`;
  return path;
}

function svg(tag, attrs) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
  return node;
}

export class GraphPanel {
  /**
   * @param {HTMLElement} root
   * @param {{ onSelect: (sha: string) => void, onRevert: (sha: string) => void }} handlers
   */
  constructor(root, handlers) {
    this.root = root;
    this.handlers = handlers;
    this.nodes = [];
    this.signature = null;
    this.selectedSha = null;
    this.colRef = 160;
    this.colGraph = 120;
    this.graphAutoSize = true;
    this.rowsBySha = new Map();
    this.build();
    this.applyColumns();
  }

  build() {
    const handle = (which) => {
      const node = el("div", { class: "col-handle", role: "separator", "aria-orientation": "vertical" });
      node.addEventListener("mousedown", (event) => this.startResize(event, which));
      return node;
    };
    this.header = el(
      "div",
      { class: "graph-header graph-grid" },
      el("div", { class: "col-title", text: "Références", title: "Branches et tags pointant vers le commit" }),
      handle("ref"),
      el("div", { class: "col-title center", text: "Graphe", title: "Relations de parenté entre les commits" }),
      handle("graph"),
      el("div", { class: "col-title", text: "Message" }),
      el("div", { class: "col-title", text: "Date" }),
    );
    this.empty = el(
      "div",
      { class: "graph-empty", hidden: true },
      "Ce dépôt ne contient encore aucun commit.",
      el("br"),
      "Crée un premier commit depuis le panneau Staging.",
    );
    this.rows = el("div", { class: "graph-rows" });
    this.svg = svg("svg", { class: "graph-svg" });
    this.content = el("div", { class: "graph-content" }, this.rows, this.svg);
    this.scroller = el("div", { class: "graph-scroll" }, this.content);
    this.root.replaceChildren(this.header, this.empty, this.scroller);

    this.rows.addEventListener("click", (event) => {
      const row = event.target.closest(".commit-row");
      if (row) this.select(row.dataset.sha);
    });
    this.rows.addEventListener("contextmenu", (event) => {
      const row = event.target.closest(".commit-row");
      if (!row) return;
      event.preventDefault();
      this.openContextMenu(row.dataset.sha, event.clientX, event.clientY);
    });
  }

  // ------------------------------------------------------------------
  // Colonnes
  // ------------------------------------------------------------------
  applyColumns() {
    this.root.style.setProperty("--col-ref", `${this.colRef}px`);
    this.root.style.setProperty("--col-graph", `${this.colGraph}px`);
  }

  startResize(event, which) {
    event.preventDefault();
    const startX = event.clientX;
    const startRef = this.colRef;
    const startGraph = this.colGraph;
    document.body.classList.add("resizing-col");
    const move = (e) => {
      const delta = e.clientX - startX;
      if (which === "ref") {
        this.colRef = Math.max(MIN_REF_COL_WIDTH, startRef + delta);
      } else {
        this.colGraph = Math.max(MIN_GRAPH_COL_WIDTH, startGraph + delta);
      }
      this.graphAutoSize = false; // la largeur n'est plus recalculée selon les lanes
      this.applyColumns();
    };
    const up = () => {
      document.body.classList.remove("resizing-col");
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

  // ------------------------------------------------------------------
  // Données
  // ------------------------------------------------------------------
  /** `graph` : GraphLayout (nodes, lane_count) ; `unpushed` : info des commits à pousser. */
  setGraph(graph, unpushed) {
    const nodes = graph?.nodes ?? [];
    const pendingKey = unpushed ? [unpushed.count, unpushed.head_sha, unpushed.upstream] : null;
    const signature = JSON.stringify([nodes.map((n) => [n.commit.sha, n.commit.refs]), pendingKey]);
    const hasCommits = nodes.some((n) => !n.is_pending);
    this.empty.hidden = hasCommits;
    this.scroller.hidden = !hasCommits;
    if (signature === this.signature) return; // rien n'a bougé : pas de reconstruction
    this.signature = signature;

    if (!unpushed && this.selectedSha === "pending-push") this.selectedSha = null;
    this.nodes = nodes;
    if (this.graphAutoSize) {
      const laneCount = graph?.lane_count ?? 1;
      this.colGraph = Math.max(MIN_GRAPH_COL_WIDTH, GRAPH_LEFT_PADDING + laneCount * LANE_WIDTH + GRAPH_RIGHT_PADDING);
      this.applyColumns();
    }
    this.redraw();
  }

  /** Nouvelle palette : couleurs des lanes et pastilles recalculées. */
  applyTheme() {
    this.redraw();
  }

  redraw() {
    const scrollTop = this.scroller.scrollTop;
    this.rowsBySha.clear();
    const fragment = document.createDocumentFragment();
    for (const node of this.nodes) {
      const row = this.renderRow(node);
      this.rowsBySha.set(node.commit.sha, row);
      fragment.append(row);
    }
    this.rows.replaceChildren(fragment);
    this.drawGraph();
    this.scroller.scrollTop = scrollTop;
  }

  renderRow(node) {
    const { commit } = node;
    const isMerge = commit.parents.length > 1;
    const row = el("div", {
      class:
        "commit-row graph-grid" +
        (node.is_pending ? " pending" : "") +
        (this.selectedSha === commit.sha ? " selected" : ""),
      dataset: { sha: commit.sha },
    });
    const refsCell = el("div", { class: "cell refs" });
    if (!node.is_pending) this.renderChips(refsCell, commit.refs, laneColor(node.lane));
    row.append(
      refsCell,
      el("div"),
      el("div"),
      el("div"),
      el("div", {
        class: "cell message" + (node.is_pending ? " accent" : isMerge ? " muted" : ""),
        text: commit.message,
        title: commit.message,
      }),
      el("div", { class: "cell date muted", text: node.is_pending ? "" : formatDate(commit.timestamp) }),
    );
    return row;
  }

  renderChips(cell, refs, color) {
    if (!refs.length) return;
    const visible = refs.slice(0, MAX_VISIBLE_REFS);
    for (const ref of visible) {
      cell.append(el("span", { class: "chip", text: ref, title: ref, style: { "--chip": color } }));
    }
    const overflow = refs.length - visible.length;
    if (overflow > 0) {
      cell.append(
        el("span", {
          class: "chip more",
          text: `+${overflow}`,
          title: refs.slice(visible.length).join("\n"),
          style: { "--chip": color },
        }),
      );
    }
  }

  drawGraph() {
    // largeur fixée par la colonne (CSS) ; les lanes hors colonne sont rognées
    this.svg.setAttribute("height", String(this.nodes.length * ROW_HEIGHT));
    this.content.style.height = `${this.nodes.length * ROW_HEIGHT}px`;
    this.svg.replaceChildren();

    const x = (lane) => GRAPH_LEFT_PADDING + lane * LANE_WIDTH;
    const y = (row) => row * ROW_HEIGHT + ROW_HEIGHT / 2;
    const edges = svg("g", { class: "edges" });
    const dots = svg("g", { class: "dots" });

    for (const node of this.nodes) {
      const color = laneColor(node.lane);
      for (const [parentLane, parentRow] of node.parent_lanes) {
        edges.append(
          svg("path", {
            d: connectionPath(x(node.lane), y(node.row), x(parentLane), y(parentRow)),
            stroke: color,
            class: "edge" + (node.is_pending ? " dotted" : ""),
          }),
        );
      }

      const isMerge = node.commit.parents.length > 1;
      const circle = svg("circle", {
        cx: x(node.lane),
        cy: y(node.row),
        r: isMerge ? MERGE_NODE_RADIUS : NODE_RADIUS,
        class: "dot" + (node.is_pending ? " pending" : isMerge ? " merge" : ""),
        style: `--lane:${color}`,
        "data-sha": node.commit.sha,
      });
      const tip = svg("title", {});
      tip.textContent = node.is_pending
        ? node.commit.message
        : `${node.commit.short_sha} — ${node.commit.message}`;
      circle.append(tip);
      circle.addEventListener("click", () => this.select(node.commit.sha));
      circle.addEventListener("contextmenu", (event) => {
        event.preventDefault();
        this.openContextMenu(node.commit.sha, event.clientX, event.clientY);
      });
      dots.append(circle);
    }
    this.svg.append(edges, dots);
  }

  // ------------------------------------------------------------------
  // Sélection
  // ------------------------------------------------------------------
  select(sha) {
    this.rowsBySha.get(this.selectedSha)?.classList.remove("selected");
    this.selectedSha = sha;
    this.rowsBySha.get(sha)?.classList.add("selected");
    this.handlers.onSelect(sha);
  }

  openContextMenu(sha, clientX, clientY) {
    const node = this.nodes.find((n) => n.commit.sha === sha);
    if (!node) return;
    this.select(sha);
    if (node.is_pending) return;
    showMenu(
      [
        {
          label: `Revert le commit ${node.commit.short_sha}`,
          icon: "revert",
          disabled: node.commit.parents.length === 0,
          action: () => this.handlers.onRevert(sha),
        },
      ],
      clientX,
      clientY,
    );
  }
}

