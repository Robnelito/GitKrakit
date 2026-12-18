//! Modèle Git Flow (Vincent Driessen) au-dessus de [`GitBackend`] : init,
//! feature/release/hotfix start & finish.
//!
//! La configuration est stockée dans le git config du dépôt avec les mêmes
//! clés que l'outil `git flow` officiel (gitflow.branch.master,
//! gitflow.prefix.feature, …) : un dépôt initialisé ici reste utilisable
//! avec la CLI git-flow et inversement.

use std::collections::HashMap;

use serde::Serialize;

use crate::backend::GitBackend;
use crate::error::{GitError, GitResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitFlowConfig {
    pub main: String,
    pub develop: String,
    pub feature_prefix: String,
    pub release_prefix: String,
    pub hotfix_prefix: String,
}

impl Default for GitFlowConfig {
    fn default() -> Self {
        Self {
            main: "main".into(),
            develop: "develop".into(),
            feature_prefix: "feature/".into(),
            release_prefix: "release/".into(),
            hotfix_prefix: "hotfix/".into(),
        }
    }
}

/// Vue d'ensemble pour la barre latérale : configuration et branches en
/// cours (noms courts, sans préfixe).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitFlowStatus {
    pub config: GitFlowConfig,
    pub features: Vec<String>,
    pub releases: Vec<String>,
    pub hotfixes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Feature,
    Release,
    Hotfix,
}

impl FlowKind {
    pub fn parse(kind: &str) -> GitResult<Self> {
        match kind {
            "feature" => Ok(Self::Feature),
            "release" => Ok(Self::Release),
            "hotfix" => Ok(Self::Hotfix),
            other => Err(GitError::new(format!("Type Git Flow inconnu : {other}"))),
        }
    }
}

pub struct GitFlow<'a> {
    backend: &'a GitBackend,
}

fn non_empty(values: &HashMap<String, String>, key: &str, default: &str) -> String {
    values
        .get(key)
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

impl<'a> GitFlow<'a> {
    pub fn new(backend: &'a GitBackend) -> Self {
        Self { backend }
    }

    // ------------------------------------------------------------------
    // Configuration
    // ------------------------------------------------------------------
    /// Toutes les clés `gitflow.*` en un seul processus git.
    fn read_config(&self) -> HashMap<String, String> {
        self.backend.config_get_regexp(r"^gitflow\.").into_iter().collect()
    }

    fn config_from(values: &HashMap<String, String>) -> Option<GitFlowConfig> {
        if !values.contains_key("gitflow.branch.master") {
            return None;
        }
        Some(GitFlowConfig {
            main: non_empty(values, "gitflow.branch.master", "main"),
            develop: non_empty(values, "gitflow.branch.develop", "develop"),
            feature_prefix: non_empty(values, "gitflow.prefix.feature", "feature/"),
            release_prefix: non_empty(values, "gitflow.prefix.release", "release/"),
            hotfix_prefix: non_empty(values, "gitflow.prefix.hotfix", "hotfix/"),
        })
    }

    pub fn is_initialized(&self) -> bool {
        self.read_config().contains_key("gitflow.branch.master")
    }

    pub fn config(&self) -> Option<GitFlowConfig> {
        Self::config_from(&self.read_config())
    }

    /// `None` si Git Flow n'est pas initialisé.
    pub fn status(&self) -> GitResult<Option<GitFlowStatus>> {
        let Some(config) = self.config() else {
            return Ok(None);
        };
        let locals = self.backend.local_branches()?;
        let short_names = |prefix: &str| -> Vec<String> {
            locals
                .iter()
                .filter_map(|branch| branch.strip_prefix(prefix))
                .map(String::from)
                .collect()
        };
        Ok(Some(GitFlowStatus {
            features: short_names(&config.feature_prefix),
            releases: short_names(&config.release_prefix),
            hotfixes: short_names(&config.hotfix_prefix),
            config,
        }))
    }

    // ------------------------------------------------------------------
    // Init
    // ------------------------------------------------------------------
    /// Valeurs proposées à l'initialisation : main, puis master, sinon la
    /// branche courante.
    pub fn default_config(&self) -> GitResult<GitFlowConfig> {
        let mut config = GitFlowConfig::default();
        if !self.backend.has_commits() {
            return Ok(config);
        }
        let heads = self.backend.local_branches()?;
        config.main = if heads.iter().any(|h| h == "main") {
            "main".into()
        } else if heads.iter().any(|h| h == "master") {
            "master".into()
        } else {
            self.backend.current_branch()?
        };
        Ok(config)
    }

    /// Écrit la config compatible git-flow CLI, crée develop si absente et
    /// la checkout.
    pub fn init(&self, main: Option<&str>, develop: Option<&str>) -> GitResult<GitFlowConfig> {
        if !self.backend.has_commits() {
            return Err(GitError::new("Fais un premier commit avant d'initialiser Git Flow."));
        }
        let defaults = self.default_config()?;
        let main = main.filter(|v| !v.is_empty()).unwrap_or(&defaults.main);
        let develop = develop.filter(|v| !v.is_empty()).unwrap_or(&defaults.develop);
        let config = self.configure(main, develop)?;
        let fail = |err: GitError| GitError::new(format!("Échec de l'initialisation Git Flow: {err}"));
        self.backend.config_set("gitflow.prefix.feature", &config.feature_prefix).map_err(fail)?;
        self.backend.config_set("gitflow.prefix.release", &config.release_prefix).map_err(fail)?;
        self.backend.config_set("gitflow.prefix.hotfix", &config.hotfix_prefix).map_err(fail)?;
        self.backend.config_set("gitflow.prefix.support", "support/").map_err(fail)?;
        self.backend.config_set("gitflow.prefix.versiontag", "").map_err(fail)?;
        self.backend.raw(&["checkout", config.develop.as_str()]).map_err(fail)?;
        Ok(config)
    }

    /// Définit les branches principale et de développement. La principale
    /// doit exister ; develop est créée depuis elle si absente.
    pub fn configure(&self, main: &str, develop: &str) -> GitResult<GitFlowConfig> {
        let (main, develop) = (main.trim(), develop.trim());
        for (label, name) in [("principale", main), ("de développement", develop)] {
            if name.is_empty() {
                return Err(GitError::new(format!("Le nom de la branche {label} est vide.")));
            }
            if !self.backend.is_valid_branch_name(name) {
                return Err(GitError::new(format!("Nom de branche invalide : '{name}'.")));
            }
        }
        if main == develop {
            return Err(GitError::new(
                "La branche principale et la branche de développement doivent différer.",
            ));
        }

        let heads = self.backend.local_branches()?;
        if !heads.iter().any(|h| h == main) {
            return Err(GitError::new(format!("La branche principale '{main}' n'existe pas.")));
        }
        let fail = |err: GitError| GitError::new(format!("Échec de la configuration Git Flow: {err}"));
        if !heads.iter().any(|h| h == develop) {
            self.backend.raw(&["branch", develop, main]).map_err(fail)?;
        }
        self.backend.config_set("gitflow.branch.master", main).map_err(fail)?;
        self.backend.config_set("gitflow.branch.develop", develop).map_err(fail)?;
        self.config()
            .ok_or_else(|| GitError::new("Échec de la configuration Git Flow: configuration illisible."))
    }

    // ------------------------------------------------------------------
    // Start / finish
    // ------------------------------------------------------------------
    fn require_config(&self) -> GitResult<GitFlowConfig> {
        self.config()
            .ok_or_else(|| GitError::new("Git Flow n'est pas initialisé sur ce dépôt."))
    }

    fn start_branch(&self, full_name: &str, base: &str) -> GitResult<()> {
        if self.backend.local_branches()?.iter().any(|h| h == full_name) {
            return Err(GitError::new(format!("La branche '{full_name}' existe déjà.")));
        }
        self.backend
            .raw(&["checkout", "-b", full_name, base])
            .map(|_| ())
            .map_err(|err| GitError::new(format!("Impossible de créer '{full_name}': {err}")))
    }

    fn merge_into(&self, target: &str, source: &str) -> GitResult<()> {
        let message = format!("Merge branch '{source}' into {target}");
        self.backend
            .raw(&["checkout", target])
            .and_then(|_| self.backend.raw(&["merge", "--no-ff", "-m", message.as_str(), source]))
            .map(|_| ())
            .map_err(|err| {
                GitError::new(format!(
                    "Conflit ou échec du merge de '{source}' dans '{target}': {err}\n\
                     Résous les conflits puis commit avant de recommencer."
                ))
            })
    }

    fn delete_branch(&self, full_name: &str) -> GitResult<()> {
        self.backend
            .raw(&["branch", "-d", full_name])
            .map(|_| ())
            .map_err(|err| GitError::new(format!("Branche fusionnée mais impossible de la supprimer: {err}")))
    }

    pub fn start(&self, kind: FlowKind, name: &str) -> GitResult<String> {
        let config = self.require_config()?;
        let name = name.trim();
        match kind {
            FlowKind::Feature => {
                let full = format!("{}{name}", config.feature_prefix);
                self.start_branch(&full, &config.develop)?;
                Ok(format!("Feature '{full}' créée depuis {}", config.develop))
            }
            FlowKind::Release => {
                let full = format!("{}{name}", config.release_prefix);
                self.start_branch(&full, &config.develop)?;
                Ok(format!("Release '{full}' créée depuis {}", config.develop))
            }
            FlowKind::Hotfix => {
                let full = format!("{}{name}", config.hotfix_prefix);
                self.start_branch(&full, &config.main)?;
                Ok(format!("Hotfix '{full}' créé depuis {}", config.main))
            }
        }
    }

    pub fn finish(&self, kind: FlowKind, name: &str) -> GitResult<String> {
        let config = self.require_config()?;
        let name = name.trim();
        match kind {
            FlowKind::Feature => {
                // merge dans develop puis suppression de la branche
                let full = format!("{}{name}", config.feature_prefix);
                self.merge_into(&config.develop, &full)?;
                self.delete_branch(&full)?;
                Ok(format!("Feature '{full}' fusionnée dans {}", config.develop))
            }
            FlowKind::Release => self.finish_to_main_and_develop(&config, &config.release_prefix, name, "Release"),
            FlowKind::Hotfix => self.finish_to_main_and_develop(&config, &config.hotfix_prefix, name, "Hotfix"),
        }
    }

    /// Merge dans main (avec tag), puis dans develop, puis suppression.
    fn finish_to_main_and_develop(
        &self,
        config: &GitFlowConfig,
        prefix: &str,
        version: &str,
        label: &str,
    ) -> GitResult<String> {
        let full = format!("{prefix}{version}");
        self.merge_into(&config.main, &full)?;
        let tag_prefix = self.backend.config_get("gitflow.prefix.versiontag").unwrap_or_default();
        let tag_name = format!("{tag_prefix}{version}");
        let tag_message = format!("{label} {version}");
        self.backend
            .raw(&["tag", "-a", tag_name.as_str(), "-m", tag_message.as_str()])
            .map_err(|err| GitError::new(format!("Impossible de créer le tag '{tag_name}': {err}")))?;
        self.merge_into(&config.develop, &full)?;
        self.delete_branch(&full)?;
        Ok(format!(
            "{label} '{version}' fusionné(e) dans {} + {}, tag '{tag_name}'",
            config.main, config.develop
        ))
    }
}
