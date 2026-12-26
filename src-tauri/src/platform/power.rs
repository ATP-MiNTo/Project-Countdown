//! Keeping the PC awake. The setting belongs to the thread that makes it, so
//! one thread both sets and clears it for as long as the program runs.

use crate::log;
use std::{
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_AWAYMODE_REQUIRED, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, EXECUTION_STATE,
};

const PATIENCE: Duration = Duration::from_millis(500);

enum Message {
    Set(bool),
    Wait(Sender<()>),
}

pub struct KeepAwake(Sender<Message>);

impl KeepAwake {
    /// `report` hears whether each request to stay awake worked.
    pub fn spawn(report: impl Fn(bool) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || {
                for message in receiver {
                    match message {
                        Message::Set(true) => report(stay_awake()),
                        Message::Set(false) => {
                            set(ES_CONTINUOUS);
                        }
                        // The sender may have given up waiting.
                        Message::Wait(done) => drop(done.send(())),
                    }
                }
            });
        if let Err(error) = spawned {
            log!("Could not start keeping the PC awake: {error}");
        }
        Self(sender)
    }

    pub fn set(&self, on: bool) {
        if self.0.send(Message::Set(on)).is_err() {
            log!("The keep-awake thread has stopped.");
        }
    }

    /// Waits until earlier requests have taken effect.
    pub fn wait(&self) {
        let (done, finished) = mpsc::channel();
        if self.0.send(Message::Wait(done)).is_ok() {
            // Going on without an answer is better than hanging.
            let _ = finished.recv_timeout(PATIENCE);
        }
    }
}

fn stay_awake() -> bool {
    let base = ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
    // Some PCs refuse away mode, so try again without it.
    let ok = set(base | ES_AWAYMODE_REQUIRED) || set(base);
    if !ok {
        log!("Windows refused to keep the PC awake.");
    }
    ok
}

/// Returns false when Windows refused.
fn set(flags: EXECUTION_STATE) -> bool {
    // SAFETY: takes flags only and affects the calling thread.
    unsafe { SetThreadExecutionState(flags) }.0 != 0
}
