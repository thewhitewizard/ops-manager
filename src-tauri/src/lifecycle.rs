//! Keeps the application running for its routines and checks once its window is
//! closed, and shows notifications.
//!
//! The window is really destroyed, which frees the web view: waiting costs
//! little more than the icon in the notification area.

use std::sync::Arc;

use ops_core::{
    Workspace,
    alerts::{self, Alert, Alerts, Notice},
    assistant::Assistant,
    broadcast::Broadcasts,
    checks::{self, Checks},
    database::Databases,
    routines::{Observer, Outcome, Routine, Routines, Run},
    transfer::Transfers,
    tunnel::Tunnels,
};
use tauri::{
    App, AppHandle, Emitter, Manager, WebviewWindowBuilder,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_notification::NotificationExt;

use crate::questions::Questions;

const WINDOW: &str = "main";
const TRAY: &str = "main";
const ROUTINES_CHANGED: &str = "routines-changed";
const CHECKS_CHANGED: &str = "checks-changed";

/// Shows the window, opening it again if it was closed.
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let app = app.clone();
    // Creating a window from an event handler would deadlock on Windows.
    std::thread::spawn(move || {
        let Some(config) = app.config().app.windows.first().cloned() else {
            return;
        };
        let opened = WebviewWindowBuilder::from_config(&app, &config).and_then(|it| it.build());
        if let Err(error) = opened {
            tracing::error!("the window could not be opened: {error}");
        }
    });
}

pub fn create_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Ops Manager", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("Ops Manager")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?.set_visible(stays_open(app.handle()))
}

/// Whether the application goes on without a window.
pub fn stays_open(app: &AppHandle) -> bool {
    let routines = app.try_state::<Arc<Routines>>();
    let checks = app.try_state::<Arc<Checks>>();
    routines.is_some_and(|routines| routines.has_enabled())
        || checks.is_some_and(|checks| checks.has_enabled())
}

/// Shows the icon only while the application goes on without a window.
fn update_tray(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_visible(stays_open(app));
    }
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let notification = app.notification().builder().title(title).body(body);
    if let Err(error) = notification.show() {
        tracing::warn!("a notification could not be shown: {error}");
    }
}

/// Ends what only made sense with a window.
pub fn window_closed(app: &AppHandle) {
    app.state::<Arc<Workspace>>().close_shells();
    app.state::<Tunnels>().close_all();
    app.state::<Databases>().close_all();
    end_transfers(app);
    app.state::<Questions>().cancel_all();
    app.state::<Assistant>().forget_all();
    app.state::<Broadcasts>().stop_all();
}

/// Stops copies without leaving half of a file anywhere.
pub fn end_transfers(app: &AppHandle) {
    tauri::async_runtime::block_on(app.state::<Transfers>().close());
}

/// Tells the interface and the user about routines.
pub struct RoutineObserver(pub AppHandle);

impl Observer for RoutineObserver {
    fn changed(&self) {
        let _ = self.0.emit(ROUTINES_CHANGED, ());
        update_tray(&self.0);
    }

    fn failed(&self, routine: &Routine, run: &Run) {
        let reason = match &run.outcome {
            Outcome::Finished { code } => format!("Ended with code {code}"),
            Outcome::Failed { message } => message.clone(),
        };
        let title = format!("{} failed on {}", routine.name, run.host);
        notify(&self.0, &title, &reason);
    }
}

/// Tells the interface about checks, and gathers what the user should know.
pub struct CheckObserver {
    pub app: AppHandle,
    pub alerts: Arc<Alerts>,
}

impl checks::Observer for CheckObserver {
    fn changed(&self) {
        let _ = self.app.emit(CHECKS_CHANGED, ());
        update_tray(&self.app);
    }

    fn alert(&self, alert: Alert) {
        self.alerts.raise(alert);
    }
}

/// Shows what the core decided to tell the user.
pub struct NoticeObserver(pub AppHandle);

impl alerts::Observer for NoticeObserver {
    fn notify(&self, notice: &Notice) {
        notify(&self.0, &notice.title, &notice.body);
    }
}
