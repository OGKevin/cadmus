//! Interactive terminal view backed by a pseudo-terminal and VT100 emulator.
//!
//! The module owns the child shell, translates Cadmus input into terminal input,
//! and renders the emulated screen on the main loop. Layout changes keep the
//! PTY, emulator, and renderer on the same character and pixel geometry.

mod dither;
mod emulator;
mod keymap;
mod palette;
mod pty;
mod render;
mod session;

pub use session::Terminal;

/// Localized title of the terminal application.
pub fn title() -> String {
    crate::fl!("terminal-title")
}

/// Localized message shown when a terminal session cannot be started.
pub fn open_failed_message() -> String {
    crate::fl!("terminal-open-failed")
}
