#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod controller;
mod desktop;
mod worker;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

use anyhow::Result;
use slint::ComponentHandle;
use tracing_subscriber::EnvFilter;

slint::include_modules!();

thread_local! {
    static UI_STATE: RefCell<Option<Rc<RefCell<controller::ControllerState>>>> =
        const { RefCell::new(None) };
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    tracing::info!(
        "Starting Codiac Tasks v{} (schema v{})",
        codiac_core::version(),
        codiac_storage::schema_version()
    );

    let app = AppWindow::new()?;
    let weak_app = app.as_weak();

    // Desktop tray & global hotkey channels
    let (desktop_tx, desktop_rx) = mpsc::channel();
    let _desktop_handles = desktop::DesktopHandles::init(desktop_tx);

    // Background DB worker pushes updates straight to the Slint event loop (0% idle CPU)
    let db_tx = worker::spawn_worker(move |update| {
        let weak = weak_app.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(a) = weak.upgrade() {
                UI_STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        controller::apply_worker_update(&a, st, update);
                    }
                });
            }
        });
    });

    let (_controller, state_rc) = controller::AppController::bind(&app, db_tx, desktop_rx);
    UI_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state_rc);
    });

    // Close-to-tray behavior when enabled
    let close_weak = app.as_weak();
    app.window().on_close_requested(move || {
        if let Some(a) = close_weak.upgrade() {
            if a.get_set_close_to_tray() && a.get_focus_running() {
                let _ = a.hide();
                return slint::CloseRequestResponse::KeepWindowShown;
            }
        }
        slint::CloseRequestResponse::HideWindow
    });

    app.run()?;
    Ok(())
}
