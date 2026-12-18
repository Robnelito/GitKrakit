//! État partagé entre les commandes : dépôt ouvert, espaces de travail,
//! préférences, mise à jour en attente et opérations Git en cours.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use gitkrakit_core::preferences::Preferences;
use gitkrakit_core::{GitBackend, WorkspaceManager};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::Update;

/// Arguments de lancement : `gitkrakit [--tint-hue 0-359] [chemin_du_depot]`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Startup {
    pub path: Option<String>,
    pub tint_hue: Option<u16>,
}

impl Startup {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut startup = Self::default();
        let mut args = args.into_iter().skip(1);
        while let Some(arg) = args.next() {
            if let Some(value) = arg.strip_prefix("--tint-hue=") {
                startup.tint_hue = value.parse::<u16>().ok().map(|h| h % 360);
            } else if arg == "--tint-hue" {
                startup.tint_hue = args.next().and_then(|v| v.parse::<u16>().ok()).map(|h| h % 360);
            } else if !arg.starts_with('-') && startup.path.is_none() {
                startup.path = Some(arg);
            }
        }
        startup
    }
}

pub struct AppState {
    pub backend: Mutex<Option<Arc<GitBackend>>>,
    pub workspaces: Mutex<WorkspaceManager>,
    pub prefs: Mutex<Preferences>,
    pub pending_update: Mutex<Option<Update>>,
    pub startup: Startup,
    /// Opérations Git en cours : la fermeture attend qu'elles se terminent.
    pub ops_in_flight: AtomicUsize,
    pub close_requested: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub fn new(startup: Startup) -> Self {
        Self {
            backend: Mutex::new(None),
            workspaces: Mutex::new(WorkspaceManager::load(None)),
            prefs: Mutex::new(Preferences::load(None)),
            pending_update: Mutex::new(None),
            startup,
            ops_in_flight: AtomicUsize::new(0),
            close_requested: AtomicBool::new(false),
        }
    }

    pub fn backend(&self) -> Result<Arc<GitBackend>, String> {
        lock(&self.backend).clone().ok_or_else(|| "Aucun dépôt ouvert.".to_string())
    }

    pub fn set_backend(&self, backend: GitBackend) {
        let previous = lock(&self.backend).replace(Arc::new(backend));
        if let Some(previous) = previous {
            previous.cancel_background_fetch();
        }
    }

    pub fn current_backend(&self) -> Option<Arc<GitBackend>> {
        lock(&self.backend).clone()
    }

    pub fn workspaces(&self) -> MutexGuard<'_, WorkspaceManager> {
        lock(&self.workspaces)
    }

    pub fn prefs(&self) -> MutexGuard<'_, Preferences> {
        lock(&self.prefs)
    }

    pub fn pending_update(&self) -> MutexGuard<'_, Option<Update>> {
        lock(&self.pending_update)
    }
}

/// Compte une opération Git en cours ; à la dernière, ferme la fenêtre si
/// l'utilisateur l'avait demandé pendant l'opération.
pub struct OpGuard {
    app: AppHandle,
}

impl OpGuard {
    pub fn new(app: &AppHandle) -> Self {
        app.state::<AppState>().ops_in_flight.fetch_add(1, Ordering::SeqCst);
        Self { app: app.clone() }
    }
}

impl Drop for OpGuard {
    fn drop(&mut self) {
        let state = self.app.state::<AppState>();
        let remaining = state.ops_in_flight.fetch_sub(1, Ordering::SeqCst) - 1;
        if remaining == 0 && state.close_requested.load(Ordering::SeqCst) {
            if let Some(window) = self.app.get_webview_window("main") {
                let _ = window.close();
            }
        }
    }
}
