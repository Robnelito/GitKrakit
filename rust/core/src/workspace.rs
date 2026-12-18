//! Espaces de travail (groupes nommés de dépôts) et dépôts ouverts
//! récemment, persistés en JSON dans ~/.gitkrakit/workspaces.json — le même
//! fichier, au même format, que l'application Python.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::WorkspaceError;
use crate::paths;

pub const MAX_RECENT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    pub repos: Vec<String>,
}

/// Chaque méthode de modification sauvegarde immédiatement sur disque.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceManager {
    #[serde(skip)]
    config_path: PathBuf,
    pub workspaces: Vec<Workspace>,
    pub recent: Vec<String>,
}

type Result<T> = std::result::Result<T, WorkspaceError>;

impl WorkspaceManager {
    pub fn default_path() -> PathBuf {
        paths::config_dir().join("workspaces.json")
    }

    pub fn load(config_path: Option<PathBuf>) -> Self {
        let mut manager = Self {
            config_path: config_path.unwrap_or_else(Self::default_path),
            workspaces: Vec::new(),
            recent: Vec::new(),
        };
        manager.read();
        manager
    }

    /// Un fichier corrompu ou illisible donne une liste vide, sans l'écraser
    /// tant qu'aucune modification n'est faite.
    fn read(&mut self) {
        let Ok(text) = fs::read_to_string(&self.config_path) else {
            return;
        };
        let Ok(data) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        let strings = |value: Option<&Value>| -> Vec<String> {
            value
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default()
        };
        self.workspaces = data
            .get("workspaces")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|w| Workspace {
                        name: w.get("name").and_then(Value::as_str).unwrap_or("?").to_string(),
                        repos: strings(w.get("repos")),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.recent = strings(data.get("recent"));
        self.recent.truncate(MAX_RECENT);
    }

    fn save(&self) -> Result<()> {
        let data = serde_json::json!({
            "workspaces": self.workspaces,
            "recent": self.recent,
        });
        let fail = |err: String| {
            WorkspaceError::new(format!("Impossible de sauvegarder les espaces de travail: {err}"))
        };
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| fail(e.to_string()))?;
        }
        let text = serde_json::to_string_pretty(&data).map_err(|e| fail(e.to_string()))?;
        fs::write(&self.config_path, text).map_err(|e| fail(e.to_string()))
    }

    // ------------------------------------------------------------------
    // Espaces de travail
    // ------------------------------------------------------------------
    pub fn get(&self, name: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.name == name)
    }

    fn get_mut(&mut self, name: &str) -> Result<&mut Workspace> {
        self.workspaces
            .iter_mut()
            .find(|w| w.name == name)
            .ok_or_else(|| WorkspaceError::new(format!("Espace de travail '{name}' introuvable.")))
    }

    pub fn create_workspace(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WorkspaceError::new("Le nom de l'espace de travail ne peut pas être vide."));
        }
        if self.get(name).is_some() {
            return Err(WorkspaceError::new(format!("L'espace de travail '{name}' existe déjà.")));
        }
        self.workspaces.push(Workspace { name: name.to_string(), repos: Vec::new() });
        self.save()
    }

    pub fn rename_workspace(&mut self, old_name: &str, new_name: &str) -> Result<()> {
        self.get_mut(old_name)?;
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err(WorkspaceError::new("Le nom de l'espace de travail ne peut pas être vide."));
        }
        if new_name != old_name && self.get(new_name).is_some() {
            return Err(WorkspaceError::new(format!("L'espace de travail '{new_name}' existe déjà.")));
        }
        self.get_mut(old_name)?.name = new_name.to_string();
        self.save()
    }

    pub fn delete_workspace(&mut self, name: &str) -> Result<()> {
        self.get_mut(name)?;
        self.workspaces.retain(|w| w.name != name);
        self.save()
    }

    // ------------------------------------------------------------------
    // Dépôts d'un espace
    // ------------------------------------------------------------------
    pub fn add_repo(&mut self, workspace_name: &str, repo_path: &str) -> Result<()> {
        let repo_path = paths::normalize(repo_path);
        let workspace = self.get_mut(workspace_name)?;
        if workspace.repos.contains(&repo_path) {
            return Err(WorkspaceError::new(format!("Ce dépôt est déjà dans '{workspace_name}'.")));
        }
        workspace.repos.push(repo_path);
        self.save()
    }

    pub fn remove_repo(&mut self, workspace_name: &str, repo_path: &str) -> Result<()> {
        let workspace = self.get_mut(workspace_name)?;
        let before = workspace.repos.len();
        workspace.repos.retain(|r| r != repo_path);
        if workspace.repos.len() != before {
            self.save()?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Dépôts récents
    // ------------------------------------------------------------------
    /// Place le dépôt en tête des récents (dédoublonné, plafonné).
    pub fn touch_recent(&mut self, repo_path: &str) -> Result<()> {
        let repo_path = paths::normalize(repo_path);
        self.recent.retain(|r| *r != repo_path);
        self.recent.insert(0, repo_path);
        self.recent.truncate(MAX_RECENT);
        self.save()
    }

    pub fn remove_recent(&mut self, repo_path: &str) -> Result<()> {
        let repo_path = paths::normalize(repo_path);
        let before = self.recent.len();
        self.recent.retain(|r| *r != repo_path);
        if self.recent.len() != before {
            self.save()?;
        }
        Ok(())
    }
}
