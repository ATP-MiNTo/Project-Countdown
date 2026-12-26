//! Looking for a newer release and installing it. The window only gets one line
//! of text and a button; it has no access to the updater.

use crate::{controller::Controller, log, window};
use countdown_core::update::{self, hub, signature, store, Mode, Notice};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const EVENT: &str = "update";
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// How long HomeBase gets to stop the program after saying it will.
const HOMEBASE_PATIENCE: Duration = Duration::from_secs(120);

/// The `update` folder in the app's own data folder.
pub fn folder(local_data: PathBuf) -> PathBuf {
    local_data.join("update")
}

pub struct Updates {
    mode: Mode,
    /// `None` when this build cannot update, and then nothing here runs.
    pubkey: Option<String>,
    found: Mutex<Option<Update>>,
    notice: Mutex<Option<Notice>>,
    /// HomeBase agreed to install. It is asked once per run.
    asked: AtomicBool,
}

impl Updates {
    pub fn new(mode: Mode, pubkey: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            mode,
            pubkey,
            found: Mutex::new(None),
            notice: Mutex::new(None),
            asked: AtomicBool::new(false),
        })
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn show(&self, app: &AppHandle, notice: Notice) {
        *self.notice.lock().unwrap_or_else(PoisonError::into_inner) = Some(notice.clone());
        if let Err(error) = app.emit_to(window::MAIN, EVENT, notice) {
            log!("Could not update the window: {error}");
        }
    }

    fn found(&self) -> Option<Update> {
        self.found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Looks once, in the background. A failure changes nothing on screen.
    pub fn check(self: &Arc<Self>, app: AppHandle) {
        if self.pubkey.is_none() {
            return;
        }
        let updates = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let checked = tauri::async_runtime::block_on(async {
                    app.updater_builder()
                        .timeout(CHECK_TIMEOUT)
                        // The default tears the app down even if the installer
                        // then fails to start.
                        .on_before_exit(|| {})
                        .build()?
                        .check()
                        .await
                });
                match checked {
                    Ok(Some(found))
                        if update::is_newer(&found.version, env!("CARGO_PKG_VERSION")) =>
                    {
                        let notice = Notice::available(&found.version, &updates.mode);
                        *updates.found.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
                        updates.show(&app, notice);
                    }
                    Ok(_) => {}
                    Err(_) => log!("Could not check for updates."),
                }
            });
        if let Err(error) = spawned {
            log!("Could not check for updates: {error}");
        }
    }

    /// The Update button. Does nothing unless the timer is idle and no update
    /// is running already.
    pub fn install(self: &Arc<Self>, controller: &Arc<Controller>) {
        let Some(found) = self.found() else {
            return;
        };
        if self.mode == Mode::Notify || self.asked.load(Ordering::SeqCst) {
            return;
        }
        if controller.command(|timer, _| timer.begin_update()).is_err() {
            return;
        }
        let app = controller.app().clone();
        self.show(&app, Notice::downloading());
        let updates = Arc::clone(self);
        let worker = Arc::clone(controller);
        let spawned = thread::Builder::new().name("update".into()).spawn(move || {
            // Coming back at all means that nothing was installed.
            let notice = updates.run(&app, found);
            updates.show(&app, notice);
            worker.change(|timer, _| timer.end_update());
        });
        if let Err(error) = spawned {
            log!("Could not start the update: {error}");
            self.show(controller.app(), Notice::failed());
            controller.change(|timer, _| timer.end_update());
        }
    }

    fn run(&self, app: &AppHandle, mut found: Update) -> Notice {
        let Some(pubkey) = &self.pubkey else {
            return Notice::failed();
        };
        found.timeout = Some(DOWNLOAD_TIMEOUT);
        match &self.mode {
            Mode::Standalone => {
                let Some(bytes) = download(&found) else {
                    return Notice::failed();
                };
                self.show(app, Notice::installing());
                // On success this starts the installer and ends the program.
                if found.install(bytes).is_err() {
                    log!("Could not start the installer.");
                }
                Notice::failed()
            }
            Mode::Managed { port, token } => {
                let saved = app
                    .path()
                    .app_local_data_dir()
                    .is_ok_and(|dir| save(&found, &folder(dir), pubkey));
                if !saved {
                    return Notice::failed();
                }
                self.show(app, Notice::installing());
                if !hub::request_install(*port, token, &found.version) {
                    log!("HomeBase did not take the update.");
                    return Notice::refused();
                }
                self.asked.store(true, Ordering::SeqCst);
                thread::sleep(HOMEBASE_PATIENCE);
                log!("HomeBase did not stop the program.");
                Notice::abandoned()
            }
            Mode::Notify => Notice::failed(),
        }
    }
}

/// The plugin checks the signature before it returns the bytes.
fn download(found: &Update) -> Option<Vec<u8>> {
    let downloaded = tauri::async_runtime::block_on(found.download(|_, _| {}, || {}));
    if downloaded.is_err() {
        log!("Could not download the update.");
    }
    downloaded.ok()
}

/// Leaves a verified copy of this version in `dir`, downloading it if needed.
fn save(found: &Update, dir: &Path, pubkey: &str) -> bool {
    let verified = || {
        store::record(dir).is_some_and(|record| record.version == found.version)
            && store::installer(dir).is_some_and(|bytes| {
                signature::verify(&bytes, &found.signature, pubkey, &found.version)
            })
    };
    if verified() {
        return true;
    }
    let Some(bytes) = download(found) else {
        return false;
    };
    let record = store::Record {
        version: found.version.clone(),
        signature: found.signature.clone(),
    };
    // Read back, so that what install mode will find is what was checked.
    let ok = store::save(dir, &record, &bytes) && verified();
    if !ok {
        log!("Could not save the update.");
        store::remove(dir);
    }
    ok
}
