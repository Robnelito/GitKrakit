//! Préférences utilisateur (thème, agents ACP, dossiers repliés de la barre
//! latérale), persistées en JSON dans ~/.gitkrakit/preferences.json.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::acp::ACP_PROVIDERS;
use crate::paths;

pub const THEME_SYSTEM: &str = "system";
pub const THEME_LIGHT: &str = "light";
pub const THEME_DARK: &str = "dark";
pub const THEME_MODES: [&str; 3] = [THEME_SYSTEM, THEME_LIGHT, THEME_DARK];

fn default_theme() -> String {
    THEME_SYSTEM.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferencesData {
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Agents éteints par l'utilisateur (tous sont actifs par défaut).
    #[serde(default)]
    pub acp_disabled: BTreeSet<String>,
    #[serde(default)]
    pub sidebar_collapsed: BTreeSet<String>,
}

impl Default for PreferencesData {
    fn default() -> Self {
        Self { theme: default_theme(), acp_disabled: BTreeSet::new(), sidebar_collapsed: BTreeSet::new() }
    }
}

pub struct Preferences {
    path: PathBuf,
    pub data: PreferencesData,
}

/// Mode demandé -> mode effectif (clair/sombre) selon le système.
pub fn resolve_theme_mode(mode: &str, system_dark: bool) -> &'static str {
    match mode {
        THEME_LIGHT => THEME_LIGHT,
        THEME_DARK => THEME_DARK,
        _ if system_dark => THEME_DARK,
        _ => THEME_LIGHT,
    }
}

/// Garde les identifiants d'agents connus, dédoublonnés, dans l'ordre d'affichage.
pub fn normalize_provider_ids<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    ACP_PROVIDERS
        .iter()
        .filter(|provider| values.iter().any(|v| v.as_ref() == provider.id))
        .map(|provider| provider.id.to_string())
        .collect()
}

impl Preferences {
    pub fn default_path() -> PathBuf {
        paths::config_dir().join("preferences.json")
    }

    pub fn load(path: Option<PathBuf>) -> Self {
        let path = path.unwrap_or_else(Self::default_path);
        let mut data: PreferencesData = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if !THEME_MODES.contains(&data.theme.as_str()) {
            data.theme = default_theme();
        }
        Self { path, data }
    }

    fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.data).map_err(|e| e.to_string())?;
        fs::write(&self.path, text).map_err(|e| format!("Impossible d'enregistrer les préférences : {e}"))
    }

    pub fn theme(&self) -> &str {
        &self.data.theme
    }

    pub fn set_theme(&mut self, mode: &str) -> Result<(), String> {
        if !THEME_MODES.contains(&mode) {
            return Err(format!("Thème inconnu : {mode}"));
        }
        self.data.theme = mode.to_string();
        self.save()
    }

    /// Agents laissés actifs (tous par défaut), dans l'ordre d'affichage.
    pub fn enabled_acp_providers(&self) -> Vec<String> {
        ACP_PROVIDERS
            .iter()
            .filter(|p| !self.data.acp_disabled.contains(p.id))
            .map(|p| p.id.to_string())
            .collect()
    }

    /// Enregistre les agents actifs et retourne la sélection normalisée.
    pub fn set_enabled_acp_providers<S: AsRef<str>>(&mut self, ids: &[S]) -> Result<Vec<String>, String> {
        let enabled = normalize_provider_ids(ids);
        self.data.acp_disabled = ACP_PROVIDERS
            .iter()
            .filter(|p| !enabled.iter().any(|e| e == p.id))
            .map(|p| p.id.to_string())
            .collect();
        self.save()?;
        Ok(enabled)
    }

    pub fn collapsed_sidebar_folders(&self) -> &BTreeSet<String> {
        &self.data.sidebar_collapsed
    }

    pub fn set_collapsed_sidebar_folders<S: AsRef<str>>(&mut self, keys: &[S]) -> Result<(), String> {
        self.data.sidebar_collapsed = keys
            .iter()
            .map(|k| k.as_ref().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        self.save()
    }
}
