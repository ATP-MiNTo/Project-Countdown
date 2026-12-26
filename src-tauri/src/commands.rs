//! What the window may ask for. Everything is checked here or in the core.

use crate::{controller::Controller, update::Updates};
use countdown_core::{
    action::Action,
    parse::{self, Hms, BOX_MAX},
    settings::Settings,
    timer::{Request, Snapshot, Timer, TimerError},
    update::Notice,
};
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, State};

type App<'a> = State<'a, Arc<Controller>>;

#[derive(Serialize)]
pub struct AppState {
    revision: u64,
    timer: Snapshot,
    settings: Settings,
    update: Option<Notice>,
}

fn refused(error: TimerError) -> String {
    error.message().into()
}

#[tauri::command]
pub fn get_state(controller: App, updates: State<Arc<Updates>>) -> AppState {
    let (revision, timer, settings) = controller.state();
    AppState {
        revision,
        timer,
        settings,
        update: updates.notice(),
    }
}

#[tauri::command]
pub fn start_update(controller: App, updates: State<Arc<Updates>>) {
    updates.install(controller.inner());
}

#[tauri::command]
pub fn start(
    controller: App,
    action: Action,
    hours: u32,
    minutes: u32,
    seconds: u32,
    force: bool,
) -> Result<(), String> {
    if [hours, minutes, seconds]
        .iter()
        .any(|&v| u64::from(v) > BOX_MAX)
    {
        return Err(refused(TimerError::InvalidInput));
    }
    let request = Request {
        action,
        seconds: Hms {
            hours,
            minutes,
            seconds,
        }
        .total_seconds(),
        force,
    };
    controller
        .command(|timer, now| timer.start(request, now))
        .map_err(refused)?;
    controller.remember(Settings {
        action,
        hours,
        minutes,
        seconds,
        force,
    });
    Ok(())
}

#[tauri::command]
pub fn pause(controller: App) -> Result<(), String> {
    controller.command(Timer::pause).map_err(refused)
}

#[tauri::command]
pub fn resume(controller: App) -> Result<(), String> {
    controller.command(Timer::resume).map_err(refused)
}

#[tauri::command]
pub fn add_time(controller: App, minutes: u64) -> Result<(), String> {
    controller
        .command(|timer, now| timer.add_time(minutes, now))
        .map_err(refused)
}

#[tauri::command]
pub fn cancel(controller: App) -> Result<(), String> {
    controller.command(Timer::cancel).map_err(refused)
}

#[tauri::command]
pub fn dismiss(controller: App) -> Result<(), String> {
    controller.command(Timer::dismiss).map_err(refused)
}

#[tauri::command]
pub fn parse_time(text: String) -> Result<Hms, String> {
    parse::parse_time(&text).map_err(|error| error.message().into())
}

/// The Cancel and Close buttons of the idle screens.
#[tauri::command]
pub fn quit(app: AppHandle) -> Result<(), String> {
    if crate::window::countdown_active() {
        return Err(refused(TimerError::NotNow));
    }
    app.exit(0);
    Ok(())
}
