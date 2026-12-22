//! Status-LED command priority categories.

/// Priority tier for a status-LED command.
///
/// Higher tiers win over lower while both are active. Within the same tier,
/// the most recently installed command wins.
///
/// Variant declaration order defines ranking via derived [`Ord`]: later
/// variants outrank earlier ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LedPriority {
    /// Soft-suspend awake indication (solid on when armed).
    SoftIndicate,
    /// Parked suspend indication (solid on while a suspend is `Parked`).
    ///
    /// The sleep screen is up and the system stays awake because a Kernel sleep
    /// inhibition lease is held. Outranks [`Self::SoftIndicate`]; outranked by
    /// [`Self::FullInhibit`] and [`Self::Startup`].
    Parked,
    /// Full-inhibit critical-work pulse (1600 ms on / 200 ms off).
    ///
    /// Outranks [`Self::Parked`] and [`Self::SoftIndicate`]. Installed for the
    /// nested `"full-inhibit"` SoftSuspend lease while any
    /// [`Kind::Full`](crate::device::inhibitor::Kind::Full) holder is active.
    FullInhibit,
    /// Startup pulse.
    ///
    /// Outranks [`Self::FullInhibit`], [`Self::Parked`], and
    /// [`Self::SoftIndicate`]. Held through startup and dropped before the main
    /// loop processes events.
    Startup,
}
