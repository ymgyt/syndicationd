use jiff::Timestamp;

/// Source of wall-clock time for components that must observe real time.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Timestamp;
}

/// Clock backed by the system wall clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

#[cfg(any(test, feature = "mock"))]
mod fake {
    use std::sync::{Arc, Mutex};

    use jiff::Timestamp;

    use super::Clock;

    /// Test clock whose current time is controlled by the caller.
    #[derive(Debug, Clone)]
    pub struct FakeClock {
        now: Arc<Mutex<Timestamp>>,
    }

    impl FakeClock {
        pub fn new(now: Timestamp) -> Self {
            Self {
                now: Arc::new(Mutex::new(now)),
            }
        }

        pub fn set(&self, now: Timestamp) {
            *self.now.lock().expect("fake clock mutex poisoned") = now;
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Timestamp {
            *self.now.lock().expect("fake clock mutex poisoned")
        }
    }
}

#[cfg(any(test, feature = "mock"))]
pub use fake::FakeClock;
