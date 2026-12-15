//! Linux-specific device implementations.
//!
//! The evdev input pipeline lives in [`input`].

pub mod input;
#[cfg(any(feature = "kobo", docsrs))]
pub(crate) mod interrupts;
#[cfg(any(feature = "kobo", docsrs))]
pub(crate) mod loopback;
#[cfg(any(feature = "kobo", docsrs))]
pub(crate) mod mounts;
mod rtc;
pub mod soft_suspend;
pub(crate) mod sys;
#[cfg(any(feature = "kobo", docsrs))]
mod time;

pub use rtc::LinuxRtc;
#[cfg(any(feature = "kobo", docsrs))]
pub use time::set_system_timezone;
