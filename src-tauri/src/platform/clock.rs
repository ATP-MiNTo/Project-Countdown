use countdown_core::clock::Clock;
use windows::Win32::System::WindowsProgramming::QueryInterruptTime;

/// Interrupt time, which keeps counting while the PC sleeps and ignores changes
/// to the wall clock. The "unbiased" variant leaves sleep out, so it is not used.
pub struct InterruptClock;

impl Clock for InterruptClock {
    fn now_ms(&self) -> u64 {
        // SAFETY: the call has no preconditions.
        let ticks = unsafe { QueryInterruptTime() };
        // Units of 100 nanoseconds.
        ticks / 10_000
    }
}
