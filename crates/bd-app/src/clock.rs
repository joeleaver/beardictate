//! The time, as the engine's timeouts and backoffs read it. Tests move it
//! on instead of waiting (each test's thread has its own).

use std::time::Instant;

pub fn now() -> Instant {
    #[cfg(test)]
    return Instant::now() + testing::offset();
    #[cfg(not(test))]
    Instant::now()
}

/// How long since `at`.
pub fn since(at: Instant) -> std::time::Duration {
    now().saturating_duration_since(at)
}

#[cfg(test)]
pub mod testing {
    use std::cell::Cell;
    use std::time::Duration;

    thread_local! {
        static OFFSET: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub(super) fn offset() -> Duration {
        OFFSET.get()
    }

    pub fn advance(by: Duration) {
        OFFSET.set(OFFSET.get() + by);
    }
}
