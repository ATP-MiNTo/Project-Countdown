//! The countdown as a deterministic state machine.
//!
//! Every call takes the current time in milliseconds and returns the work the
//! host has to do. Nothing here blocks or talks to the system.

mod snapshot;
#[cfg(test)]
mod tests;

pub use snapshot::{Phase, Snapshot};

use crate::{action::Action, apps::AppRow, command::Failure};

pub const WARNING_MS: u64 = 10_000;
pub const CLOSING_MS: u64 = 30_000;
pub const FINISHING_MS: u64 = 1_000;
/// A deadline found this far in the past was slept through.
pub const MISSED_AFTER_MS: u64 = 5_000;
pub const CANCELLED_NOTE_MS: u64 = 4_000;
/// With force close on, how long to wait before offering a way back from "Shutting down".
pub const EXECUTING_DISMISS_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub action: Action,
    pub seconds: u64,
    pub force: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    KeepAwake(bool),
    /// Show the warning for this timer.
    Notify {
        generation: u64,
        action: Action,
        /// Seconds left, rounded up, 1 to 10.
        seconds: u64,
    },
    RequestAttention,
    ShowWindow,
    AskAppsToQuit {
        generation: u64,
    },
    RunAction {
        generation: u64,
        action: Action,
        force: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerError {
    /// The command does not apply to the current state.
    NotNow,
    InvalidInput,
}

impl TimerError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotNow => "That is not possible right now.",
            Self::InvalidInput => "That value is not allowed.",
        }
    }
}

#[derive(Clone, Debug)]
enum State {
    Setup {
        cancelled_until: Option<u64>,
    },
    Running {
        end: u64,
    },
    Paused {
        remaining: u64,
    },
    ClosingApps {
        due: u64,
        deadline: u64,
        apps: Vec<AppRow>,
    },
    Finishing {
        due: u64,
        until: u64,
    },
    Executing {
        since: u64,
        succeeded: bool,
    },
    Missed {
        due: u64,
    },
    Failed {
        failure: Failure,
    },
}

const IDLE: State = State::Setup {
    cancelled_until: None,
};

#[derive(Debug)]
pub struct Timer {
    state: State,
    action: Action,
    force: bool,
    generation: u64,
    total: u64,
    warned: bool,
    prompt: u64,
    keep_awake_failed: bool,
    dry_run: bool,
    /// An update is being installed. No timer can start meanwhile.
    updating: bool,
}

impl Timer {
    /// `first_generation` should differ between runs of the program, so that an
    /// old notification can never match a new timer.
    pub fn new(dry_run: bool, first_generation: u64) -> Self {
        Self {
            state: IDLE,
            action: Action::default(),
            force: true,
            generation: first_generation,
            total: 0,
            warned: false,
            prompt: 0,
            keep_awake_failed: false,
            dry_run,
            updating: false,
        }
    }

    /// True while a countdown or the steps after it can still be cancelled.
    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            State::Running { .. }
                | State::Paused { .. }
                | State::ClosingApps { .. }
                | State::Finishing { .. }
        )
    }

    pub fn is_closing(&self, generation: u64) -> bool {
        self.generation == generation && matches!(self.state, State::ClosingApps { .. })
    }

    pub fn start(&mut self, request: Request, now: u64) -> Result<Vec<Effect>, TimerError> {
        if !matches!(self.state, State::Setup { .. }) || self.updating {
            return Err(TimerError::NotNow);
        }
        let duration = request
            .seconds
            .checked_mul(1000)
            .filter(|&ms| ms > 0)
            .ok_or(TimerError::InvalidInput)?;
        let end = now.checked_add(duration).ok_or(TimerError::InvalidInput)?;
        self.action = request.action;
        self.force = request.force;
        self.generation = self.generation.wrapping_add(1);
        self.total = duration;
        self.warned = false;
        self.keep_awake_failed = false;
        self.state = State::Running { end };
        let mut effects = vec![Effect::KeepAwake(true)];
        effects.extend(self.tick(now));
        Ok(effects)
    }

    /// Claims the idle timer for an update. Only one can run at a time.
    pub fn begin_update(&mut self) -> Result<Vec<Effect>, TimerError> {
        if !matches!(self.state, State::Setup { .. }) || self.updating {
            return Err(TimerError::NotNow);
        }
        self.updating = true;
        Ok(Vec::new())
    }

    pub fn end_update(&mut self) -> Vec<Effect> {
        self.updating = false;
        Vec::new()
    }

    pub fn pause(&mut self, now: u64) -> Result<Vec<Effect>, TimerError> {
        match self.state {
            State::Running { end } if now < end => {
                self.state = State::Paused {
                    remaining: end - now,
                };
                Ok(vec![Effect::KeepAwake(false)])
            }
            _ => Err(TimerError::NotNow),
        }
    }

    pub fn resume(&mut self, now: u64) -> Result<Vec<Effect>, TimerError> {
        let State::Paused { remaining } = self.state else {
            return Err(TimerError::NotNow);
        };
        self.rearm(remaining);
        self.state = State::Running {
            end: now.saturating_add(remaining),
        };
        let mut effects = vec![Effect::KeepAwake(true)];
        effects.extend(self.tick(now));
        Ok(effects)
    }

    pub fn add_time(&mut self, minutes: u64, now: u64) -> Result<Vec<Effect>, TimerError> {
        if minutes != 5 && minutes != 15 {
            return Err(TimerError::InvalidInput);
        }
        let added = minutes * 60_000;
        let remaining = match &mut self.state {
            State::Running { end } if now < *end => {
                *end = end.saturating_add(added);
                *end - now
            }
            State::Paused { remaining } => {
                *remaining = remaining.saturating_add(added);
                *remaining
            }
            _ => return Err(TimerError::NotNow),
        };
        self.total = self.total.saturating_add(added);
        self.rearm(remaining);
        Ok(Vec::new())
    }

    /// The warning is due again once there is more than its lead time left.
    fn rearm(&mut self, remaining: u64) {
        if remaining > WARNING_MS {
            self.warned = false;
        }
    }

    pub fn cancel(&mut self, now: u64) -> Result<Vec<Effect>, TimerError> {
        if !self.is_active() {
            return Err(TimerError::NotNow);
        }
        self.state = State::Setup {
            cancelled_until: Some(now.saturating_add(CANCELLED_NOTE_MS)),
        };
        Ok(vec![Effect::KeepAwake(false)])
    }

    /// Cancel from a notification, which only counts for the timer it was shown for.
    pub fn cancel_generation(
        &mut self,
        generation: u64,
        now: u64,
    ) -> Result<Vec<Effect>, TimerError> {
        if generation != self.generation {
            return Err(TimerError::NotNow);
        }
        self.cancel(now)
    }

    /// Asks the window to open the cancel window over the countdown.
    pub fn open_prompt(&mut self, generation: u64) -> Result<Vec<Effect>, TimerError> {
        if generation != self.generation || !self.is_active() {
            return Err(TimerError::NotNow);
        }
        self.prompt += 1;
        Ok(Vec::new())
    }

    /// Leaves the missed, failed or shutting down screen.
    pub fn dismiss(&mut self, now: u64) -> Result<Vec<Effect>, TimerError> {
        let allowed = match self.state {
            State::Missed { .. } | State::Failed { .. } => true,
            State::Executing { since, succeeded } => self.can_leave(since, succeeded, now),
            _ => false,
        };
        if !allowed {
            return Err(TimerError::NotNow);
        }
        self.state = IDLE;
        Ok(Vec::new())
    }

    /// Windows can still refuse or abort a shutdown after the command succeeded.
    fn can_leave(&self, since: u64, succeeded: bool, now: u64) -> bool {
        succeeded
            && self.action == Action::Shutdown
            && (!self.force || self.dry_run || now.saturating_sub(since) >= EXECUTING_DISMISS_MS)
    }

    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        match &self.state {
            State::Setup {
                cancelled_until: Some(until),
            } if now >= *until => {
                self.state = IDLE;
                Vec::new()
            }
            &State::Running { end } if now >= end => {
                if now - end > MISSED_AFTER_MS {
                    self.miss(end)
                } else {
                    self.reach_zero(end, now)
                }
            }
            &State::Running { end } if end - now <= WARNING_MS && !self.warned => {
                self.warned = true;
                vec![
                    Effect::Notify {
                        generation: self.generation,
                        action: self.action,
                        seconds: (end - now).div_ceil(1000),
                    },
                    Effect::RequestAttention,
                ]
            }
            &State::ClosingApps { due, deadline, .. } if now >= deadline => {
                if now - deadline > MISSED_AFTER_MS {
                    self.miss(due)
                } else {
                    self.execute(now)
                }
            }
            &State::Finishing { due, until } if now >= until => {
                if now - until > MISSED_AFTER_MS {
                    self.miss(due)
                } else {
                    self.execute(now)
                }
            }
            _ => Vec::new(),
        }
    }

    /// The latest state of the apps that were asked to quit.
    pub fn apps_update(&mut self, generation: u64, rows: Vec<AppRow>, now: u64) -> Vec<Effect> {
        if !self.is_closing(generation) {
            return Vec::new();
        }
        let effects = self.tick(now);
        let State::ClosingApps { apps, .. } = &mut self.state else {
            return effects;
        };
        *apps = rows;
        if apps.iter().any(|row| row.waiting) {
            effects
        } else {
            self.execute(now)
        }
    }

    pub fn action_finished(&mut self, generation: u64, result: Result<(), Failure>) -> Vec<Effect> {
        let State::Executing { succeeded, .. } = &mut self.state else {
            return Vec::new();
        };
        if generation != self.generation {
            return Vec::new();
        }
        match result {
            // After a hibernate the PC resumes with everything open.
            Ok(()) if self.action == Action::Hibernate => {
                self.state = IDLE;
                Vec::new()
            }
            Ok(()) => {
                *succeeded = true;
                Vec::new()
            }
            Err(failure) => {
                self.state = State::Failed { failure };
                vec![Effect::ShowWindow, Effect::RequestAttention]
            }
        }
    }

    pub fn set_keep_awake_failed(&mut self, failed: bool) {
        self.keep_awake_failed = failed;
    }

    fn reach_zero(&mut self, due: u64, now: u64) -> Vec<Effect> {
        match self.action {
            Action::Hibernate => {
                self.state = State::Finishing {
                    due,
                    until: now.saturating_add(FINISHING_MS),
                };
                Vec::new()
            }
            Action::Shutdown => {
                self.state = State::ClosingApps {
                    due,
                    deadline: now.saturating_add(CLOSING_MS),
                    apps: Vec::new(),
                };
                vec![
                    Effect::ShowWindow,
                    Effect::AskAppsToQuit {
                        generation: self.generation,
                    },
                ]
            }
        }
    }

    fn execute(&mut self, now: u64) -> Vec<Effect> {
        self.state = State::Executing {
            since: now,
            succeeded: false,
        };
        vec![
            Effect::KeepAwake(false),
            Effect::RunAction {
                generation: self.generation,
                action: self.action,
                force: self.force,
            },
        ]
    }

    fn miss(&mut self, due: u64) -> Vec<Effect> {
        self.state = State::Missed { due };
        vec![
            Effect::KeepAwake(false),
            Effect::ShowWindow,
            Effect::RequestAttention,
        ]
    }
}
