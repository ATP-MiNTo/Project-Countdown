//! What the window and the tray need to know.

use super::{State, Timer, CLOSING_MS};
use crate::{action::Action, apps::AppRow, command::Failure};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Setup,
    Running,
    Paused,
    ClosingApps,
    Finishing,
    Executing,
    Missed,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub phase: Phase,
    pub action: Action,
    pub force: bool,
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub closing_remaining_ms: u64,
    pub closing_total_ms: u64,
    /// How long ago a missed timer was due.
    pub since_due_ms: u64,
    pub apps: Vec<AppRow>,
    pub failure: Option<Failure>,
    pub cancelled: bool,
    pub can_dismiss: bool,
    /// Goes up each time the cancel window is asked for.
    pub prompt: u64,
    pub keep_awake_failed: bool,
    pub dry_run: bool,
    pub updating: bool,
}

impl Timer {
    pub fn snapshot(&self, now: u64) -> Snapshot {
        let mut view = Snapshot {
            action: self.action,
            force: self.force,
            total_ms: self.total,
            closing_total_ms: CLOSING_MS,
            prompt: self.prompt,
            keep_awake_failed: self.keep_awake_failed,
            dry_run: self.dry_run,
            updating: self.updating,
            ..Snapshot::default()
        };
        view.phase = match &self.state {
            State::Setup { cancelled_until } => {
                view.cancelled = cancelled_until.is_some();
                Phase::Setup
            }
            State::Running { end } => {
                view.remaining_ms = end.saturating_sub(now);
                Phase::Running
            }
            State::Paused { remaining } => {
                view.remaining_ms = *remaining;
                Phase::Paused
            }
            State::ClosingApps { deadline, apps, .. } => {
                view.closing_remaining_ms = deadline.saturating_sub(now);
                view.apps.clone_from(apps);
                Phase::ClosingApps
            }
            State::Finishing { .. } => Phase::Finishing,
            State::Executing { since, succeeded } => {
                view.can_dismiss = self.can_leave(*since, *succeeded, now);
                Phase::Executing
            }
            State::Missed { due } => {
                view.since_due_ms = now.saturating_sub(*due);
                Phase::Missed
            }
            State::Failed { failure } => {
                view.failure = Some(failure.clone());
                Phase::Failed
            }
        };
        view
    }
}
