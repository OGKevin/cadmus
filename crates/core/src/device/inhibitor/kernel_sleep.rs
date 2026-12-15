//! Kernel-sleep-inhibit holder tracking and nested wake lock.
//!
//! [`Kind::KernelSleep`](super::Kind::KernelSleep) is a **named holder set**
//! plus a nested SoftSuspend lease. Callers still acquire through
//! [`Inhibitor::acquire`](super::Inhibitor::acquire); this module owns the
//! tracker and the first/last-holder transitions.
//!
//! # Architecture
//!
//! ```text
//!   acquire("usb-power") ──► LeaseTracker ──► KernelSleepInhibitResources
//!                               │                    │
//!                               │         0 → 1  on_first_acquire
//!                               │              └─ SoftSuspend lease "kernel-sleep-inhibit"
//!                               │         1 → 0  on_last_release
//!                               │              ├─ drop wake lease
//!                               │              └─ on_last_release notifier
//!                               ▼
//!                          Lease (RAII; InhibitorGuard::kernel_sleep wraps it)
//! ```
//!
//! Named KernelSleep holders (`"usb-power"`, tests, …) are **not** SoftSuspend
//! names. The nested wake lock is always [`KERNEL_SLEEP_INHIBIT_NAME`]
//! (`"kernel-sleep-inhibit"`) so Soft suspend cannot sleep the system for the
//! whole KernelSleep window, even if no other SoftSuspend lease is held.
//! While any holder exists the shared `cadmus` lock is never suppressed:
//! [`SoftSuspendKind::pause_wake_lock`] reports `BlockedByKernelSleep`, and a
//! lease acquired during an already active suppression window ends that window
//! and re-takes the lock. The nested lease therefore keeps its protection for
//! the whole KernelSleep window.
//!
//! KernelSleep drives no status LED and skips the battery gate in
//! [`Inhibitor`](super::Inhibitor) **before**
//! [`KernelSleepInhibitState::acquire`]; this module does not read capacity.
//!
//! # Last-holder notifier
//!
//! Kobo registers a last-release notifier that posts
//! [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) with
//! [`Kind::KernelSleep`](super::Kind::KernelSleep), so the suspend orchestrator
//! can continue a Parked suspend on the main loop. The callback runs on
//! whichever thread drops the last guard and must only enqueue.

use super::soft_suspend::SoftSuspendKind;
use crate::lease::{Lease, LeaseName, LeaseObserver, LeaseTracker, WeakLeaseTracker};
use std::sync::{Arc, Mutex, OnceLock};

/// SoftSuspend lease name taken for the nested wake lock while any KernelSleep
/// holder is active. Distinct from caller names such as `"usb-power"`.
const KERNEL_SLEEP_INHIBIT_NAME: &str = "kernel-sleep-inhibit";

/// Shared side-effect state for the KernelSleep 0→1 / 1→0 transitions.
///
/// Held by the [`LeaseObserver`] and, on kobo/tests/docsrs, by
/// [`KernelSleepInhibitState`] so the last-release notifier can be installed
/// after construction.
struct KernelSleepInhibitResources {
    soft_suspend: Arc<dyn SoftSuspendKind>,
    /// Nested `"kernel-sleep-inhibit"` lease, present while KernelSleep holders
    /// exist.
    wake_lease: Mutex<Option<Lease>>,
    /// Optional callback after the last KernelSleep holder drops (Kobo posts
    /// [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) with
    /// [`Kind::KernelSleep`](super::Kind::KernelSleep)).
    on_last_release: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Serializes side effects and rechecks live ownership before applying them.
    transitions: Mutex<()>,
    tracker: OnceLock<WeakLeaseTracker>,
}

impl KernelSleepInhibitResources {
    fn new(soft_suspend: Arc<dyn SoftSuspendKind>) -> Arc<Self> {
        Arc::new(Self {
            soft_suspend,
            wake_lease: Mutex::new(None),
            on_last_release: Mutex::new(None),
            transitions: Mutex::new(()),
            tracker: OnceLock::new(),
        })
    }

    fn bind_tracker(&self, tracker: &LeaseTracker) {
        let _ = self.tracker.set(tracker.downgrade());
    }

    fn has_holders(&self) -> bool {
        self.tracker
            .get()
            .is_some_and(|tracker| !tracker.is_empty())
    }

    /// Replaces the last-holder callback. The previous callback is dropped.
    #[cfg(any(test, feature = "kobo", docsrs))]
    fn set_on_last_release(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        *self
            .on_last_release
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(notify);
    }
}

impl LeaseObserver for KernelSleepInhibitResources {
    fn on_first_acquire(&self, _name: &LeaseName) {
        let _transition = self.transitions.lock().unwrap_or_else(|e| e.into_inner());
        if !self.has_holders() {
            return;
        }
        let wake = self
            .soft_suspend
            .register_lease(LeaseName::new(KERNEL_SLEEP_INHIBIT_NAME));
        *self.wake_lease.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    fn on_last_release(&self, _name: &LeaseName) {
        let _transition = self.transitions.lock().unwrap_or_else(|e| e.into_inner());
        if self.has_holders() {
            return;
        }
        *self.wake_lease.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let notify = self
            .on_last_release
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(notify) = notify {
            notify();
        }
    }
}

/// Named KernelSleep-holder tracker plus optional handle for the last-release
/// callback.
///
/// [`Self::acquire`] returns a [`Lease`] wrapped by
/// [`InhibitorGuard`](super::InhibitorGuard). Dropping the last lease runs
/// [`LeaseObserver::on_last_release`] and the last-release notifier.
pub(super) struct KernelSleepInhibitState {
    tracker: LeaseTracker,
    #[cfg(any(test, feature = "kobo", docsrs))]
    resources: Arc<KernelSleepInhibitResources>,
    soft_suspend: Arc<dyn SoftSuspendKind>,
}

impl KernelSleepInhibitState {
    /// Builds a tracker whose observer drives the nested wake lock on first/last.
    pub(super) fn new(soft_suspend: Arc<dyn SoftSuspendKind>) -> Self {
        let resources = KernelSleepInhibitResources::new(Arc::clone(&soft_suspend));
        let tracker = LeaseTracker::with_observer(Arc::clone(&resources) as Arc<dyn LeaseObserver>);
        resources.bind_tracker(&tracker);
        #[cfg(any(test, feature = "kobo", docsrs))]
        {
            Self {
                tracker,
                resources,
                soft_suspend,
            }
        }
        #[cfg(not(any(test, feature = "kobo", docsrs)))]
        {
            drop(resources);
            Self {
                tracker,
                soft_suspend,
            }
        }
    }

    /// Installs the callback invoked when the last KernelSleep holder drops.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(super) fn set_on_last_release(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.resources.set_on_last_release(notify);
    }

    /// Adds a named KernelSleep holder. Nested wake lock starts on 0→1 only.
    ///
    /// A failed wake-lock confirmation must not drop the lease: the holder
    /// exists to prevent an unsafe kernel sleep, and dropping it would permit
    /// exactly that sleep while the caller believes it is protected. The
    /// backend retains the logical lease and schedules bounded retries for
    /// failed writes; a stopped worker cannot retry, but the holder still
    /// gates every sleep decision. The failure is reported in the log.
    pub(super) async fn acquire(&self, name: LeaseName) -> Result<Lease, super::InhibitorError> {
        let holder = name.to_string();
        let lease = self.tracker.acquire(name);
        if let Err(error) = self.soft_suspend.confirm_leases().await {
            tracing::error!(
                error = %error,
                holder = %holder,
                kind = "KernelSleep",
                "wake-lock confirmation failed; keeping the kernel-sleep lease"
            );
        }
        Ok(lease)
    }

    /// Returns a weak handle to the named KernelSleep-holder tracker.
    pub(super) fn downgrade_tracker(&self) -> WeakLeaseTracker {
        self.tracker.downgrade()
    }

    /// Whether any named KernelSleep holder is still alive.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(super) fn kernel_sleep_active(&self) -> bool {
        !self.tracker.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::inhibitor::soft_suspend::NoOpSoftSuspendKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn stale_last_release_preserves_the_next_kernel_sleep_generation() {
        let state = KernelSleepInhibitState::new(NoOpSoftSuspendKind::new());
        let releases = Arc::new(AtomicUsize::new(0));
        let releases_callback = Arc::clone(&releases);
        state.set_on_last_release(Arc::new(move || {
            releases_callback.fetch_add(1, Ordering::SeqCst);
        }));

        let current = state.acquire(LeaseName::new("current")).await.unwrap();
        state.resources.on_last_release(&LeaseName::new("first"));

        assert!(state.resources.wake_lease.lock().unwrap().is_some());
        assert_eq!(releases.load(Ordering::SeqCst), 0);

        drop(current);
        assert!(state.resources.wake_lease.lock().unwrap().is_none());
        assert_eq!(releases.load(Ordering::SeqCst), 1);
    }
}
