//! The host's clocks, waiting for a time that may not be set, and the format of the local times that
//! the model and the owner read.
use chrono::SubsecRound;
use enco_core::{DateTime, Tz, Utc};
use enco_kernel::Clock;
use enco_space::Moment;
use rustix::time::{ClockId, clock_gettime};
use std::time::Duration;
use tokio::time::{Instant, sleep_until};

/// Host wall clock; Log order is assigned independently by the Session.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now().trunc_subsecs(3)
    }
}

/// A clock of this machine that goes on while the machine sleeps, and that is not set.
///
/// What a node promised of a time holds by it: the timers of a process stand still while the
/// machine sleeps, and the wall clock may be set to any time.
pub trait SteadyClock: Send + Sync + 'static {
    /// The moment it is.
    fn now(&self) -> Moment;
}

/// The steady clock of the machine the host runs on.
pub struct MachineClock;

/// On macOS the monotonic clock goes on while the machine sleeps; on Linux another one does.
#[cfg(target_os = "macos")]
const STEADY: ClockId = ClockId::Monotonic;
#[cfg(target_os = "linux")]
const STEADY: ClockId = ClockId::Boottime;

impl SteadyClock for MachineClock {
    fn now(&self) -> Moment {
        let now = clock_gettime(STEADY);
        // Neither part is ever negative.
        let seconds = u64::try_from(now.tv_sec).unwrap_or_default();
        let nanos = u32::try_from(now.tv_nsec).unwrap_or_default();
        Moment(Duration::new(seconds, nanos))
    }
}

/// Wait until `at`, or without end when no time is given.
pub(crate) async fn wait_until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// The steady clock of a test, which goes on with the time of its runtime.
#[cfg(test)]
pub(crate) struct RuntimeClock(tokio::time::Instant);

#[cfg(test)]
impl RuntimeClock {
    pub(crate) fn start() -> std::sync::Arc<dyn SteadyClock> {
        std::sync::Arc::new(Self(tokio::time::Instant::now()))
    }
}

#[cfg(test)]
impl SteadyClock for RuntimeClock {
    fn now(&self) -> Moment {
        Moment(self.0.elapsed())
    }
}

/// The time of day of `at` as the owner reads it, when the day goes without saying, such as `09:30`.
pub(crate) fn local_time_of_day(at: DateTime<Utc>, timezone: Tz) -> String {
    at.with_timezone(&timezone).format("%H:%M").to_string()
}

/// `at` as the owner reads it in model context, operational documents and receipts, such as
/// `2026-11-03 09:30, Tuesday`.
pub(crate) fn local_time(at: DateTime<Utc>, timezone: Tz) -> String {
    at.with_timezone(&timezone)
        .format("%Y-%m-%d %H:%M, %A")
        .to_string()
}
