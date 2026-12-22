use core::num::niche_types::Nanoseconds;

use crate::sys::pal::rt::{clock, os};
use crate::time::{Duration, Instant};

pub fn now() -> Instant {
    let n = clock::nanos();
    let nanos = Nanoseconds::new((n % 1_000_000_000) as u32).unwrap();
    Instant { secs: (n / 1_000_000_000) as i64, nanos }
}

/// Since 1970. AmigaOS keeps local time and does not know the time zone.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct SystemTime(Duration);

pub const UNIX_EPOCH: SystemTime = SystemTime(Duration::from_secs(0));

impl SystemTime {
    pub const MAX: SystemTime = SystemTime(Duration::MAX);
    pub const MIN: SystemTime = SystemTime(Duration::ZERO);

    pub fn now() -> SystemTime {
        let (secs, micros) = clock::system_time();
        SystemTime(Duration::new(clock::UNIX_SECONDS + secs as u64, micros * 1000))
    }

    pub(crate) fn from_date(d: &os::Date) -> SystemTime {
        let secs = d.days.max(0) as u64 * 86400 + d.minutes.max(0) as u64 * 60;
        SystemTime(Duration::from_secs(clock::UNIX_SECONDS + secs) + Duration::from_millis(d.ticks.max(0) as u64 * 20))
    }

    pub(crate) fn to_date(self) -> os::Date {
        let secs = self.0.as_secs().saturating_sub(clock::UNIX_SECONDS);
        os::Date {
            days: (secs / 86400) as i32,
            minutes: (secs % 86400 / 60) as i32,
            ticks: (secs % 60 * 50) as i32 + (self.0.subsec_millis() / 20) as i32,
        }
    }

    pub fn sub_time(&self, other: &SystemTime) -> Result<Duration, Duration> {
        self.0.checked_sub(other.0).ok_or_else(|| other.0 - self.0)
    }

    pub fn checked_add_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime(self.0.checked_add(*other)?))
    }

    pub fn checked_sub_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime(self.0.checked_sub(*other)?))
    }
}
