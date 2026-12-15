//! Platform-neutral input events.
//!
//! Defines the `DeviceEvent` payloads views consume, button and finger state,
//! touch protocols, keyboard payloads, device input metadata, USB power events,
//! and the Cadmus-owned key values shared across targets. The Linux evdev
//! pipeline that reads kernel `input_event` records and decodes them lives in
//! `crate::device::linux::input`.

mod codes;
mod event;
mod keyboard;
mod sys;
mod touch;
mod usb;

#[cfg(any(target_os = "linux", docsrs))]
pub(crate) use codes::VAL_REPEAT;
pub use codes::{KEY_ROTATE_DISPLAY, VAL_PRESS, VAL_RELEASE};
pub use event::{ButtonCode, ButtonStatus, DeviceEvent, FingerStatus, PowerSource};
pub use keyboard::{KeyEvent, KeyState, Modifier, Modifiers};
#[cfg(any(target_os = "linux", docsrs))]
pub(crate) use sys::read_fd;
pub use touch::TouchProto;
pub use usb::usb_events;

/// Captures the subset of device properties needed for input event processing.
#[derive(Clone, Copy)]
pub struct DeviceInputInfo {
    pub proto: TouchProto,
    pub mark: u8,
    pub mirroring_scheme: (i8, i8),
    pub swapping_scheme: i8,
    pub startup_rotation: i8,
    pub gyro_rotation_transform: GyroRotationTransform,
}

/// Maps a raw gyroscope quarter-turn index to the display rotation to apply.
#[derive(Clone, Copy)]
pub struct GyroRotationTransform(fn(i8) -> i8);

impl GyroRotationTransform {
    /// Wraps a rotation mapping function.
    pub fn new(f: fn(i8) -> i8) -> Self {
        Self(f)
    }

    /// Applies the wrapped mapping to a raw gyroscope quarter-turn index.
    pub fn transform(&self, n: i8) -> i8 {
        (self.0)(n)
    }
}

impl Default for GyroRotationTransform {
    fn default() -> Self {
        Self(|n| n)
    }
}
