//! The warning notification.

use crate::{controller::Controller, log, window};
use countdown_core::{
    action::Action,
    toast::{self, Activation},
};
use std::{fs, path::PathBuf, sync::Arc, thread};
use tauri::{AppHandle, Manager};
use tauri_winrt_notification::{IconCrop, Scenario, Toast};
use windows::{core::HSTRING, UI::Notifications::ToastNotificationManager};

const DISPLAY_NAME: &str = "Project Countdown";
const WARNING_ICON: &[u8] = include_bytes!("../icons/warning.png");

/// Gives the program a notification identity. Returns where the icon was saved.
pub fn register(app: &AppHandle) -> Option<PathBuf> {
    let id = &app.config().identifier;
    if let Err(error) = crate::platform::identity::register(id, DISPLAY_NAME) {
        log!("Could not register for notifications: {error}");
    }
    let dir = app.path().app_local_data_dir().ok()?;
    let path = dir.join("warning.png");
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(&path, WARNING_ICON))
        .ok()?;
    Some(path)
}

/// Removes a warning that no longer applies. A "reminder" stays up until then.
pub fn clear(app: &AppHandle) {
    let id = HSTRING::from(&app.config().identifier);
    let cleared = ToastNotificationManager::History().and_then(|history| history.ClearWithId(&id));
    if let Err(error) = cleared {
        log!("Could not remove the notification: {error}");
    }
}

/// Shows the warning. A failure is logged and changes nothing else.
pub fn warn(
    controller: Arc<Controller>,
    generation: u64,
    action: Action,
    seconds: u64,
    icon: Option<PathBuf>,
) {
    let spawned = thread::Builder::new()
        .name("notification".into())
        .spawn(move || {
            let id = controller.app().config().identifier.clone();
            let mut toast = Toast::new(&id)
                .title(&toast::warning_title(action, seconds))
                .scenario(Scenario::Reminder)
                .launch(&Activation::Open(generation).encode())
                .add_button("Cancel timer", &Activation::Cancel(generation).encode())
                .on_activated(move |argument| {
                    activated(&controller, argument.as_deref());
                    Ok(())
                });
            if let Some(icon) = &icon {
                toast = toast.icon(icon, IconCrop::Square, "Warning");
            }
            if let Err(error) = toast.show() {
                log!("Could not show the notification: {error}");
            }
        });
    if let Err(error) = spawned {
        log!("Could not show the notification: {error}");
    }
}

fn activated(controller: &Arc<Controller>, argument: Option<&str>) {
    // A notification from an earlier timer changes nothing.
    match argument.and_then(Activation::decode) {
        Some(Activation::Cancel(generation)) => {
            let _ = controller.command(|timer, now| timer.cancel_generation(generation, now));
        }
        Some(Activation::Open(generation)) => {
            let _ = controller.command(|timer, _| timer.open_prompt(generation));
            window::bring_to_front(controller.app());
        }
        None => window::bring_to_front(controller.app()),
    }
}
