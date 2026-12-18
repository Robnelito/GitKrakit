// Panneau « Détails du commit » : sha, message en titre, auteur et date,
// parents, puis les fichiers modifiés (clic = diff).

import { el, formatDate } from "./dom.js";
import { FileList } from "./filelist.js";
import { PENDING_PUSH_SHA } from "./api.js";

export class DetailsPanel {
  /** @param {{ onFileDiff: (sha: string, path: string) => void }} handlers */
  constructor(root, handlers) {
    this.currentSha = null;
    this.sha = el("div", { class: "mono muted selectable", text: "Sélectionne un commit dans le graphe" });
    this.title = el("h2", { class: "page-title selectable", hidden: true });
    this.author = el("div", { class: "property selectable" });
    this.parents = el("div", { class: "mono muted selectable" });
    this.filesLabel = el("div", { class: "section-title spaced" });
    this.files = new FileList({
      label: "Fichiers modifiés par le commit",
      multi: false,
      onActivate: (path) => {
        if (this.currentSha) handlers.onFileDiff(this.currentSha, path);
      },
    });
    root.replaceChildren(this.sha, this.title, this.author, this.parents, this.filesLabel, this.files.node);
  }

  showCommit(commit, files) {
    this.currentSha = commit.sha;
    this.sha.textContent = `Commit ${commit.short_sha}`;
    this.sha.title = commit.sha;
    this.title.textContent = commit.message;
    this.title.hidden = false;
    this.author.textContent = `${commit.author} <${commit.author_email}> — ${formatDate(commit.timestamp)}`;
    const parents = commit.parents.map((p) => p.slice(0, 7)).join(", ") || "(racine)";
    this.parents.textContent = `Parents : ${parents}`;
    const refs = commit.refs.length ? ` · ${commit.refs.join(", ")}` : "";
    this.filesLabel.textContent = `${files.length} fichier(s) modifié(s)${refs}`;
    this.files.setFiles(files);
  }

  /** Fichiers que le prochain push enverra (cumul des commits locaux). */
  showUnpushed(info, files) {
    this.currentSha = PENDING_PUSH_SHA;
    this.sha.textContent = "À pousser";
    this.sha.title = info.head_sha;
    this.title.textContent = `${info.count} commit(s) → ${info.upstream ?? "nouvelle branche"}`;
    this.title.hidden = false;
    this.author.textContent = "";
    this.parents.textContent = "";
    this.filesLabel.textContent = `${files.length} fichier(s) envoyé(s) au prochain push`;
    this.files.setFiles(files);
  }

  clear() {
    this.currentSha = null;
    this.sha.textContent = "Sélectionne un commit dans le graphe";
    this.sha.title = "";
    this.title.hidden = true;
    this.author.textContent = "";
    this.parents.textContent = "";
    this.filesLabel.textContent = "";
    this.files.setFiles([]);
  }
}
