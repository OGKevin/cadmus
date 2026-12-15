//! Linux-specific device implementations.
//!
//! The evdev input pipeline lives in [`input`].

pub mod input;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub(crate) mod interrupts;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub(crate) mod loopback;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub(crate) mod mounts;
mod rtc;
pub mod soft_suspend;
pub(crate) mod sys;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
mod time;

pub use rtc::LinuxRtc;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
pub use time::set_system_timezone;
