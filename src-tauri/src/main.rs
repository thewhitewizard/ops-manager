#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod questions;

use std::{error::Error, path::PathBuf, sync::Arc};

use ops_core::{HostKeyStore, Workspace};
use tauri::{App, Manager};
use tracing_subscriber::EnvFilter;

use crate::questions::{Questions, WindowPrompter};

/// Points at another SSH configuration, for instance the demo hosts.
const CONFIG_VARIABLE: &str = "OPS_MANAGER_SSH_CONFIG";
/// Overrides where Ops Manager keeps the host keys it learned.
const DATA_VARIABLE: &str = "OPS_MANAGER_DATA_DIR";

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::list_hosts,
            commands::open_shell,
            commands::write_shell,
            commands::resize_shell,
            commands::acknowledge_output,
            commands::close_shell,
            commands::list_containers,
            commands::answer_question,
        ])
        .run(tauri::generate_context!())
        .expect("Ops Manager could not start");
}

fn setup(app: &mut App) -> Result<(), Box<dyn Error>> {
    let ssh = app.path().home_dir()?.join(".ssh");
    let data = match path_variable(DATA_VARIABLE) {
        Some(directory) => directory,
        None => app.path().app_data_dir()?,
    };
    let config = path_variable(CONFIG_VARIABLE).unwrap_or_else(|| ssh.join("config"));
    let host_keys = HostKeyStore::new(
        vec![ssh.join("known_hosts"), ssh.join("known_hosts2")],
        data.join("known_hosts"),
    );
    let questions = Questions::default();
    let prompter = WindowPrompter {
        app: app.handle().clone(),
        questions: questions.clone(),
    };
    app.manage(questions);
    app.manage(Workspace::new(config, host_keys, Arc::new(prompter)));
    Ok(())
}

fn path_variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
