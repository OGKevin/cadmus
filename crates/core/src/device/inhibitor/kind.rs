//! Inhibitor lease kinds.
//!
//! Cadmus exposes four kinds, modelled after systemd inhibitors but scoped
//! to e-reader constraints. [`Kind::SoftSuspend`] keeps the kernel awake during
//! background work; [`Kind::Sleep`] also defers Auto Suspend; [`Kind::Full`]
//! additionally blocks all Cadmus suspend and user-initiated exits until the
//! last holder releases; [`Kind::KernelSleep`] blocks only the step where the
//! system actually sleeps.
//!
//! Acquire all four through [`Inhibitor::acquire`](super::Inhibitor::acquire).
//! Full holder tracking and the nested `"full-inhibit"` wake lock live in the
//! `full` implementation module. Sleep tracking and `"sleep-inhibit"` live in
//! `sleep`. KernelSleep tracking and `"kernel-sleep-inhibit"` live in
//! `kernel_sleep`.

/// Kind of inhibitor lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Holds the kernel wake lock on Linux; does not block Cadmus suspend or exits.
    ///
    /// WiFi, main-loop events, library import, and similar background work use
    /// this kind so opportunistic autosleep does not sleep the device mid-task.
    /// Explicit Auto Suspend / power-button sleep can still run.
    SoftSuspend,
    /// Blocks Cadmus suspend and all user-initiated exits until released.
    ///
    /// Implies a nested [`Kind::SoftSuspend`] wake lock named `"full-inhibit"`
    /// and a status-LED pulse ([`LedPriority::FullInhibit`](crate::device::leds::LedPriority::FullInhibit)).
    /// OTA acquires this kind as `"ota"`.
    ///
    /// On Kobo, explicit `start_cycle` defers while any holder is active, and
    /// user exits / live AutoPowerOff are ignored. Battery-monitor safety
    /// power-off is not blocked.
    ///
    /// Acquire fails with [`InhibitorError::BatteryTooLow`](crate::device::inhibitor::InhibitorError::BatteryTooLow)
    /// when shared battery capacity is below
    /// [`INHIBIT_MIN_CAPACITY_PERCENT`](crate::device::inhibitor::INHIBIT_MIN_CAPACITY_PERCENT)
    /// or cannot be read.
    Full,
    /// Nested wake lock `"sleep-inhibit"`; defers Auto `start_cycle` only.
    ///
    /// Blocks opportunistic autosleep and Auto Suspend. Does not block user
    /// exits, explicit suspend (menu Suspend, power button, cover), or live
    /// AutoPowerOff. The explicit kernel-sleep window suppresses the shared
    /// `cadmus` lock without dropping this lease or any other SoftSuspend
    /// holder.
    ///
    /// Acquire shares the [`Kind::Full`] battery gate and fails with
    /// [`InhibitorError::BatteryTooLow`](crate::device::inhibitor::InhibitorError::BatteryTooLow)
    /// when capacity is below
    /// [`INHIBIT_MIN_CAPACITY_PERCENT`](crate::device::inhibitor::INHIBIT_MIN_CAPACITY_PERCENT)
    /// or cannot be read. No status LED.
    ///
    /// On Kobo the last drop posts
    /// [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) with this
    /// kind, which flushes a Deferred Auto Suspend and leaves a deferred
    /// Explicit suspend for the Full release.
    Sleep,
    /// Blocks only the step where the system actually sleeps.
    ///
    /// Blocks deep-idle arming and the Classic `/sys/power/state` write. Does
    /// not block the sleep screen, frontlight off, settings save, Wi-Fi
    /// handling, user exits, Auto Suspend start, or Auto Power Off.
    ///
    /// Holds a nested [`Kind::SoftSuspend`] wake lock named
    /// `"kernel-sleep-inhibit"` while any holder exists, so Soft suspend cannot
    /// sleep the system either. No status LED.
    ///
    /// Acquire skips the [`Kind::Sleep`] / [`Kind::Full`] battery gate
    /// ([`INHIBIT_MIN_CAPACITY_PERCENT`](crate::device::inhibitor::INHIBIT_MIN_CAPACITY_PERCENT)):
    /// refusing on a low battery would cause the unsafe system sleep this lease
    /// exists to prevent, and on External power the battery is charging.
    ///
    /// Acquire does not wait for a Classic suspend that is already past its last
    /// lease check, so a holder on another thread can still see one system
    /// sleep. The main loop cannot hit this: it waits for that write.
    ///
    /// On Kobo the last drop posts
    /// [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) with this
    /// kind.
    KernelSleep,
}
