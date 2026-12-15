//! Conversions and helpers for the generated kernel `rtc_time` and `rtc_wkalrm` structures
//! used by the Linux RTC ioctls.

use anyhow::Error;
use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};

use crate::device::linux::sys::{rtc_time, rtc_wkalrm};

impl rtc_time {
    fn year(&self) -> i32 {
        1900 + self.tm_year
    }
}

impl TryFrom<rtc_time> for DateTime<Utc> {
    type Error = Error;

    fn try_from(rt: rtc_time) -> Result<Self, Self::Error> {
        Utc.with_ymd_and_hms(
            rt.year(),
            (rt.tm_mon as u32) + 1,
            rt.tm_mday as u32,
            rt.tm_hour as u32,
            rt.tm_min as u32,
            rt.tm_sec as u32,
        )
        .single()
        .ok_or_else(|| anyhow::anyhow!("invalid RTC date/time fields"))
    }
}

impl From<DateTime<Utc>> for rtc_time {
    fn from(dt: DateTime<Utc>) -> Self {
        rtc_time {
            tm_sec: dt.second() as libc::c_int,
            tm_min: dt.minute() as libc::c_int,
            tm_hour: dt.hour() as libc::c_int,
            tm_mday: dt.day() as libc::c_int,
            tm_mon: dt.month0() as libc::c_int,
            tm_year: (dt.year() - 1900) as libc::c_int,
            tm_wday: -1,
            tm_yday: -1,
            tm_isdst: -1,
        }
    }
}

impl rtc_wkalrm {
    pub(crate) fn for_wake_time(wake_time: DateTime<Utc>) -> Self {
        Self {
            enabled: 1,
            pending: 0,
            time: wake_time.into(),
        }
    }

    /// Returns whether the alarm is currently enabled.
    pub(crate) fn enabled(&self) -> bool {
        self.enabled == 1
    }
}
