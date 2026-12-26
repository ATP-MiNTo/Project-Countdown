//! Sends changes to the window and the tray from its own thread, since some of
//! those calls wait for the main thread.

use crate::{log, notify, tray, window};
use countdown_core::timer::{Phase, Snapshot, WARNING_MS};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};
use tauri::{AppHandle, Emitter};

pub const STATE_EVENT: &str = "state";

#[derive(Clone, Serialize)]
pub struct Update {
    /// Lets the window drop an update older than one it already has.
    pub revision: u64,
    pub timer: Snapshot,
}

enum Message {
    State(Box<Update>),
    Attention,
    Show,
}

/// Whether a warning on screen still says something true.
fn warning_applies(timer: &Snapshot) -> bool {
    match timer.phase {
        Phase::Running => timer.remaining_ms <= WARNING_MS,
        Phase::ClosingApps | Phase::Finishing => true,
        _ => false,
    }
}

pub struct Publisher {
    sender: Sender<Message>,
    revision: AtomicU64,
}

impl Publisher {
    pub fn spawn(app: AppHandle) -> Self {
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("publisher".into())
            .spawn(move || {
                let mut shown: Option<Snapshot> = None;
                let mut tray = tray::View::default();
                for message in receiver {
                    match message {
                        Message::State(update) => {
                            if shown.as_ref() == Some(&update.timer) {
                                continue;
                            }
                            tray.update(&app, &update.timer);
                            if shown.as_ref().is_some_and(warning_applies)
                                && !warning_applies(&update.timer)
                            {
                                notify::clear(&app);
                            }
                            if let Err(error) = app.emit_to(window::MAIN, STATE_EVENT, &*update) {
                                log!("Could not update the window: {error}");
                            }
                            shown = Some(update.timer);
                        }
                        Message::Attention => window::request_attention(&app),
                        Message::Show => window::bring_to_front(&app),
                    }
                }
            });
        if let Err(error) = spawned {
            log!("Could not start the window updates: {error}");
        }
        Self {
            sender,
            revision: AtomicU64::new(0),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    pub fn publish(&self, timer: Snapshot) {
        let revision = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        self.send(Message::State(Box::new(Update { revision, timer })));
    }

    pub fn request_attention(&self) {
        self.send(Message::Attention);
    }

    pub fn show_window(&self) {
        self.send(Message::Show);
    }

    fn send(&self, message: Message) {
        // Only fails when the thread is gone, which was already logged.
        let _ = self.sender.send(message);
    }
}
