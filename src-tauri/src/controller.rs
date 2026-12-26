//! Owns the timer, ticks it and carries out its effects.
//!
//! Nothing here blocks while the timer is locked: every effect is handed to
//! another thread. A slow tick would otherwise look like a missed timer.

use crate::{
    log, notify,
    platform::{apps, clock::InterruptClock, power::KeepAwake, shutdown},
    publisher::Publisher,
    window,
};
use countdown_core::{
    action::Action,
    clock::Clock,
    command::Failure,
    settings::Settings,
    timer::{Effect, Snapshot, Timer, TimerError},
};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

const TICK: Duration = Duration::from_millis(200);

pub struct Controller {
    app: AppHandle,
    timer: Mutex<Timer>,
    clock: InterruptClock,
    keep_awake: KeepAwake,
    publisher: Publisher,
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    warning_icon: Option<PathBuf>,
    dry_run: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Controller {
    /// Call on the main thread, during setup.
    pub fn create(app: &AppHandle) -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        let dry_run = std::env::var_os("COUNTDOWN_DRY_RUN").is_some_and(|v| v == "1");
        let settings_path = app.path().app_config_dir()?.join("settings.json");
        let settings = Settings::load(&settings_path);
        let first_generation = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);

        let controller = Arc::new_cyclic(|weak: &std::sync::Weak<Self>| {
            let weak = weak.clone();
            Self {
                app: app.clone(),
                timer: Mutex::new(Timer::new(dry_run, first_generation)),
                clock: InterruptClock,
                keep_awake: KeepAwake::spawn(move |ok| {
                    if let Some(controller) = weak.upgrade() {
                        controller.change(|timer, _| {
                            timer.set_keep_awake_failed(!ok);
                            Vec::new()
                        });
                    }
                }),
                publisher: Publisher::spawn(app.clone()),
                settings: Mutex::new(settings),
                settings_path,
                warning_icon: notify::register(app),
                dry_run,
            }
        });

        crate::tray::create(app)?;

        let driver = Arc::clone(&controller);
        thread::Builder::new()
            .name("timer".into())
            .spawn(move || loop {
                thread::sleep(TICK);
                driver.change(|timer, now| timer.tick(now));
            })?;
        Ok(controller)
    }

    pub fn state(&self) -> (u64, Snapshot, Settings) {
        let timer = lock(&self.timer);
        let snapshot = timer.snapshot(self.clock.now_ms());
        let revision = self.publisher.revision();
        drop(timer);
        (revision, snapshot, lock(&self.settings).clone())
    }

    /// Runs a command on the timer and carries out what it asks for.
    pub fn command(
        self: &Arc<Self>,
        run: impl FnOnce(&mut Timer, u64) -> Result<Vec<Effect>, TimerError>,
    ) -> Result<(), TimerError> {
        let mut timer = lock(&self.timer);
        let effects = run(&mut timer, self.clock.now_ms())?;
        self.apply(&mut timer, effects);
        Ok(())
    }

    /// Like `command`, for events that cannot be refused.
    pub fn change(self: &Arc<Self>, run: impl FnOnce(&mut Timer, u64) -> Vec<Effect>) {
        let mut timer = lock(&self.timer);
        let effects = run(&mut timer, self.clock.now_ms());
        self.apply(&mut timer, effects);
    }

    /// Called with the timer locked, which keeps effects and updates in order.
    fn apply(self: &Arc<Self>, timer: &mut Timer, effects: Vec<Effect>) {
        window::set_countdown_active(timer.is_active());
        let mut effects = VecDeque::from(effects);
        while let Some(effect) = effects.pop_front() {
            match effect {
                Effect::KeepAwake(on) => self.keep_awake.set(on),
                Effect::Notify {
                    generation,
                    action,
                    seconds,
                } => self.notify(generation, action, seconds),
                Effect::RequestAttention => self.publisher.request_attention(),
                Effect::ShowWindow => self.publisher.show_window(),
                Effect::AskAppsToQuit { generation } => {
                    apps::ask_to_quit(Arc::clone(self), generation, self.dry_run);
                }
                Effect::RunAction {
                    generation,
                    action,
                    force,
                } => {
                    if let Err(error) = self.run_action(generation, action, force) {
                        // Reported here: the timer is already locked.
                        log!("Could not start the action: {error}");
                        let detail = format!("Could not be started: {error}");
                        let failure = Failure::new(action, force, detail);
                        effects.extend(timer.action_finished(generation, Err(failure)));
                    }
                }
            }
        }
        self.publisher.publish(timer.snapshot(self.clock.now_ms()));
    }

    pub fn is_closing(&self, generation: u64) -> bool {
        lock(&self.timer).is_closing(generation)
    }

    fn notify(self: &Arc<Self>, generation: u64, action: Action, seconds: u64) {
        notify::warn(
            Arc::clone(self),
            generation,
            action,
            seconds,
            self.warning_icon.clone(),
        );
    }

    fn run_action(
        self: &Arc<Self>,
        generation: u64,
        action: Action,
        force: bool,
    ) -> io::Result<()> {
        let controller = Arc::clone(self);
        let spawned = thread::Builder::new().name("action".into()).spawn(move || {
            // Normal sleep behaviour is back before the command runs.
            controller.keep_awake.wait();
            let result = shutdown::run(action, force, controller.dry_run);
            controller.change(|timer, _| timer.action_finished(generation, result));
        });
        spawned.map(drop)
    }

    pub fn remember(&self, settings: Settings) {
        if let Err(error) = settings.save(&self.settings_path) {
            log!("Could not save the settings: {error}");
        }
        *lock(&self.settings) = settings;
    }

    /// The window is closing: drop the timer and let the PC sleep again.
    pub fn prepare_exit(self: &Arc<Self>) {
        // Refused when there is no timer, which is fine.
        let _ = self.command(Timer::cancel);
        notify::clear(&self.app);
        self.keep_awake.wait();
    }

    pub fn app(&self) -> &AppHandle {
        &self.app
    }
}
