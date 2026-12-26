//! The tray icon, visible only while a timer is active.

use crate::{controller::Controller, log, window};
use countdown_core::{
    timer::{Phase, Snapshot, Timer},
    tray as art,
};
use std::sync::Arc;
use tauri::{
    image::Image,
    menu::{Menu, MenuEvent, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Wry,
};

const ID: &str = "timer";
const OPEN: &str = "open";
const PAUSE: &str = "pause";
const ADD: &str = "add";
const CANCEL: &str = "cancel";

/// The menu items whose text or state changes.
struct Items {
    pause: MenuItem<Wry>,
    add: MenuItem<Wry>,
}

/// Creates the icon hidden. Call on the main thread.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let open = item(OPEN, "Open")?;
    let pause = item(PAUSE, "Pause")?;
    let add = item(ADD, "Add 5 minutes")?;
    let cancel = item(CANCEL, "Cancel timer")?;
    let menu = Menu::with_items(app, &[&open, &pause, &add, &cancel])?;
    app.manage(Items { pause, add });

    let tray = TrayIconBuilder::with_id(ID)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu)
        .on_tray_icon_event(on_icon)
        .build(app)?;
    tray.set_visible(false)
}

fn on_menu(app: &AppHandle, event: MenuEvent) {
    if event.id() == OPEN {
        return window::bring_to_front(app);
    }
    let Some(controller) = app.try_state::<Arc<Controller>>() else {
        return;
    };
    // A click that arrives too late is simply ignored.
    let _ = match event.id().as_ref() {
        PAUSE if controller.state().1.phase == Phase::Paused => controller.command(Timer::resume),
        PAUSE => controller.command(Timer::pause),
        ADD => controller.command(|timer, now| timer.add_time(5, now)),
        CANCEL => controller.command(Timer::cancel),
        _ => return,
    };
}

fn on_icon(tray: &TrayIcon, event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        window::bring_to_front(tray.app_handle());
    }
}

/// What the tray currently shows, so that it only changes when needed.
#[derive(Default)]
pub struct View {
    shown: Option<(String, String, Phase)>,
}

impl View {
    pub fn update(&mut self, app: &AppHandle, timer: &Snapshot) {
        let wanted = describe(timer);
        if wanted == self.shown {
            return;
        }
        let Some(tray) = app.tray_by_id(ID) else {
            return;
        };
        if let Err(error) = self.show(app, &tray, timer, wanted) {
            log!("Could not update the tray icon: {error}");
        }
    }

    fn show(
        &mut self,
        app: &AppHandle,
        tray: &TrayIcon,
        timer: &Snapshot,
        wanted: Option<(String, String, Phase)>,
    ) -> tauri::Result<()> {
        let Some((label, tooltip, phase)) = &wanted else {
            tray.set_visible(false)?;
            self.shown = None;
            return Ok(());
        };
        let previous = self.shown.as_ref();
        if previous.map(|p| &p.0) != Some(label) {
            tray.set_icon(Some(Image::new_owned(
                art::icon(label, timer.action),
                art::SIZE,
                art::SIZE,
            )))?;
        }
        tray.set_tooltip(Some(tooltip))?;
        if previous.map(|p| p.2) != Some(*phase) {
            if let Some(items) = app.try_state::<Items>() {
                let paused = *phase == Phase::Paused;
                items
                    .pause
                    .set_text(if paused { "Resume" } else { "Pause" })?;
                let counting = matches!(phase, Phase::Running | Phase::Paused);
                items.pause.set_enabled(counting)?;
                items.add.set_enabled(counting)?;
            }
        }
        if previous.is_none() {
            tray.set_visible(true)?;
        }
        self.shown = wanted;
        Ok(())
    }
}

/// Icon label, tooltip and phase, or nothing while no timer is active.
fn describe(timer: &Snapshot) -> Option<(String, String, Phase)> {
    let action = timer.action.title();
    let left = art::time_left(timer.remaining_ms);
    let (label, tooltip) = match timer.phase {
        Phase::Running => (
            art::label(timer.remaining_ms),
            format!("{action} in {left}"),
        ),
        Phase::Paused => (
            art::label(timer.remaining_ms),
            format!("Paused: {action}, {left} left"),
        ),
        Phase::ClosingApps => ("0".into(), format!("{action}: closing your apps")),
        Phase::Finishing => ("0".into(), format!("{action}: time's up")),
        _ => return None,
    };
    Some((label, tooltip, timer.phase))
}
