//! Transforme une liste de commits (ordre topologique, du plus récent au
//! plus ancien) en une structure prête à dessiner : chaque commit reçoit une
//! colonne (« lane »), comme `git log --graph`.
//!
//! On maintient des lanes actives, chacune attendant un sha précis (le
//! prochain parent attendu dans cette colonne). Pour chaque commit :
//! - s'il est attendu par une lane, il prend cette colonne, sinon il en
//!   ouvre une (en réutilisant une lane libre) ;
//! - toutes les lanes qui l'attendaient sont libérées (convergence) ;
//! - sa lane attend ensuite son premier parent, et chaque parent
//!   supplémentaire (merge) ouvre une lane qui l'attend.

use std::collections::HashMap;

use serde::Serialize;

use crate::backend::{CommitInfo, UnpushedInfo};

/// Sha factice de la ligne de tête « commits à pousser » (jamais un vrai commit).
pub const PENDING_PUSH_SHA: &str = "pending-push";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphNode {
    pub commit: CommitInfo,
    pub row: usize,
    pub lane: usize,
    /// Positions (lane, row) des parents présents dans le graphe.
    pub parent_lanes: Vec<(usize, usize)>,
    pub is_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphLayout {
    pub nodes: Vec<GraphNode>,
    pub lane_count: usize,
}

impl GraphLayout {
    pub fn new(commits: Vec<CommitInfo>) -> Self {
        // lanes[i] = sha attendu dans cette colonne, ou None si libre
        let mut lanes: Vec<Option<String>> = Vec::new();
        let mut nodes: Vec<GraphNode> = Vec::with_capacity(commits.len());

        for (row, commit) in commits.into_iter().enumerate() {
            let waiting = |lanes: &[Option<String>], sha: &str| {
                lanes.iter().position(|expected| expected.as_deref() == Some(sha))
            };

            // 1. une lane attend ce commit ? sinon lane libre, sinon nouvelle
            let lane = match waiting(&lanes, &commit.sha) {
                Some(index) => index,
                None => match lanes.iter().position(Option::is_none) {
                    Some(index) => index,
                    None => {
                        lanes.push(None);
                        lanes.len() - 1
                    }
                },
            };

            // 2. libérer toutes les lanes qui attendaient ce sha (convergence)
            for expected in lanes.iter_mut() {
                if expected.as_deref() == Some(commit.sha.as_str()) {
                    *expected = None;
                }
            }

            // 3. assigner les parents à des lanes
            match commit.parents.split_first() {
                Some((first, extra)) => {
                    lanes[lane] = Some(first.clone());
                    for parent in extra {
                        if waiting(&lanes, parent).is_some() {
                            continue; // merge déjà vu
                        }
                        let free = match lanes.iter().position(Option::is_none) {
                            Some(index) => index,
                            None => {
                                lanes.push(None);
                                lanes.len() - 1
                            }
                        };
                        lanes[free] = Some(parent.clone());
                    }
                }
                None => lanes[lane] = None, // commit racine : lane libérée
            }

            let is_pending = commit.sha == PENDING_PUSH_SHA;
            nodes.push(GraphNode { commit, row, lane, parent_lanes: Vec::new(), is_pending });
        }

        // 2e passage : la position de chaque sha étant connue, on résout
        // lane + row des parents pour tracer les segments.
        let positions: HashMap<String, (usize, usize)> =
            nodes.iter().map(|n| (n.commit.sha.clone(), (n.lane, n.row))).collect();
        for node in nodes.iter_mut() {
            node.parent_lanes = node
                .commit
                .parents
                .iter()
                .filter_map(|parent| positions.get(parent).copied())
                .collect();
        }

        let lane_count = nodes.iter().map(|n| n.lane).max().unwrap_or(0) + 1;
        Self { nodes, lane_count }
    }

    /// Graphe précédé, s'il y a des commits à pousser, d'une ligne de tête
    /// reliée au commit HEAD.
    pub fn with_pending(commits: Vec<CommitInfo>, unpushed: Option<&UnpushedInfo>) -> Self {
        match unpushed {
            Some(info) => {
                let mut all = Vec::with_capacity(commits.len() + 1);
                all.push(pending_commit(info));
                all.extend(commits);
                Self::new(all)
            }
            None => Self::new(commits),
        }
    }
}

/// Commit factice décrivant les commits locaux pas encore publiés.
pub fn pending_commit(info: &UnpushedInfo) -> CommitInfo {
    let target = match &info.upstream {
        Some(upstream) => format!("vers {upstream}"),
        None => "(nouvelle branche)".to_string(),
    };
    CommitInfo {
        sha: PENDING_PUSH_SHA.to_string(),
        short_sha: String::new(),
        message: format!("↑ {} commit(s) à pousser {target}", info.count),
        author: String::new(),
        author_email: String::new(),
        timestamp: 0,
        parents: vec![info.head_sha.clone()],
        refs: Vec::new(),
    }
}
