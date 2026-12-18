#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod lifecycle;
mod questions;
mod vault;

use std::{error::Error, path::PathBuf, sync::Arc};

use ops_core::{
    HostKeyStore, Workspace, alerts::Alerts, assistant::Assistant, broadcast::Broadcasts,
    checks::Checks, commands::Commands, database::Databases, favorites::Favorites,
    routines::Routines, transfer::Transfers, tunnel::Tunnels,
};
use tauri::{App, Manager, RunEvent, WindowEvent};
use tracing_subscriber::EnvFilter;

use crate::{
    lifecycle::{CheckObserver, NoticeObserver, RoutineObserver},
    questions::{Questions, WindowPrompter},
    vault::Keychain,
};

/// Points at another SSH configuration, for instance the demo hosts.
const CONFIG_VARIABLE: &str = "OPS_MANAGER_SSH_CONFIG";
/// Overrides where Ops Manager keeps host keys, commands and routines.
const DATA_VARIABLE: &str = "OPS_MANAGER_DATA_DIR";
/// Overrides where routines write their results.
const RESULTS_VARIABLE: &str = "OPS_MANAGER_RESULTS_DIR";
/// Overrides where files are downloaded.
const DOWNLOADS_VARIABLE: &str = "OPS_MANAGER_DOWNLOADS_DIR";

/// Where files are downloaded, unless the user chooses.
pub struct Downloads(PathBuf);

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let mut builder = tauri::Builder::default();
    // Two instances would run every routine twice, unless they have separate
    // data. Has to be the first plugin.
    if path_variable(DATA_VARIABLE).is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            lifecycle::show_window(app);
        }));
    }
    builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::list_hosts,
            commands::open_shell,
            commands::open_local_shell,
            commands::describe_computer,
            commands::write_shell,
            commands::resize_shell,
            commands::acknowledge_output,
            commands::close_shell,
            commands::list_containers,
            commands::control_containers,
            commands::list_tunnels,
            commands::open_tunnel,
            commands::close_tunnel,
            commands::list_favorites,
            commands::save_favorite,
            commands::delete_favorite,
            commands::list_databases,
            commands::save_database,
            commands::delete_database,
            commands::test_database,
            commands::find_databases,
            commands::open_database,
            commands::close_database,
            commands::run_sql,
            commands::cancel_sql,
            commands::list_schemas,
            commands::list_names,
            commands::list_objects,
            commands::list_columns,
            commands::object_definition,
            commands::ping_host,
            commands::read_usage,
            commands::list_disks,
            commands::list_sessions,
            commands::close_sessions,
            commands::list_windows,
            commands::create_window,
            commands::close_window,
            commands::restart_window,
            commands::launch_claude,
            commands::create_project,
            commands::docker_usage,
            commands::docker_leftovers,
            commands::clean_up_docker,
            commands::list_folder,
            commands::read_file,
            commands::locate_shell,
            commands::choose_destination,
            commands::download,
            commands::choose_sources,
            commands::preview_upload,
            commands::upload,
            commands::list_transfers,
            commands::remove_transfer,
            commands::reveal_transfer,
            commands::answer_question,
            commands::list_commands,
            commands::save_command,
            commands::delete_command,
            commands::script_variables,
            commands::render_script,
            commands::list_checks,
            commands::save_check,
            commands::delete_check,
            commands::enable_check,
            commands::run_check,
            commands::list_routines,
            commands::save_routine,
            commands::delete_routine,
            commands::enable_routine,
            commands::run_routine,
            commands::list_runs,
            commands::read_output,
            commands::open_results,
            commands::ask_assistant,
            commands::run_suggestion,
            commands::broadcast,
            commands::stop_broadcast,
            commands::stop_assistant,
            commands::forget_assistant,
        ])
        .build(tauri::generate_context!())
        .expect("Ops Manager could not start")
        .run(|app, event| match event {
            RunEvent::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => lifecycle::window_closed(app),
            RunEvent::Exit => lifecycle::end_transfers(app),
            // Without a code, the last window was closed: nobody asked to quit.
            RunEvent::ExitRequested {
                code: None, api, ..
            } if lifecycle::stays_open(app) => api.prevent_exit(),
            _ => {}
        });
}

fn setup(app: &mut App) -> Result<(), Box<dyn Error>> {
    let ssh = app.path().home_dir()?.join(".ssh");
    let custom_data = path_variable(DATA_VARIABLE);
    let keychain = match &custom_data {
        Some(directory) => Keychain::new(format!("Ops Manager ({})", directory.display())),
        None => Keychain::new("Ops Manager".into()),
    };
    let data = match custom_data {
        Some(directory) => directory,
        None => app.path().app_data_dir()?,
    };
    let results = match path_variable(RESULTS_VARIABLE) {
        Some(directory) => directory,
        None => app.path().document_dir()?.join("Ops Manager"),
    };
    let downloads = match path_variable(DOWNLOADS_VARIABLE) {
        Some(directory) => directory,
        None => app.path().download_dir()?,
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
    let workspace = Arc::new(Workspace::new(config, host_keys, Arc::new(prompter)));
    let observer = Arc::new(RoutineObserver(app.handle().clone()));
    let routines = Arc::new(Routines::new(&data, results, workspace.clone(), observer));
    let notices = Arc::new(NoticeObserver(app.handle().clone()));
    let alerts = Arc::new(Alerts::new(&data, notices));
    let observer = Arc::new(CheckObserver {
        app: app.handle().clone(),
        alerts: alerts.clone(),
    });
    let checks = Arc::new(Checks::new(&data, workspace.clone(), observer));
    app.manage(Tunnels::new(workspace.clone()));
    app.manage(Databases::new(&data, workspace.clone(), Arc::new(keychain)));
    app.manage(Transfers::new(workspace.clone()));
    app.manage(Downloads(downloads));
    app.manage(workspace);
    app.manage(Assistant::default());
    app.manage(Broadcasts::default());
    app.manage(Commands::new(&data));
    app.manage(Favorites::new(&data));
    app.manage(routines.clone());
    app.manage(checks.clone());
    app.manage(alerts);
    lifecycle::create_tray(app)?;
    tauri::async_runtime::spawn(routines.follow_schedules());
    tauri::async_runtime::spawn(checks.follow());
    Ok(())
}

fn path_variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
