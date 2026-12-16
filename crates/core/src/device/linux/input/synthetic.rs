//! Synthetic evdev control events injected into the raw input pipeline.

use std::ptr;

use crate::input::KEY_ROTATE_DISPLAY;

use super::codes::{EV_KEY, KEY_BUTTON_SCHEME};
use super::event::{EventSource, TaggedInputEvent, input_event};
use super::profile::DeviceProfile;

/// Builds a synthetic `KEY_ROTATE_DISPLAY` event that rotates touch mapping to
/// `n` quarter turns.
#[cfg_attr(feature = "tracing", tracing::instrument(fields(rotation = n)))]
pub fn display_rotate_event(n: i8) -> TaggedInputEvent {
    let mut tp = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    unsafe {
        libc::gettimeofday(&mut tp, ptr::null_mut());
    }
    TaggedInputEvent {
        event: input_event {
            time: tp,
            type_: EV_KEY,
            code: KEY_ROTATE_DISPLAY,
            value: n as i32,
        },
        profile: DeviceProfile::built_in(),
        source: EventSource::Synthetic,
    }
}

/// Builds a synthetic `KEY_BUTTON_SCHEME` event carrying `v`.
#[cfg_attr(feature = "tracing", tracing::instrument(fields(value = v)))]
pub fn button_scheme_event(v: i32) -> TaggedInputEvent {
    let mut tp = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    unsafe {
        libc::gettimeofday(&mut tp, ptr::null_mut());
    }
    TaggedInputEvent {
        event: input_event {
            time: tp,
            type_: EV_KEY,
            code: KEY_BUTTON_SCHEME,
            value: v,
        },
        profile: DeviceProfile::built_in(),
        source: EventSource::Synthetic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::VAL_PRESS;

    #[test]
    fn display_rotate_event_uses_built_in_profile() {
        let event = display_rotate_event(1);
        assert_eq!(event.profile, DeviceProfile::built_in());
        assert_eq!(event.event.type_, EV_KEY);
        assert_eq!(event.event.code, KEY_ROTATE_DISPLAY);
        assert_eq!(event.event.value, 1);
    }
    #[test]
    fn button_scheme_event_uses_built_in_profile() {
        let event = button_scheme_event(VAL_PRESS);
        assert_eq!(event.profile, DeviceProfile::built_in());
        assert_eq!(event.event.code, KEY_BUTTON_SCHEME);
        assert_eq!(event.event.value, VAL_PRESS);
    }
}
