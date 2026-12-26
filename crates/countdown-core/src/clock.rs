/// Milliseconds since an arbitrary start.
///
/// The value must keep advancing while the PC is asleep and must not follow
/// changes to the wall clock.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}
