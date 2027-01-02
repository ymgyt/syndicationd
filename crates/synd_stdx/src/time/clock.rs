use super::Time;

/// Source of wall-clock time for components that must observe real time.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Time;
}

/// Clock backed by the system wall clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[expect(
        clippy::disallowed_methods,
        reason = "SystemClock reads the system clock"
    )]
    fn now(&self) -> Time {
        Time::now()
    }
}

#[cfg(any(test, feature = "mock"))]
mod fake {
    use std::sync::{Arc, Mutex};

    use super::{Clock, Time};

    /// Test clock whose current time is controlled by the caller.
    #[derive(Debug, Clone)]
    pub struct FakeClock {
        now: Arc<Mutex<Time>>,
    }

    impl FakeClock {
        pub fn new(now: Time) -> Self {
            Self {
                now: Arc::new(Mutex::new(now)),
            }
        }

        pub fn set(&self, now: Time) {
            *self.now.lock().expect("fake clock mutex poisoned") = now;
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Time {
            *self.now.lock().expect("fake clock mutex poisoned")
        }
    }
}

#[cfg(any(test, feature = "mock"))]
pub use fake::FakeClock;
