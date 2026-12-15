//! Kernel evdev events tagged with the device profile and source that produced
//! them.
//!
//! The platform-neutral payload types a view receives live in
//! `crate::input::event`.

use super::profile::DeviceProfile;

/// Kernel `struct input_event`, read straight from an evdev fd.
pub use libc::input_event;

/// Identifies one opened evdev device, assigned when its reader is spawned.
///
/// Distinct from [`EventSource::Synthetic`] so state keyed by device (touch
/// pipeline, modifier tracking) cannot be driven by injected events.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub(super) struct SourceId(pub(super) u32);

impl SourceId {
    /// First id handed out for a fresh device set.
    pub(super) const START: Self = Self(0);

    /// Returns the next id. Wraparound after four billion devices is
    /// irrelevant in practice and only risks aliasing with long-gone devices.
    #[cfg_attr(feature = "tracing", tracing::instrument(level = tracing::Level::TRACE))]
    pub(super) fn next(&mut self) -> Self {
        let id = *self;
        self.0 = self.0.wrapping_add(1);
        id
    }
}
/// The origin of a [`TaggedInputEvent`].
///
/// Real devices are identified by the [`SourceId`] of the reader that read the
/// event; in-process injections (`display_rotate_event`,
/// `button_scheme_event`) carry [`EventSource::Synthetic`] instead of a magic
/// id so they can never be confused with a device.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub(super) enum EventSource {
    Device(SourceId),
    Synthetic,
}
/// An [`input_event`] tagged with the [`DeviceProfile`] of the device that
/// produced it.
///
/// Persistent devices (touch digitizer, gpio-keys, power key) are discovered by
/// a feature scan at startup and kept open for the process lifetime. Hotplugged
/// devices (keyboards, remotes) are discovered by periodic rescans and may be
/// removed when they disappear. Both classes are classified into a
/// [`DeviceProfile`] by their kernel features so the device-event pipeline
/// routes their `EV_KEY` events through a uniform scancode table.
///
/// `source` additionally identifies *which* device produced the event, because
/// several devices share the pipeline and some state (touch reports, held
/// modifiers) must not leak between them.
#[derive(Debug, Clone)]
pub struct TaggedInputEvent {
    /// Raw kernel event read from the device.
    pub event: input_event,
    pub(super) profile: DeviceProfile,
    pub(super) source: EventSource,
}
#[cfg_attr(feature = "tracing", tracing::instrument(skip(time), level = tracing::Level::TRACE))]
pub(super) fn seconds(time: libc::timeval) -> f64 {
    time.tv_sec as f64 + time.tv_usec as f64 / 1e6
}
