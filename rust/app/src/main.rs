//! GitKrakit — client Git de bureau (Tauri). L'interface (dossier ui/)
//! appelle les commandes de `commands.rs`, qui délèguent à gitkrakit-core.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use std::sync::atomic::Ordering;

use tauri::{Emitter, Manager, WindowEvent};

use crate::state::{AppState, Startup};

fn main() {
    let startup = Startup::from_args(std::env::args());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::new(startup))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.ops_in_flight.load(Ordering::SeqCst) > 0 {
                    // fermer pendant un pull/push pourrait laisser des fichiers .lock
                    api.prevent_close();
                    state.close_requested.store(true, Ordering::SeqCst);
                    let _ = window.emit("close-deferred", ());
                } else if let Some(backend) = state.current_backend() {
                    backend.cancel_background_fetch();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_title,
            commands::quit,
            commands::pick_directory,
            commands::open_new_instance,
            commands::open_repo,
            commands::refresh,
            commands::status,
            commands::git_action,
            commands::fetch_background,
            commands::checkout,
            commands::merge_branch,
            commands::revert_commit,
            commands::delete_branch,
            commands::create_branch,
            commands::stage,
            commands::unstage,
            commands::commit,
            commands::commit_files,
            commands::unpushed_files,
            commands::diff_working,
            commands::diff_commit,
            commands::split_command,
            commands::run_raw,
            commands::generate_commit_message,
            commands::gitflow_state,
            commands::gitflow_configure,
            commands::gitflow_start,
            commands::gitflow_finish,
            commands::workspaces_get,
            commands::workspace_create,
            commands::workspace_rename,
            commands::workspace_delete,
            commands::workspace_add_repo,
            commands::workspace_remove_repo,
            commands::recent_remove,
            commands::prefs_get,
            commands::prefs_set_theme,
            commands::prefs_set_acp,
            commands::prefs_set_sidebar_collapsed,
            commands::update_check,
            commands::update_install,
        ])
        .run(tauri::generate_context!())
        .expect("échec du démarrage de GitKrakit");
}
