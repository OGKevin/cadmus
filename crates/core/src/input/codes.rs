//! Cadmus-owned event values and synthetic key codes shared by every platform.
//!
//! `VAL_RELEASE`, `VAL_PRESS` and `VAL_REPEAT` are the evdev value semantics
//! described in `Documentation/input/event-codes.rst`; the UAPI header does
//! not define them. `KEY_ROTATE_DISPLAY` is a synthetic code this design
//! injects itself; no kernel ever emits it.
//!
//! The Linux kernel constants and evdev-pipeline values live in
//! `crate::device::linux::input::codes`.

/// Evdev event value for a key release. Documented in
/// `Documentation/input/event-codes.rst`, not in the UAPI header.
pub const VAL_RELEASE: i32 = 0;
/// Evdev event value for a key press. Documented in
/// `Documentation/input/event-codes.rst`, not in the UAPI header.
pub const VAL_PRESS: i32 = 1;
/// Evdev event value for a key autorepeat. Documented in
/// `Documentation/input/event-codes.rst`, not in the UAPI header.
pub(crate) const VAL_REPEAT: i32 = 2;

/// Synthetic key code never produced by hardware: injected to support
/// software toggles within this design, via
/// [`display_rotate_event`](crate::device::linux::input::display_rotate_event).
pub const KEY_ROTATE_DISPLAY: u16 = 0xffff;
