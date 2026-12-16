//! Linux evdev keycode-to-modifier mapping.
//!
//! The Wayland-shaped `Modifier`, `Modifiers`, `KeyState` and `KeyEvent` types
//! live in `crate::input::keyboard`.

use crate::input::Modifier;

use super::codes::{
    KEY_CAPSLOCK, KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_NUMLOCK,
    KEY_RIGHTALT, KEY_RIGHTCTRL, KEY_RIGHTMETA, KEY_RIGHTSHIFT,
};

impl Modifier {
    /// Maps an evdev keycode to the modifier it controls, if any.
    ///
    /// `KEY_LEFTALT` / `KEY_RIGHTALT` map to [`Modifier::Alt`]; on layouts
    /// where the right Alt acts as AltGr, a future keymap-aware path can
    /// remap it to [`Modifier::AltGr`].
    pub(crate) const fn from_evdev_code(code: u16) -> Option<Modifier> {
        match code {
            KEY_LEFTSHIFT | KEY_RIGHTSHIFT => Some(Modifier::Shift),
            KEY_CAPSLOCK => Some(Modifier::Caps),
            KEY_LEFTCTRL | KEY_RIGHTCTRL => Some(Modifier::Ctrl),
            KEY_LEFTALT | KEY_RIGHTALT => Some(Modifier::Alt),
            KEY_NUMLOCK => Some(Modifier::NumLock),
            KEY_LEFTMETA | KEY_RIGHTMETA => Some(Modifier::Super),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::codes::{KEY_HOME, KEY_POWER, KEY_SPACE};
    use super::*;
    use crate::input::{KeyEvent, Modifiers};

    #[test]
    fn modifier_from_evdev_code_maps_known_keys() {
        assert_eq!(
            Modifier::from_evdev_code(KEY_LEFTSHIFT),
            Some(Modifier::Shift)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_RIGHTSHIFT),
            Some(Modifier::Shift)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_CAPSLOCK),
            Some(Modifier::Caps)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_LEFTCTRL),
            Some(Modifier::Ctrl)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_RIGHTCTRL),
            Some(Modifier::Ctrl)
        );
        assert_eq!(Modifier::from_evdev_code(KEY_LEFTALT), Some(Modifier::Alt));
        assert_eq!(Modifier::from_evdev_code(KEY_RIGHTALT), Some(Modifier::Alt));
        assert_eq!(
            Modifier::from_evdev_code(KEY_NUMLOCK),
            Some(Modifier::NumLock)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_LEFTMETA),
            Some(Modifier::Super)
        );
        assert_eq!(
            Modifier::from_evdev_code(KEY_RIGHTMETA),
            Some(Modifier::Super)
        );
    }
    #[test]
    fn modifier_from_evdev_code_returns_none_for_non_modifier() {
        assert_eq!(Modifier::from_evdev_code(KEY_SPACE), None);
        assert_eq!(Modifier::from_evdev_code(KEY_POWER), None);
        assert_eq!(Modifier::from_evdev_code(KEY_HOME), None);
    }
    #[test]
    fn key_event_serializes_with_camel_case() {
        let mut modifiers = Modifiers::default();
        modifiers.set_depressed(Modifier::Ctrl, true);
        let key_event = KeyEvent {
            keycode: KEY_SPACE as u32,
            modifiers,
        };
        let json = serde_json::to_string(&key_event).unwrap();
        assert!(json.contains("\"keycode\""));
        assert!(json.contains("\"modifiers\""));
        assert!(json.contains("\"modsDepressed\""));
    }
}
