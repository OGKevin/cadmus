//! Linux evdev input pipeline.
//!
//! Mirrors the kernel headers: `codes` re-exports event, key, button and axis
//! constants from `crate::device::linux::sys`, `discovery` probes
//! `/dev/input/event*`, `reader` reads raw `input_event` records per device,
//! and `decoder` turns [`TaggedInputEvent`]s into platform-neutral
//! [`crate::input::DeviceEvent`] values. Platform-neutral event types and
//! Cadmus-owned key values live in [`crate::input`].

mod codes;
mod decoder;
mod discovery;
mod event;
mod keyboard;
mod profile;
mod reader;
mod synthetic;
mod touch;

#[cfg(all(
    target_os = "linux",
    any(
        all(feature = "kobo", not(feature = "emulator")),
        all(docsrs, target_os = "linux")
    )
))]
pub(crate) use codes::EV_KEY;
pub use decoder::device_events;
pub use event::{TaggedInputEvent, input_event};
pub use reader::raw_events;
pub use synthetic::{button_scheme_event, display_rotate_event};
