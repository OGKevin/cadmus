//! Evdev event types, event codes and values used by the Linux input pipeline.
//!
//! Kernel constants are re-exported directly from the generated
//! `crate::device::linux::sys` module, which bindgen builds from the UAPI header
//! `linux/input-event-codes.h` (reached through `<linux/input.h>`). The
//! generator's `macro_types` table emits evdev event, code and bus macros as
//! `u16`, so no local copies or casts are needed. The Cadmus-name aliases
//! `PEN_ERASE`, `PEN_HIGHLIGHT`, `KEY_LIGHT`, `KEY_BACKWARD` and `KEY_FORWARD`
//! rename the kernel's `BTN_STYLUS`, `BTN_STYLUS2`, `KEY_KATAKANA`, `KEY_F23`
//! and `KEY_F24`; Kobo hardware emits those kernel codes for the pen, light and
//! page buttons.
//!
//! Constants the kernel does not define, or that only the evdev pipeline uses,
//! are literals in this module:
//!
//! - `MSC_RAW_GSENSOR_*` are Kobo-specific and are not defined by any header we
//!   include. Kobo's vendor-patched `kx122` driver reports screen orientation
//!   as `EV_MSC` / `MSC_RAW` values 0x17..0x1a. The same four values are
//!   decoded by `gyroTranslation` in KOReader's
//!   [`frontend/device/kobo/device.lua`](https://github.com/koreader/koreader/blob/master/frontend/device/kobo/device.lua),
//!   and FBInk's
//!   [`fbink_input_scan.h`](https://github.com/NiLuJe/FBInk/blob/master/fbink_input_scan.h)
//!   lists them (commented out) as custom NTX input codes. The upstream Rohm
//!   driver reports `ABS_X` / `ABS_Y` / `ABS_Z` instead, and FBInk's
//!   `eink/kx122-kobo.h` (the kx122 header Cadmus binds) defines only chip
//!   registers. Device observations in
//!   [#440](https://github.com/OGKevin/cadmus/issues/440) match them: `evtest`
//!   reported 23 (0x17) for portrait-down and 28 (0x1c) for face-up.
//! - `KEY_BUTTON_SCHEME` is a synthetic code this design injects itself; no
//!   kernel ever emits it.
//!
//! The cross-platform Cadmus-owned values (`VAL_RELEASE`, `VAL_PRESS`,
//! `VAL_REPEAT` and `KEY_ROTATE_DISPLAY`) live in `crate::input::codes`.
//!
//! `KEY_*` code numbers are the evdev ones, which Wayland also uses directly.
//! XKB keycodes are `code + 8`.

use crate::device::linux::sys;

pub(crate) use crate::device::linux::sys::EV_KEY;
#[cfg(test)]
pub(super) use crate::device::linux::sys::KEY_SPACE;
pub(super) use crate::device::linux::sys::{
    ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_PRESSURE, ABS_MT_TOUCH_MAJOR, ABS_MT_TRACKING_ID,
    ABS_PRESSURE, ABS_X, ABS_Y, BTN_TOUCH, EV_ABS, EV_MSC, EV_SYN, KEY_CAPSLOCK, KEY_DOWN,
    KEY_HOME, KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_NUMLOCK, KEY_POWER,
    KEY_RIGHTALT, KEY_RIGHTCTRL, KEY_RIGHTMETA, KEY_RIGHTSHIFT, KEY_UP, MSC_RAW, SYN_DROPPED,
    SYN_REPORT,
};

/// Cadmus name for the pen eraser button: the kernel's `BTN_STYLUS`.
pub(super) const PEN_ERASE: u16 = sys::BTN_STYLUS;
/// Cadmus name for the pen highlight button: the kernel's `BTN_STYLUS2`.
pub(super) const PEN_HIGHLIGHT: u16 = sys::BTN_STYLUS2;
/// Kobo light button: the kernel's `KEY_KATAKANA`, from `linux/input-event-codes.h`.
/// Kobo hardware emits this code for the light button.
pub(super) const KEY_LIGHT: u16 = sys::KEY_KATAKANA;
/// Kobo backward page button: the kernel's `KEY_F23`, from `linux/input-event-codes.h`.
/// Kobo hardware emits this code for the backward page button.
pub(super) const KEY_BACKWARD: u16 = sys::KEY_F23;
/// Kobo forward page button: the kernel's `KEY_F24`, from `linux/input-event-codes.h`.
/// Kobo hardware emits this code for the forward page button.
pub(super) const KEY_FORWARD: u16 = sys::KEY_F24;

/// Not from the UAPI header: the raw `EV_MSC` / `MSC_RAW` value Kobo's
/// vendor-patched `kx122` driver reports for the portrait-down orientation.
/// Same value as KOReader's `MSC_RAW_GSENSOR_PORTRAIT_DOWN`; see the module
/// docs.
pub(super) const MSC_RAW_GSENSOR_PORTRAIT_DOWN: i32 = 0x17;
pub(super) const MSC_RAW_GSENSOR_PORTRAIT_UP: i32 = 0x18;
pub(super) const MSC_RAW_GSENSOR_LANDSCAPE_RIGHT: i32 = 0x19;
pub(super) const MSC_RAW_GSENSOR_LANDSCAPE_LEFT: i32 = 0x1a;

/// Gsensor values in clockwise order; the index of a raw sensor value in
/// this array matches the Forma's rotation value.
pub(super) const GYROSCOPE_ROTATIONS: [i32; 4] = [
    MSC_RAW_GSENSOR_LANDSCAPE_LEFT,
    MSC_RAW_GSENSOR_PORTRAIT_UP,
    MSC_RAW_GSENSOR_LANDSCAPE_RIGHT,
    MSC_RAW_GSENSOR_PORTRAIT_DOWN,
];

/// Pen-cover sleep sequence: the kernel's `KEY_F1` then `KEY_H`, from
/// `linux/input-event-codes.h`.
pub(super) const SLEEP_COVER: [u16; 2] = [sys::KEY_F1, sys::KEY_H];

/// Synthetic key code never produced by hardware: injected to support
/// software toggles within this design, via
/// [`button_scheme_event`](crate::device::linux::input::button_scheme_event).
pub(super) const KEY_BUTTON_SCHEME: u16 = 0xfffe;
