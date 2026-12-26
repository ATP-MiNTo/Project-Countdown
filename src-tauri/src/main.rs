#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod controller;
mod notify;
mod platform;
mod publisher;
mod tray;
mod update;
mod window;

use controller::Controller;
use countdown_core::{
    launch, server,
    update::{self as updating, install, store, Mode},
};
use std::{process::ExitCode, sync::Arc};
use tauri::{Manager, WindowEvent};

/// Writes a line to stderr, which HomeBase shows in its log. A closed pipe is ignored.
macro_rules! log {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}
pub(crate) use log;

fn main() -> ExitCode {
    // First, before any thread exists, so that no program started later
    // (shutdown.exe, the web view, an installer) inherits the token.
    let token = take_token();
    let context: tauri::Context = tauri::generate_context!();
    let pubkey = updating::configured_pubkey(context.config().plugins.0.get("updater"));
    let args = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned());
    // Before anything else: install mode has no window, server or plugin.
    if install::requested(args) {
        return install_update(&context.config().identifier, pubkey.as_deref());
    }
    let var = |name| std::env::var(name).ok();
    let mode = Mode::decide(
        var("HOMEBASE").as_deref(),
        var("HOMEBASE_DESKTOP_UPDATE").as_deref(),
        var("HOMEBASE_HUB_URL").as_deref(),
        token.as_deref(),
    );

    let port = match launch::port(std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()))
    {
        Ok(port) => port,
        Err(error) => {
            log!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let mut builder = tauri::Builder::default()
        // First, so that a second copy exits before it does anything else.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::bring_to_front(app);
        }));
    // Without a key the plugin is not there at all.
    if pubkey.is_some() {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let result = builder
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::start,
            commands::pause,
            commands::resume,
            commands::add_time,
            commands::cancel,
            commands::dismiss,
            commands::parse_time,
            commands::quit,
            commands::start_update,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let controller = Controller::create(&handle)?;
            app.manage(Arc::clone(&controller));

            let main = app
                .get_webview_window(window::MAIN)
                .ok_or("the main window is missing")?;
            window::keep_running_on_close(&main)?;

            // The window exists by now, so health may answer.
            if let Some(port) = port {
                start_server(port, token, &handle)?;
            }

            // Only the first copy gets this far, so the files are its own.
            if let Ok(dir) = app.path().app_local_data_dir() {
                store::tidy(&update::folder(dir), env!("CARGO_PKG_VERSION"));
            }
            let updates = update::Updates::new(mode, pubkey);
            app.manage(Arc::clone(&updates));
            updates.check(handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != window::MAIN {
                return;
            }
            match event {
                // Never prevented: the X during a countdown is handled before this.
                WindowEvent::CloseRequested { .. } => {
                    if let Some(controller) = window.try_state::<Arc<Controller>>() {
                        controller.prepare_exit();
                    }
                }
                WindowEvent::Destroyed => window.app_handle().exit(0),
                _ => {}
            }
        })
        .run(context);

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log!("Project Countdown could not start: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads the hub token and removes it from the environment.
fn take_token() -> Option<String> {
    const NAME: &str = "HOMEBASE_HUB_TOKEN";
    let token = std::env::var(NAME).ok().filter(|t| !t.is_empty());
    std::env::remove_var(NAME);
    token
}

/// `--install-update`: HomeBase runs this after it has stopped the app.
fn install_update(identifier: &str, pubkey: Option<&str>) -> ExitCode {
    // The folder `app_local_data_dir` names, found without an app.
    let dir = dirs::data_local_dir().map(|dir| update::folder(dir.join(identifier)));
    let install = install::Install {
        homebase: std::env::var_os("HOMEBASE").is_some_and(|v| v == "1"),
        pubkey,
        dir: dir.as_deref(),
        current: env!("CARGO_PKG_VERSION"),
    };
    ExitCode::from(install.run(
        || platform::install::lock(identifier),
        platform::install::start_installer,
        |line| log!("{line}"),
    ))
}

fn start_server(port: u16, token: Option<String>, app: &tauri::AppHandle) -> Result<(), String> {
    let config = server::Config { port, token };
    let app = app.clone();
    let served = server::bind(port)
        .and_then(|listener| server::serve(listener, config, move || window::bring_to_front(&app)));
    if let Err(error) = served {
        // Returning an error from setup would panic, so leave with the reason.
        log!("Could not listen on 127.0.0.1:{port}: {error}");
        std::process::exit(1);
    }
    Ok(())
}
