use super::*;
use crate::clock::Clock;
use std::sync::atomic::{AtomicU64, Ordering};

struct FakeClock(AtomicU64);

impl FakeClock {
    fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::Relaxed);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A timer driven by a fake clock that records every effect.
struct Rig {
    timer: Timer,
    clock: FakeClock,
    log: Vec<Effect>,
}

impl Rig {
    fn new() -> Self {
        Self {
            timer: Timer::new(false, 100),
            clock: FakeClock(AtomicU64::new(1_000_000)),
            log: Vec::new(),
        }
    }

    fn started(action: Action, seconds: u64, force: bool) -> Self {
        let mut rig = Self::new();
        rig.start(action, seconds, force);
        rig
    }

    fn now(&self) -> u64 {
        self.clock.now_ms()
    }

    fn start(&mut self, action: Action, seconds: u64, force: bool) {
        let request = Request {
            action,
            seconds,
            force,
        };
        let effects = self.timer.start(request, self.now()).unwrap();
        self.log.extend(effects);
    }

    /// Ticks every 200 ms, like the real driver.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms / 200 {
            self.clock.advance(200);
            let effects = self.timer.tick(self.now());
            self.log.extend(effects);
        }
    }

    /// Jumps ahead without ticking in between, like a sleeping PC.
    fn sleep(&mut self, ms: u64) {
        self.clock.advance(ms);
        let effects = self.timer.tick(self.now());
        self.log.extend(effects);
    }

    fn command(
        &mut self,
        run: impl FnOnce(&mut Timer, u64) -> Result<Vec<Effect>, TimerError>,
    ) -> Result<(), TimerError> {
        let now = self.now();
        let effects = run(&mut self.timer, now)?;
        self.log.extend(effects);
        Ok(())
    }

    fn view(&self) -> Snapshot {
        self.timer.snapshot(self.now())
    }

    fn phase(&self) -> Phase {
        self.view().phase
    }

    fn generation(&self) -> u64 {
        self.timer.generation
    }

    fn warnings(&self) -> usize {
        self.log
            .iter()
            .filter(|e| matches!(e, Effect::Notify { .. }))
            .count()
    }

    fn actions(&self) -> Vec<(Action, bool)> {
        self.log
            .iter()
            .filter_map(|e| match e {
                Effect::RunAction { action, force, .. } => Some((*action, *force)),
                _ => None,
            })
            .collect()
    }

    fn awake(&self) -> Option<bool> {
        self.log.iter().rev().find_map(|e| match e {
            Effect::KeepAwake(on) => Some(*on),
            _ => None,
        })
    }

    fn apps(&mut self, rows: &[(bool, bool)]) {
        let rows = rows
            .iter()
            .map(|&(open, waiting)| AppRow {
                name: "App".into(),
                open,
                waiting,
            })
            .collect();
        let effects = self.timer.apps_update(self.generation(), rows, self.now());
        self.log.extend(effects);
    }

    fn finish(&mut self, result: Result<(), Failure>) {
        let effects = self.timer.action_finished(self.generation(), result);
        self.log.extend(effects);
    }
}

#[test]
fn start_needs_a_duration_and_an_idle_timer() {
    let mut rig = Rig::new();
    let mut request = Request {
        action: Action::Hibernate,
        seconds: 0,
        force: true,
    };
    assert_eq!(rig.timer.start(request, 0), Err(TimerError::InvalidInput));
    request.seconds = u64::MAX;
    assert_eq!(rig.timer.start(request, 0), Err(TimerError::InvalidInput));
    request.seconds = 60;
    rig.command(|t, now| t.start(request, now)).unwrap();
    assert_eq!(rig.phase(), Phase::Running);
    assert_eq!(rig.awake(), Some(true));
    assert_eq!(
        rig.command(|t, now| t.start(request, now)),
        Err(TimerError::NotNow)
    );
}

#[test]
fn remaining_time_comes_from_the_end_time() {
    let mut rig = Rig::started(Action::Hibernate, 900, true);
    rig.sleep(100_000);
    assert_eq!(rig.view().remaining_ms, 800_000);
}

#[test]
fn warns_once_at_ten_seconds() {
    let mut rig = Rig::started(Action::Hibernate, 60, true);
    rig.run(49_800);
    assert_eq!(rig.warnings(), 0);
    rig.run(200);
    assert_eq!(rig.warnings(), 1);
    rig.run(8_000);
    assert_eq!(rig.warnings(), 1);
}

#[test]
fn short_timers_warn_at_once() {
    for seconds in [1, 10] {
        assert_eq!(
            Rig::started(Action::Shutdown, seconds, true).warnings(),
            1,
            "{seconds}"
        );
    }
}

#[test]
fn the_warning_says_how_many_seconds_are_left() {
    let left = |rig: &Rig| {
        rig.log.iter().find_map(|e| match e {
            Effect::Notify { seconds, .. } => Some(*seconds),
            _ => None,
        })
    };
    for (timer, expected) in [(1, 1), (5, 5), (10, 10), (60, 10)] {
        let mut rig = Rig::started(Action::Shutdown, timer, true);
        rig.run(timer.saturating_sub(10) * 1000);
        assert_eq!(left(&rig), Some(expected), "{timer}");
    }
    // A late tick rounds up.
    let mut rig = Rig::started(Action::Hibernate, 60, true);
    rig.sleep(55_900);
    assert_eq!(left(&rig), Some(5));
}

#[test]
fn an_update_and_a_timer_exclude_each_other() {
    let mut rig = Rig::new();
    let request = Request {
        action: Action::Hibernate,
        seconds: 60,
        force: true,
    };
    rig.command(|t, _| t.begin_update()).unwrap();
    assert!(rig.view().updating);
    assert_eq!(
        rig.command(|t, _| t.begin_update()),
        Err(TimerError::NotNow)
    );
    assert_eq!(
        rig.command(|t, now| t.start(request, now)),
        Err(TimerError::NotNow)
    );
    assert_eq!(rig.phase(), Phase::Setup);
    rig.log.extend(rig.timer.end_update());
    assert!(!rig.view().updating);
    rig.command(|t, now| t.start(request, now)).unwrap();

    // Refused in every state other than setup.
    let refused = |rig: &mut Rig| {
        let phase = rig.phase();
        assert_eq!(
            rig.command(|t, _| t.begin_update()),
            Err(TimerError::NotNow),
            "{phase:?}"
        );
        assert!(!rig.view().updating);
    };
    refused(&mut rig);
    rig.command(Timer::pause).unwrap();
    refused(&mut rig);
    rig.command(Timer::resume).unwrap();
    rig.run(60_000);
    refused(&mut rig);
    rig.run(1_000);
    assert_eq!(rig.phase(), Phase::Executing);
    refused(&mut rig);

    let mut closing = Rig::started(Action::Shutdown, 1, true);
    closing.run(1_000);
    refused(&mut closing);
    let mut missed = Rig::started(Action::Hibernate, 1, true);
    missed.sleep(60_000);
    refused(&mut missed);
}

#[test]
fn adding_time_arms_the_warning_again() {
    let mut rig = Rig::started(Action::Hibernate, 20, true);
    rig.run(12_000);
    rig.command(|t, now| t.add_time(5, now)).unwrap();
    assert_eq!(rig.view().remaining_ms, 308_000);
    assert_eq!(rig.view().total_ms, 320_000);
    rig.run(298_000);
    assert_eq!(rig.warnings(), 2);
}

#[test]
fn only_five_or_fifteen_minutes_can_be_added() {
    let mut rig = Rig::started(Action::Hibernate, 60, true);
    for minutes in [0, 1, 10, u64::MAX] {
        assert_eq!(
            rig.command(|t, now| t.add_time(minutes, now)),
            Err(TimerError::InvalidInput)
        );
    }
    rig.command(|t, now| t.add_time(15, now)).unwrap();
    assert_eq!(rig.view().remaining_ms, 960_000);
}

#[test]
fn pause_freezes_and_resume_moves_the_end() {
    let mut rig = Rig::started(Action::Hibernate, 60, true);
    rig.run(10_000);
    rig.command(Timer::pause).unwrap();
    assert_eq!(rig.awake(), Some(false));
    rig.sleep(3_600_000);
    assert_eq!(rig.phase(), Phase::Paused);
    assert_eq!(rig.view().remaining_ms, 50_000);
    rig.command(|t, now| t.add_time(5, now)).unwrap();
    assert_eq!(rig.view().remaining_ms, 350_000);
    rig.command(Timer::resume).unwrap();
    assert_eq!(rig.awake(), Some(true));
    assert_eq!(rig.phase(), Phase::Running);
    assert_eq!(rig.view().remaining_ms, 350_000);
}

#[test]
fn resume_re_arms_only_with_more_than_ten_seconds_left() {
    let mut rig = Rig::started(Action::Hibernate, 30, true);
    rig.run(22_000);
    rig.command(Timer::pause).unwrap();
    rig.command(Timer::resume).unwrap();
    rig.run(1_000);
    assert_eq!(rig.warnings(), 1);

    let mut rig = Rig::started(Action::Hibernate, 30, true);
    rig.run(22_000);
    rig.command(Timer::pause).unwrap();
    rig.command(|t, now| t.add_time(5, now)).unwrap();
    rig.command(Timer::resume).unwrap();
    rig.run(300_000);
    assert_eq!(rig.warnings(), 2);
}

#[test]
fn cancel_from_every_active_state() {
    let mut running = Rig::started(Action::Hibernate, 60, true);
    let mut paused = Rig::started(Action::Hibernate, 60, true);
    paused.command(Timer::pause).unwrap();
    let mut closing = Rig::started(Action::Shutdown, 1, true);
    closing.run(1_000);
    let mut finishing = Rig::started(Action::Hibernate, 1, true);
    finishing.run(1_000);
    assert_eq!(closing.phase(), Phase::ClosingApps);
    assert_eq!(finishing.phase(), Phase::Finishing);

    for rig in [&mut running, &mut paused, &mut closing, &mut finishing] {
        rig.command(Timer::cancel).unwrap();
        assert_eq!(rig.phase(), Phase::Setup);
        assert!(rig.view().cancelled);
        assert_eq!(rig.awake(), Some(false));
        rig.run(120_000);
        assert!(rig.actions().is_empty());
        assert!(!rig.view().cancelled, "the confirmation is brief");
        assert_eq!(rig.command(Timer::cancel), Err(TimerError::NotNow));
    }
}

#[test]
fn stale_commands_are_refused() {
    let mut rig = Rig::new();
    for result in [
        rig.command(Timer::pause),
        rig.command(Timer::resume),
        rig.command(|t, now| t.add_time(5, now)),
        rig.command(Timer::cancel),
        rig.command(Timer::dismiss),
    ] {
        assert_eq!(result, Err(TimerError::NotNow));
    }
    // Past the end but before the next tick.
    rig.start(Action::Hibernate, 1, true);
    rig.clock.advance(1_100);
    assert_eq!(rig.command(Timer::pause), Err(TimerError::NotNow));
    assert_eq!(
        rig.command(|t, now| t.add_time(5, now)),
        Err(TimerError::NotNow)
    );
    rig.run(400);
    assert_eq!(rig.command(Timer::pause), Err(TimerError::NotNow));
    rig.run(1_000);
    assert_eq!(rig.phase(), Phase::Executing);
    assert_eq!(rig.command(Timer::cancel), Err(TimerError::NotNow));
    assert_eq!(rig.command(Timer::dismiss), Err(TimerError::NotNow));
}

#[test]
fn notification_cancel_only_hits_its_own_timer() {
    let mut rig = Rig::started(Action::Hibernate, 60, true);
    let old = rig.generation();
    rig.command(Timer::cancel).unwrap();
    rig.start(Action::Hibernate, 60, true);
    assert_eq!(
        rig.command(|t, now| t.cancel_generation(old, now)),
        Err(TimerError::NotNow)
    );
    assert_eq!(
        rig.command(|t, _| t.open_prompt(old)),
        Err(TimerError::NotNow)
    );
    assert_eq!(rig.phase(), Phase::Running);
    let current = rig.generation();
    rig.command(|t, _| t.open_prompt(current)).unwrap();
    assert_eq!(rig.view().prompt, 1);
    assert_eq!(rig.phase(), Phase::Running, "opening does not pause");
    rig.command(|t, now| t.cancel_generation(current, now))
        .unwrap();
    assert_eq!(rig.phase(), Phase::Setup);
}

#[test]
fn hibernate_shows_times_up_for_a_second_then_runs() {
    for force in [true, false] {
        let mut rig = Rig::started(Action::Hibernate, 5, force);
        rig.run(5_000);
        assert_eq!(rig.phase(), Phase::Finishing);
        assert_eq!(rig.awake(), Some(true));
        assert!(rig.actions().is_empty());
        rig.run(1_000);
        assert_eq!(rig.phase(), Phase::Executing);
        assert_eq!(rig.actions(), [(Action::Hibernate, force)]);
        let release = rig.log.iter().position(|e| *e == Effect::KeepAwake(false));
        let run = rig
            .log
            .iter()
            .position(|e| matches!(e, Effect::RunAction { .. }));
        assert!(release < run, "sleep is restored before the command");
        assert!(!rig
            .log
            .iter()
            .any(|e| matches!(e, Effect::AskAppsToQuit { .. })));
        rig.finish(Ok(()));
        assert_eq!(rig.phase(), Phase::Setup);
        assert!(!rig.view().cancelled);
    }
}

#[test]
fn shutdown_asks_apps_and_waits_up_to_thirty_seconds() {
    for force in [true, false] {
        let mut rig = Rig::started(Action::Shutdown, 5, force);
        rig.run(5_000);
        assert_eq!(rig.phase(), Phase::ClosingApps);
        assert!(rig
            .log
            .iter()
            .any(|e| matches!(e, Effect::AskAppsToQuit { .. })));
        rig.apps(&[(true, true), (false, false)]);
        rig.run(29_800);
        assert!(rig.actions().is_empty());
        assert_eq!(rig.awake(), Some(true));
        assert_eq!(rig.view().apps.len(), 2);
        rig.run(200);
        assert_eq!(rig.actions(), [(Action::Shutdown, force)]);
        assert_eq!(rig.awake(), Some(false));
    }
}

#[test]
fn shutdown_goes_ahead_once_nothing_is_left_to_wait_for() {
    // Everything closed, only an unreachable window left, and no windows at all.
    for rows in [&[(false, false)][..], &[(true, false), (false, false)], &[]] {
        let mut rig = Rig::started(Action::Shutdown, 1, true);
        rig.run(1_000);
        rig.apps(rows);
        assert_eq!(rig.phase(), Phase::Executing, "{rows:?}");
        assert_eq!(rig.actions().len(), 1);
    }
}

#[test]
fn late_app_updates_are_ignored() {
    let mut rig = Rig::started(Action::Shutdown, 1, true);
    rig.run(1_000);
    rig.command(Timer::cancel).unwrap();
    rig.apps(&[]);
    assert_eq!(rig.phase(), Phase::Setup);
    assert!(rig.actions().is_empty());
}

#[test]
fn waking_before_the_end_carries_on() {
    let mut rig = Rig::started(Action::Shutdown, 600, true);
    rig.sleep(400_000);
    assert_eq!(rig.phase(), Phase::Running);
    assert_eq!(rig.view().remaining_ms, 200_000);
}

#[test]
fn waking_long_after_the_end_is_missed() {
    let mut rig = Rig::started(Action::Shutdown, 60, true);
    rig.sleep(65_001);
    assert_eq!(rig.phase(), Phase::Missed);
    assert_eq!(rig.view().since_due_ms, 5_001);
    assert_eq!(rig.awake(), Some(false));
    assert!(rig.actions().is_empty());
    rig.command(Timer::dismiss).unwrap();
    assert_eq!(rig.phase(), Phase::Setup);

    let mut rig = Rig::started(Action::Shutdown, 60, true);
    rig.sleep(65_000);
    assert_eq!(
        rig.phase(),
        Phase::ClosingApps,
        "a small delay is not a miss"
    );
}

#[test]
fn sleeping_through_the_later_steps_is_missed() {
    let mut rig = Rig::started(Action::Shutdown, 1, true);
    rig.run(1_000);
    rig.sleep(35_001);
    assert_eq!(rig.phase(), Phase::Missed);
    assert!(rig.actions().is_empty());

    // An app list arriving first must not slip past the check.
    let mut rig = Rig::started(Action::Shutdown, 1, true);
    rig.run(1_000);
    rig.clock.advance(3_600_000);
    rig.apps(&[]);
    assert_eq!(rig.phase(), Phase::Missed);
    assert!(rig.actions().is_empty());

    let mut rig = Rig::started(Action::Hibernate, 1, true);
    rig.run(1_000);
    rig.sleep(60_000);
    assert_eq!(rig.phase(), Phase::Missed);
    assert!(rig.actions().is_empty());
}

#[test]
fn failure_stays_until_dismissed() {
    let mut rig = Rig::started(Action::Hibernate, 1, true);
    rig.run(2_000);
    let failure = Failure::new(Action::Hibernate, true, "Exit code 50".into());
    rig.finish(Err(failure.clone()));
    assert_eq!(rig.phase(), Phase::Failed);
    rig.run(3_600_000);
    assert_eq!(rig.view().failure, Some(failure));
    rig.command(Timer::dismiss).unwrap();
    assert_eq!(rig.phase(), Phase::Setup);
}

#[test]
fn shutting_down_can_be_left_when_windows_may_have_stopped_it() {
    let mut rig = Rig::started(Action::Shutdown, 1, false);
    rig.run(1_000);
    rig.apps(&[]);
    assert!(!rig.view().can_dismiss, "the command has not returned yet");
    rig.finish(Ok(()));
    assert_eq!(rig.phase(), Phase::Executing);
    assert!(rig.view().can_dismiss);
    rig.command(Timer::dismiss).unwrap();
    assert_eq!(rig.phase(), Phase::Setup);

    let mut rig = Rig::started(Action::Shutdown, 1, true);
    rig.run(1_000);
    rig.apps(&[]);
    rig.finish(Ok(()));
    assert!(!rig.view().can_dismiss);
    rig.run(30_000);
    assert!(rig.view().can_dismiss);
}

#[test]
fn results_for_another_timer_are_ignored() {
    let mut rig = Rig::started(Action::Hibernate, 1, true);
    rig.run(2_000);
    let failure = Failure::new(Action::Hibernate, true, String::new());
    let effects = rig
        .timer
        .action_finished(rig.generation() - 1, Err(failure));
    assert!(effects.is_empty());
    assert_eq!(rig.phase(), Phase::Executing);
}
