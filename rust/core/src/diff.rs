//! Transforme un diff unifié (`git diff` / `git show`) en lignes alignées
//! côte à côte (ancien / nouveau).

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffKind {
    /// Identique des deux côtés.
    Context,
    /// Ajout (colonne gauche vide).
    Add,
    /// Suppression (colonne droite vide).
    Del,
    /// Ligne remplacée : suppression + ajout appariés sur la même rangée.
    Mod,
    /// Séparateur « @@ -a,b +c,d @@ », sur toute la largeur.
    Hunk,
    /// Message informatif (diff vide, fichier binaire).
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffRow {
    pub kind: DiffKind,
    pub old_no: Option<usize>,
    pub old_text: Option<String>,
    pub new_no: Option<usize>,
    pub new_text: Option<String>,
    pub label: String,
}

impl DiffRow {
    fn lines(
        kind: DiffKind,
        old_no: Option<usize>,
        old_text: Option<String>,
        new_no: Option<usize>,
        new_text: Option<String>,
    ) -> Self {
        Self { kind, old_no, old_text, new_no, new_text, label: String::new() }
    }

    pub fn separator(kind: DiffKind, label: impl Into<String>) -> Self {
        Self { kind, old_no: None, old_text: None, new_no: None, new_text: None, label: label.into() }
    }
}

fn hunk_regex() -> &'static Regex {
    static HUNK: OnceLock<Regex> = OnceLock::new();
    HUNK.get_or_init(|| Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$").expect("regex"))
}

fn without_first_char(line: &str) -> &str {
    let mut chars = line.chars();
    chars.next();
    chars.as_str()
}

pub fn parse_unified_diff(diff_text: &str) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    let mut old_no = 0usize;
    let mut new_no = 0usize;
    let mut in_hunk = false;
    let mut pending_dels: Vec<String> = Vec::new();
    let mut pending_adds: Vec<String> = Vec::new();

    let flush = |rows: &mut Vec<DiffRow>,
                 dels: &mut Vec<String>,
                 adds: &mut Vec<String>,
                 old_no: &mut usize,
                 new_no: &mut usize| {
        let count = dels.len().max(adds.len());
        let mut dels_iter = dels.drain(..);
        let mut adds_iter = adds.drain(..);
        for _ in 0..count {
            match (dels_iter.next(), adds_iter.next()) {
                (Some(d), Some(a)) => {
                    rows.push(DiffRow::lines(DiffKind::Mod, Some(*old_no), Some(d), Some(*new_no), Some(a)));
                    *old_no += 1;
                    *new_no += 1;
                }
                (Some(d), None) => {
                    rows.push(DiffRow::lines(DiffKind::Del, Some(*old_no), Some(d), None, None));
                    *old_no += 1;
                }
                (None, Some(a)) => {
                    rows.push(DiffRow::lines(DiffKind::Add, None, None, Some(*new_no), Some(a)));
                    *new_no += 1;
                }
                (None, None) => {}
            }
        }
    };

    for line in diff_text.lines() {
        if line.starts_with("@@") {
            flush(&mut rows, &mut pending_dels, &mut pending_adds, &mut old_no, &mut new_no);
            if let Some(captures) = hunk_regex().captures(line) {
                old_no = captures[1].parse().unwrap_or(0);
                new_no = captures[2].parse().unwrap_or(0);
            }
            rows.push(DiffRow::separator(DiffKind::Hunk, line));
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue; // métadonnées avant le premier hunk (diff --git, ---, +++, index…)
        }
        if line.starts_with('-') {
            pending_dels.push(without_first_char(line).to_string());
        } else if line.starts_with('+') {
            pending_adds.push(without_first_char(line).to_string());
        } else if line.starts_with('\\') {
            continue; // "\ No newline at end of file"
        } else {
            flush(&mut rows, &mut pending_dels, &mut pending_adds, &mut old_no, &mut new_no);
            let text = without_first_char(line).to_string();
            rows.push(DiffRow::lines(DiffKind::Context, Some(old_no), Some(text.clone()), Some(new_no), Some(text)));
            old_no += 1;
            new_no += 1;
        }
    }
    flush(&mut rows, &mut pending_dels, &mut pending_adds, &mut old_no, &mut new_no);
    rows
}

/// Rangées prêtes à afficher, avec le résumé « +ajouts −suppressions ».
#[derive(Debug, Clone, Serialize)]
pub struct DiffView {
    pub rows: Vec<DiffRow>,
    pub added: usize,
    pub deleted: usize,
    /// Vrai si le diff contient de vraies lignes (sinon `rows` porte un message).
    pub has_changes: bool,
}

impl DiffView {
    pub fn from_text(diff_text: &str) -> Self {
        let rows = if diff_text.is_empty() { Vec::new() } else { parse_unified_diff(diff_text) };
        let added = rows.iter().filter(|r| matches!(r.kind, DiffKind::Add | DiffKind::Mod)).count();
        let deleted = rows.iter().filter(|r| matches!(r.kind, DiffKind::Del | DiffKind::Mod)).count();
        if rows.is_empty() {
            let message = if diff_text.contains("Binary files") { "(fichier binaire)" } else { "(aucune différence)" };
            return Self { rows: vec![DiffRow::separator(DiffKind::Info, message)], added, deleted, has_changes: false };
        }
        Self { rows, added, deleted, has_changes: true }
    }
}
